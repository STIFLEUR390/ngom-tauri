import subprocess
from pathlib import Path
from typing import Optional

import numpy as np
import pyrubberband as pyrb
import soundfile as sf

from app.config import settings
from app.pipeline.phonetics import strip_phonetic_markup

# Minimum cue duration (seconds) to avoid time-stretch instability on ultra-short cues
MIN_CUE_DURATION_SEC = 0.30
# Stream block size (seconds) so even 10h+ videos use < 50 MB RAM during mixing
STREAM_BLOCK_SEC = 30


def apply_fade(audio: np.ndarray, sr: int, fade_ms: float = 20.0) -> np.ndarray:
    """
    Apply smooth Hann-window fade-in and fade-out (default 20 ms) to prevent clicks/pops
    when placing segments or overlapping multiple speakers.
    """
    if len(audio) == 0:
        return audio
    fade_samples = min(int((fade_ms / 1000.0) * sr), len(audio) // 2)
    if fade_samples <= 1:
        return audio

    out = audio.astype(np.float32, copy=True)
    t = np.linspace(0.0, np.pi, fade_samples, dtype=np.float32)
    fade_in = 0.5 * (1.0 - np.cos(t))
    fade_out = 0.5 * (1.0 + np.cos(t))
    out[:fade_samples] *= fade_in
    out[-fade_samples:] *= fade_out
    return out


def build_atempo_filter(ratio: float) -> str:
    """
    Build an ffmpeg atempo filter chain; ffmpeg's atempo accepts [0.5, 2.0] per stage.
    """
    if ratio <= 0:
        raise ValueError("Speed ratio must be positive.")
    factors: list[float] = []
    remaining = float(ratio)
    while remaining > 2.0:
        factors.append(2.0)
        remaining /= 2.0
    while remaining < 0.5:
        factors.append(0.5)
        remaining /= 0.5
    factors.append(round(remaining, 4))
    return ",".join(f"atempo={f}" for f in factors)


def _stretch_audio(
    src_path: Path,
    audio: np.ndarray,
    sr: int,
    speed_ratio: float,
    tmp_out: Path,
) -> np.ndarray:
    try:
        return pyrb.time_stretch(audio, sr, speed_ratio)
    except Exception:
        # Fallback to chained ffmpeg atempo if rubberband fails on short/edge audio
        flt = build_atempo_filter(speed_ratio)
        subprocess.run(
            ["ffmpeg", "-y", "-i", str(src_path), "-filter:a", flt, "-ar", str(sr), str(tmp_out)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
        stretched, _ = sf.read(str(tmp_out))
        return np.mean(stretched, axis=1) if stretched.ndim > 1 else stretched


def stream_mix_blocks(
    accompaniment_wav: Path,
    mixed_wav: Path,
    placed_cues: list[tuple[int, int, Path]],
    ducking_db: float,
) -> None:
    """
    Stream accompaniment_wav in STREAM_BLOCK_SEC chunks, overlay overlapping dubbed cues,
    apply ducking, and write directly to mixed_wav with bounded O(1) memory.
    """
    duck_gain = float(10.0 ** (ducking_db / 20.0))

    with sf.SoundFile(str(accompaniment_wav), mode="r") as bg_file:
        bg_sr = bg_file.samplerate
        bg_channels = bg_file.channels
        total_frames = bg_file.frames
        block_frames = STREAM_BLOCK_SEC * bg_sr

        with sf.SoundFile(
            str(mixed_wav),
            mode="w",
            samplerate=bg_sr,
            channels=bg_channels,
            subtype="PCM_16",
        ) as out_file:
            block_start = 0
            while block_start < total_frames:
                bg_block = bg_file.read(frames=block_frames, dtype="float32", always_2d=True)
                n_frames = len(bg_block)
                if n_frames == 0:
                    break
                block_end = block_start + n_frames

                vocals_block = np.zeros(n_frames, dtype=np.float32)
                duck_block = np.ones(n_frames, dtype=np.float32)

                for cue_start, cue_end, cue_path in placed_cues:
                    if cue_end <= block_start or cue_start >= block_end:
                        continue
                    ov_start = max(block_start, cue_start)
                    ov_end = min(block_end, cue_end)
                    read_offset = ov_start - cue_start
                    read_count = ov_end - ov_start

                    with sf.SoundFile(str(cue_path), mode="r") as cue_f:
                        cue_f.seek(read_offset)
                        slice_audio = cue_f.read(frames=read_count, dtype="float32", always_2d=False)
                        if slice_audio.ndim > 1:
                            slice_audio = np.mean(slice_audio, axis=1)

                    dst_start = ov_start - block_start
                    dst_end = dst_start + len(slice_audio)
                    vocals_block[dst_start:dst_end] += slice_audio
                    duck_block[dst_start:dst_end] = np.minimum(
                        duck_block[dst_start:dst_end], duck_gain
                    )

                mixed_block = bg_block * duck_block[:, np.newaxis] + vocals_block[:, np.newaxis]
                mixed_block = np.clip(mixed_block, -0.98, 0.98)
                out_file.write(mixed_block)
                block_start = block_end


def time_stretch_and_mix(
    job_dir: Path,
    original_video: Path,
    accompaniment_wav: Path,
    segments: list[dict],
    max_speedup_ratio: Optional[float] = None,
    ducking_db: Optional[float] = None,
    burn_subtitles: bool = False,
    dual_track_mkv: bool = False,
) -> tuple[Path, Path, Path, list[dict]]:
    """
    1. Enforce minimum cue duration (0.30s) and bidirectional silence borrowing
       (lead-in up to 180ms + trailing gap) before applying bounded time-stretch.
    2. Apply 20ms Hann-window fade-in/out smoothing and save ready cues.
    3. Stream-mix vocals + accompaniment in 30s blocks (low RAM for 10h+ videos).
    4. Export translated .srt and mux final audio (with optional hardsubs and dual-track MKV).
    """
    tts_dir = job_dir / "tts"
    with sf.SoundFile(str(accompaniment_wav), mode="r") as bg_info:
        bg_sr = bg_info.samplerate
        total_samples = bg_info.frames

    effective_max_speed = (
        max_speedup_ratio if max_speedup_ratio is not None else settings.max_speedup_ratio
    )
    effective_ducking_db = ducking_db if ducking_db is not None else settings.ducking_db

    placed_cues: list[tuple[int, int, Path]] = []
    prev_end_sec = 0.0
    min_safe_gap = 0.06

    for idx, seg in enumerate(segments):
        seg_id = seg["id"]
        seg_wav_path = tts_dir / f"seg_{seg_id:04d}.wav"
        if not seg_wav_path.exists():
            seg["speed_ratio"] = 1.0
            continue

        audio, sr = sf.read(str(seg_wav_path))
        if audio.ndim > 1:
            audio = np.mean(audio, axis=1)

        if sr != bg_sr:
            resampled_path = tts_dir / f"seg_{seg_id:04d}_resamp.wav"
            subprocess.run(
                ["ffmpeg", "-y", "-i", str(seg_wav_path), "-ar", str(bg_sr), str(resampled_path)],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=True,
            )
            audio, sr = sf.read(str(resampled_path))
            if audio.ndim > 1:
                audio = np.mean(audio, axis=1)

        slot_duration = max(MIN_CUE_DURATION_SEC, seg["end"] - seg["start"])
        next_start = (
            segments[idx + 1]["start"] if idx + 1 < len(segments) else (total_samples / bg_sr)
        )
        # Bidirectional silence borrowing: borrow up to 180ms from preceding silence + trailing gap
        lead_slack = max(0.0, seg["start"] - (prev_end_sec + min_safe_gap))
        lead_borrow = min(0.18, lead_slack)
        placed_start_sec = max(0.0, seg["start"] - lead_borrow)
        available_duration = max(slot_duration, next_start - placed_start_sec - min_safe_gap)

        current_duration = len(audio) / bg_sr
        speed_ratio = 1.0

        if current_duration > available_duration:
            needed_ratio = current_duration / available_duration
            speed_ratio = min(needed_ratio, effective_max_speed)
            tmp_atempo = tts_dir / f"seg_{seg_id:04d}_atempo.wav"
            audio = _stretch_audio(seg_wav_path, audio, bg_sr, speed_ratio, tmp_atempo)

        audio = apply_fade(audio, bg_sr, fade_ms=20.0)
        seg["speed_ratio"] = round(speed_ratio, 2)

        ready_path = tts_dir / f"ready_{seg_id:04d}.wav"
        sf.write(str(ready_path), audio.astype(np.float32), bg_sr)

        start_sample = max(0, int(placed_start_sec * bg_sr))
        end_sample = min(total_samples, start_sample + len(audio))
        if end_sample > start_sample:
            placed_cues.append((start_sample, end_sample, ready_path))
            prev_end_sec = end_sample / float(bg_sr)

    mixed_wav = job_dir / "mixed_dub.wav"
    stream_mix_blocks(accompaniment_wav, mixed_wav, placed_cues, effective_ducking_db)

    srt_path = job_dir / "dubbed.srt"
    _write_srt(srt_path, segments)

    dubbed_video = job_dir / "dubbed.mp4"
    ffmpeg_cmd = [
        "ffmpeg", "-y",
        "-i", str(original_video),
        "-i", str(mixed_wav),
    ]
    if burn_subtitles and srt_path.exists() and srt_path.stat().st_size > 0:
        escaped_srt = (
            str(srt_path)
            .replace("\\", "\\\\")
            .replace(":", "\\:")
            .replace("'", "\\'")
            .replace("[", "\\[")
            .replace("]", "\\]")
            .replace(",", "\\,")
            .replace(";", "\\;")
        )
        ffmpeg_cmd.extend([
            "-vf", f"subtitles={escaped_srt}",
            "-c:v", "libx264",
            "-preset", "veryfast",
            "-crf", "22",
        ])
    else:
        ffmpeg_cmd.extend(["-c:v", "copy"])

    ffmpeg_cmd.extend([
        "-af", "loudnorm=I=-16:TP=-1.5:LRA=11",
        "-c:a", "aac",
        "-movflags", "+faststart",
        "-map", "0:v:0",
        "-map", "1:a:0",
        "-shortest",
        str(dubbed_video),
    ])
    subprocess.run(
        ffmpeg_cmd,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
    )
    _validate_rendered_video(dubbed_video)

    if dual_track_mkv:
        mkv_path = job_dir / "dubbed_dual.mkv"
        subprocess.run(
            [
                "ffmpeg", "-y",
                "-i", str(original_video),
                "-i", str(mixed_wav),
                "-c:v", "copy",
                "-c:a", "aac",
                "-map", "0:v:0",
                "-map", "1:a:0",
                "-map", "0:a:0?",
                "-metadata:s:a:0", "title=Dubbed",
                "-metadata:s:a:1", "title=Original",
                "-shortest",
                str(mkv_path),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )

    return dubbed_video, mixed_wav, srt_path, segments


def _validate_rendered_video(video_path: Path) -> None:
    if not video_path.exists() or video_path.stat().st_size == 0:
        raise RuntimeError(f"Rendered video missing or empty: {video_path}")
    import shutil

    ffprobe = shutil.which("ffprobe")
    if not ffprobe:
        return
    probe = subprocess.run(
        [
            ffprobe,
            "-v", "error",
            "-show_entries", "stream=codec_type",
            "-of", "csv=p=0",
            str(video_path),
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if probe.returncode != 0:
        raise RuntimeError(f"ffprobe validation failed: {probe.stderr.strip()}")
    streams = {line.strip() for line in probe.stdout.splitlines() if line.strip()}
    if "video" not in streams or "audio" not in streams:
        raise RuntimeError(f"Rendered video missing required streams (found={sorted(streams)})")


def _write_srt(srt_path: Path, segments: list[dict]) -> None:
    lines: list[str] = []
    for i, seg in enumerate(segments, start=1):
        start_ts = _sec_to_srt_time(seg["start"])
        end_ts = _sec_to_srt_time(seg["end"])
        raw_text = seg.get("translated_text") or seg.get("original_text", "")
        text = strip_phonetic_markup(raw_text)
        lines.append(f"{i}\n{start_ts} --> {end_ts}\n{text}\n")
    srt_path.write_text("\n".join(lines), encoding="utf-8")


def _sec_to_srt_time(sec: float) -> str:
    total_ms = max(0, int(round(sec * 1000)))
    total_s, ms = divmod(total_ms, 1000)
    s = total_s % 60
    m = (total_s // 60) % 60
    h = total_s // 3600
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"
