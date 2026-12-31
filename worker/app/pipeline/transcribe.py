import logging
import threading
from pathlib import Path
from typing import Optional

import soundfile as sf
import numpy as np

# Compatibility shim: some PyAV builds do not accept metadata_errors kwarg used by faster-whisper.
try:
    import av
    _av_open = av.open
    def _av_open_compat(*args, **kwargs):
        kwargs.pop("metadata_errors", None)
        return _av_open(*args, **kwargs)
    av.open = _av_open_compat
except Exception:
    pass

from faster_whisper import WhisperModel

from app.config import settings

logger = logging.getLogger(__name__)
_whisper_instance: Optional[WhisperModel] = None
_whisper_lock = threading.Lock()


def get_whisper() -> WhisperModel:
    global _whisper_instance
    with _whisper_lock:
        if _whisper_instance is None:
            logger.info(
                "Loading faster-whisper model=%s compute_type=%s on CPU",
                settings.whisper_model,
                settings.whisper_compute_type,
            )
            _whisper_instance = WhisperModel(
                settings.whisper_model,
                device="cpu",
                compute_type=settings.whisper_compute_type,
            )
        return _whisper_instance


def transcribe_and_diarize(
    job_dir: Path,
    vocals_wav: Path,
    source_lang: str,
    existing_subtitles: Optional[list[dict]] = None,
    hf_token: Optional[str] = None,
) -> tuple[list[dict], list[dict]]:
    """
    1. Transcribe clean vocals with faster-whisper (unless subtitles were provided).
    2. Diarize speakers using pyannote.audio (if HF_TOKEN is configured) or pause-based turn clustering.
    3. Extract a clean 5-15s reference WAV + transcript per speaker for NeuTTS cloning.
    Returns: (speakers_list, segments_list)
    """
    if existing_subtitles:
        segments = existing_subtitles
    else:
        model = get_whisper()
        lang_arg = None if source_lang == "auto" else source_lang
        segments = []
        with _whisper_lock:
            raw_segments, info = model.transcribe(
                str(vocals_wav),
                language=lang_arg,
                vad_filter=True,
                word_timestamps=True,
                hallucination_silence_threshold=2.0,
            )
            for idx, seg in enumerate(raw_segments):
                text = seg.text.strip()
                if not text:
                    continue
                segments.append({
                    "id": idx,
                    "start": round(float(seg.start), 3),
                    "end": round(float(seg.end), 3),
                    "speaker_id": "SPEAKER_00",
                    "original_text": text,
                })

    # Speaker diarization (pyannote if HF_TOKEN is set, otherwise lightweight acoustic clustering)
    diarize_turns = _run_diarization(vocals_wav, hf_token=hf_token)
    if diarize_turns:
        for seg in segments:
            seg["speaker_id"] = _match_speaker(seg["start"], seg["end"], diarize_turns)
    else:
        acoustic_fallback_diarization(vocals_wav, segments)

    # Build speaker profiles and extract clean reference audio samples (5-15s) for NeuTTS
    speakers = _extract_speaker_references(job_dir, vocals_wav, segments)
    return speakers, segments


def acoustic_fallback_diarization(vocals_wav: Path, segments: list[dict]) -> None:
    """
    Lightweight zero-token speaker separation fallback using spectral centroid
    and zero-crossing rate on the isolated vocals track. Splits into SPEAKER_00 /
    SPEAKER_01 when a clear bimodal voice difference exists.
    """
    if len(segments) < 2:
        return
    try:
        audio, sr = sf.read(str(vocals_wav))
        if audio.ndim > 1:
            audio = np.mean(audio, axis=1)

        centroids: list[float] = []
        valid_indices: list[int] = []
        for i, seg in enumerate(segments):
            s_idx = max(0, int(seg["start"] * sr))
            e_idx = min(len(audio), int(seg["end"] * sr))
            clip = audio[s_idx:e_idx]
            if len(clip) < 256 or float(np.sqrt(np.mean(clip ** 2))) < 1e-4:
                continue
            spec = np.abs(np.fft.rfft(clip))
            freqs = np.fft.rfftfreq(len(clip), d=1.0 / sr)
            denom = float(np.sum(spec))
            if denom > 0:
                centroid = float(np.sum(freqs * spec) / denom)
                centroids.append(centroid)
                valid_indices.append(i)

        if len(centroids) < 2:
            return

        vals = np.array(centroids, dtype=np.float32)
        c1, c2 = float(np.percentile(vals, 25)), float(np.percentile(vals, 75))
        # Only split if there is a meaningful spectral gap (> 180 Hz)
        if abs(c2 - c1) < 180.0:
            return

        for _ in range(5):
            g1 = vals[np.abs(vals - c1) <= np.abs(vals - c2)]
            g2 = vals[np.abs(vals - c1) > np.abs(vals - c2)]
            if len(g1) > 0:
                c1 = float(np.mean(g1))
            if len(g2) > 0:
                c2 = float(np.mean(g2))

        for seg_idx, cent in zip(valid_indices, centroids):
            segments[seg_idx]["speaker_id"] = (
                "SPEAKER_00" if abs(cent - c1) <= abs(cent - c2) else "SPEAKER_01"
            )
    except Exception as exc:
        logger.warning("Acoustic diarization fallback skipped (%s)", exc)


