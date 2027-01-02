import contextlib
import io
import os
import shutil
import sys
import subprocess
from pathlib import Path
from typing import Optional

import pysrt
import webvtt


def _run(cmd: list[str], timeout: int = 600) -> None:
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=timeout)
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed ({' '.join(cmd)}): {proc.stderr[-2000:]}")


def _run_ytdlp_inprocess(args: list[str]) -> None:
    import yt_dlp

    buf = io.StringIO()
    exit_code = 0
    with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
        try:
            yt_dlp.main(args)
        except SystemExit as exc:
            code = exc.code
            exit_code = 0 if code is None else (code if isinstance(code, int) else 1)
        except Exception as exc:
            output = buf.getvalue()[-1500:]
            raise RuntimeError(f"Command failed (yt_dlp {' '.join(args)}): {output}\n{exc}") from exc
    if exit_code != 0:
        raise RuntimeError(f"Command failed (yt_dlp {' '.join(args)}): {buf.getvalue()[-2000:]}")


class MediaIngestError(RuntimeError):
    """Expected external/user media ingestion failure (e.g., YouTube 403/429/expired cookies)."""


def ingest_media(
    job_dir: Path,
    source_url: Optional[str] = None,
    video_path: Optional[str] = None,
    subtitle_path: Optional[str] = None,
    cookies_path: Optional[str] = None,
    user_agent: Optional[str] = None,
) -> tuple[Path, Path, Optional[list[dict]]]:
    """
    Download or copy input video, extract audio as WAV (44.1kHz stereo for Demucs),
    and parse optional .srt/.vtt subtitles.
    Returns: (normalized_video_path, extracted_audio_wav_path, optional_subtitles)
    """
    job_dir.mkdir(parents=True, exist_ok=True)
    target_video = job_dir / "original.mp4"

    if video_path and os.path.exists(video_path):
        src = Path(video_path)
        if src.suffix.lower() == ".mp4":
            shutil.copy2(video_path, target_video)
        else:
            _run([
                "ffmpeg", "-y",
                "-i", str(src),
                "-c:v", "copy",
                "-c:a", "aac",
                str(target_video),
            ])
    elif source_url:
        if not (source_url.startswith("http://") or source_url.startswith("https://")):
            raise ValueError("source_url must start with http:// or https://")
        has_cookies = bool(cookies_path and os.path.exists(cookies_path))
        base_args = [
            "--no-playlist",
            "--remote-components", "ejs:github",
            "-f", "bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo+bestaudio/best[ext=mp4]/best",
            "--merge-output-format", "mp4",
            "-o", str(target_video),
        ]
        if shutil.which("node"):
            base_args += ["--js-runtimes", "node"]
        if user_agent:
            base_args += ["--user-agent", user_agent]

        # Rotate cookie-compatible clients first, then cookieless fallbacks (avoid android_vr which requires GVS PO Token).
        if has_cookies:
            attempts: list[tuple[bool, Optional[str]]] = [
                (True, None),
                (True, "web_safari,web"),
                (True, "tv,web_safari"),
                (False, None),
                (False, "web_safari,web"),
                (False, "tv"),
            ]
        else:
            attempts = [
                (False, None),
                (False, "web_safari,web"),
                (False, "tv"),
                (False, "mweb"),
            ]

        last_exc: Optional[RuntimeError] = None
        try:
            for use_cookies, client_spec in attempts:
                ytdlp_args = list(base_args)
                if use_cookies and cookies_path:
                    ytdlp_args += ["--cookies", cookies_path]
                if client_spec:
                    ytdlp_args += ["--extractor-args", f"youtube:player_client={client_spec}"]
                ytdlp_args += ["--", source_url]
                try:
                    if getattr(sys, "frozen", False):
                        _run_ytdlp_inprocess(ytdlp_args)
                    else:
                        ytdlp = shutil.which("yt-dlp")
                        cmd = [ytdlp] if ytdlp else [sys.executable, "-m", "yt_dlp"]
                        _run(cmd + ytdlp_args)
                    last_exc = None
                    break
                except RuntimeError as exc:
                    last_exc = exc
                    err_low = str(exc).lower()
                    # Stop immediately on rate-limit/antibot to protect user IP
                    if "429" in err_low or "too many requests" in err_low:
                        raise MediaIngestError(
                            f"YouTube limite temporairement les requêtes (HTTP 429). Réessayez plus tard. Détail: {exc}"
                        ) from exc
                    if use_cookies and cookies_path and (
                        "cookies are no longer valid" in err_low
                        or "sign in to confirm" in err_low
                    ):
                        try:
                            p = Path(cookies_path).resolve()
                            if p.is_relative_to(job_dir.resolve()):
                                p.unlink(missing_ok=True)
                        except (OSError, ValueError):
                            pass
                        raise MediaIngestError(
                            "Les cookies YouTube ont expiré ou ont été révoqués par YouTube et ont été supprimés. "
                            "Exportez de nouveaux cookies depuis une fenêtre de navigation privée (youtube.com/robots.txt) puis fermez-la. "
                            f"Détail: {exc}"
                        ) from exc
                    # Otherwise try next client/cookie combination in rotation
            if last_exc is not None:
                err_low = str(last_exc).lower()
                if "403" in err_low or "forbidden" in err_low:
                    raise MediaIngestError(
                        "YouTube a bloqué le téléchargement de la vidéo (HTTP 403 Forbidden). "
                        "Rafraîchissez vos cookies YouTube via l'extension ou vérifiez que la vidéo est accessible. "
                        f"Détail: {last_exc}"
                    ) from last_exc
                raise MediaIngestError(str(last_exc)) from last_exc
        finally:
            # Only remove per-job cookie files; persisted (shared) cookies live 7 days.
            if cookies_path:
                try:
                    p = Path(cookies_path)
                    if p.is_relative_to(job_dir):
                        p.unlink(missing_ok=True)
                except (OSError, ValueError):
                    pass
    else:
        raise ValueError("Either source_url or video_path must be provided.")

    ffprobe = shutil.which("ffprobe")
    if ffprobe:
        probe = subprocess.run(
            [
                ffprobe,
                "-v", "error",
                "-select_streams", "a",
                "-show_entries", "stream=index",
                "-of", "csv=p=0",
                str(target_video),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if probe.returncode == 0 and not probe.stdout.strip():
            raise ValueError("Input video has no audio stream to dub.")

    extracted_audio = job_dir / "audio.wav"
    _run([
        "ffmpeg", "-y",
        "-i", str(target_video),
        "-vn",
        "-acodec", "pcm_s16le",
        "-ar", "44100",
        "-ac", "2",
        str(extracted_audio),
    ])

    parsed_subs = None
    if subtitle_path and os.path.exists(subtitle_path):
        parsed_subs = parse_subtitles(Path(subtitle_path))

    return target_video, extracted_audio, parsed_subs


def parse_subtitles(sub_path: Path) -> list[dict]:
    ext = sub_path.suffix.lower()
    segments: list[dict] = []

    if ext == ".srt":
        subs = pysrt.open(str(sub_path), encoding="utf-8")
        for idx, item in enumerate(subs):
            start = item.start.ordinal / 1000.0
            end = item.end.ordinal / 1000.0
            text = item.text.replace("\n", " ").strip()
            if text:
                segments.append({
                    "id": idx,
                    "start": round(start, 3),
                    "end": round(end, 3),
                    "speaker_id": "SPEAKER_00",
                    "original_text": text,
                })
    elif ext == ".vtt":
        for idx, caption in enumerate(webvtt.read(str(sub_path))):
            start = _vtt_time_to_sec(caption.start)
            end = _vtt_time_to_sec(caption.end)
            text = caption.text.replace("\n", " ").strip()
            if text:
                segments.append({
                    "id": idx,
                    "start": round(start, 3),
                    "end": round(end, 3),
                    "speaker_id": "SPEAKER_00",
                    "original_text": text,
                })
    else:
        raise ValueError(f"Unsupported subtitle format: {ext}. Use .srt or .vtt.")

    return segments


def _vtt_time_to_sec(ts: str) -> float:
    parts = ts.strip().split(":")
    if len(parts) == 3:
        h, m, s = parts
        return int(h) * 3600 + int(m) * 60 + float(s)
    elif len(parts) == 2:
        m, s = parts
        return int(m) * 60 + float(s)
    return float(ts)