def _run_diarization(vocals_wav: Path, hf_token: Optional[str] = None) -> list[tuple[float, float, str]]:
    effective_token = (hf_token or settings.hf_token or "").strip()
    if not effective_token:
        logger.info("HF_TOKEN not set; using acoustic diarization fallback.")
        return []
    try:
        import torch
        from pyannote.audio import Pipeline

        pipeline = Pipeline.from_pretrained(
            "pyannote/speaker-diarization-3.1",
            token=effective_token,
        )
        audio_np, sr = sf.read(str(vocals_wav), dtype="float32")
        if audio_np.ndim == 1:
            waveform = torch.from_numpy(audio_np).unsqueeze(0)
        else:
            waveform = torch.from_numpy(audio_np.T)

        output = pipeline({"waveform": waveform, "sample_rate": int(sr)})
        annotation = (
            getattr(output, "exclusive_speaker_diarization", None)
            or getattr(output, "speaker_diarization", None)
            or output
        )
        turns = []
        for turn, _, speaker in annotation.itertracks(yield_label=True):
            turns.append((float(turn.start), float(turn.end), str(speaker)))
        return turns
    except Exception as exc:
        logger.warning("Pyannote diarization unavailable (%s); using acoustic fallback.", exc)
        return []


def _match_speaker(start: float, end: float, turns: list[tuple[float, float, str]]) -> str:
    best_speaker = "SPEAKER_00"
    best_overlap = 0.0
    for t_start, t_end, spk in turns:
        overlap = max(0.0, min(end, t_end) - max(start, t_start))
        if overlap > best_overlap:
            best_overlap = overlap
            best_speaker = spk
    return best_speaker


def _extract_speaker_references(
    job_dir: Path,
    vocals_wav: Path,
    segments: list[dict],
) -> list[dict]:
    refs_dir = job_dir / "refs"
    refs_dir.mkdir(parents=True, exist_ok=True)

    audio_data, sr = sf.read(str(vocals_wav))
    if audio_data.ndim > 1:
        audio_mono = np.mean(audio_data, axis=1)
    else:
        audio_mono = audio_data

    by_speaker: dict[str, list[dict]] = {}
    for seg in segments:
        by_speaker.setdefault(seg["speaker_id"], []).append(seg)

    speakers: list[dict] = []
    for spk_id, spk_segs in sorted(by_speaker.items()):
        total_dur = sum(max(0.0, s["end"] - s["start"]) for s in spk_segs)
        # Pick the best segment between 3s and 15s (or longest available) for NeuTTS cloning
        candidates = [s for s in spk_segs if 3.0 <= (s["end"] - s["start"]) <= 15.0]
        best_seg = (
            max(candidates, key=lambda s: s["end"] - s["start"])
            if candidates
            else max(spk_segs, key=lambda s: s["end"] - s["start"])
        )

        start_sample = max(0, int(best_seg["start"] * sr))
        end_sample = min(len(audio_mono), int(best_seg["end"] * sr))
        # Cap reference clip at 15 seconds
        max_samples = int(15.0 * sr)
        if end_sample - start_sample > max_samples:
            end_sample = start_sample + max_samples

        ref_filename = f"ref_{spk_id}.wav"
        ref_path = refs_dir / ref_filename
        sf.write(str(ref_path), audio_mono[start_sample:end_sample], sr)

        speakers.append({
            "id": spk_id,
            "label": spk_id.replace("SPEAKER_", "Voix "),
            "reference_audio_url": f"refs/{ref_filename}",
            "reference_text": best_seg["original_text"],
            "total_duration_sec": round(total_dur, 2),
        })

    return speakers
