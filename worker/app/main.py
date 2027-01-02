import logging
import os
import sys
from pathlib import Path
from typing import Optional

from fastapi import FastAPI, HTTPException
from pydantic import BaseModel


class _SafeTextStream:
    """Wrap stdout/stderr so BrokenPipeError or closed handles never crash tqdm/logging."""

    def __init__(self, stream):
        self._stream = stream
        self.encoding = getattr(stream, "encoding", None) or "utf-8"
        self.errors = getattr(stream, "errors", None) or "replace"

    def write(self, data):
        if self._stream is None:
            return len(data) if isinstance(data, str) else 0
        try:
            return self._stream.write(data)
        except (BrokenPipeError, OSError):
            self._stream = None
            return len(data) if isinstance(data, str) else 0

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def flush(self):
        if self._stream is None:
            return
        try:
            self._stream.flush()
        except (BrokenPipeError, OSError):
            self._stream = None

    def isatty(self):
        if self._stream is None:
            return False
        try:
            return bool(self._stream.isatty())
        except Exception:
            return False

    def __getattr__(self, name):
        if self._stream is None:
            raise AttributeError(name)
        return getattr(self._stream, name)


def _install_safe_stdio() -> None:
    if not isinstance(sys.stdout, _SafeTextStream):
        sys.stdout = _SafeTextStream(sys.stdout)
    if not isinstance(sys.stderr, _SafeTextStream):
        sys.stderr = _SafeTextStream(sys.stderr)


_install_safe_stdio()

from app.config import settings
from app.pipeline.ingest import MediaIngestError, ingest_media
from app.pipeline.separate import separate_vocals_and_music
from app.pipeline.transcribe import transcribe_and_diarize
from app.pipeline.translate import translate_segments
from app.pipeline.tts_kokoro import synthesize_segments_with_kokoro
from app.pipeline.tts_supertonic import (
    synthesize_segments_with_supertonic,
    synthesize_single_supertonic_wav,
)
from app.pipeline.tts_neutts import (
    synthesize_segments_with_neutts,
    synthesize_single_neutts_wav,
)
from app.pipeline.mix import time_stretch_and_mix

logging.basicConfig(level=logging.INFO)
logger = logging.getLogger(__name__)

if settings.sentry_dsn:
    try:
        import sentry_sdk
        from sentry_sdk.integrations.fastapi import FastApiIntegration
        from sentry_sdk.integrations.logging import LoggingIntegration

        sentry_sdk.init(
            dsn=settings.sentry_dsn,
            environment=settings.sentry_environment,
            traces_sample_rate=settings.sentry_traces_sample_rate,
            integrations=[
                FastApiIntegration(),
                LoggingIntegration(
                    level=logging.INFO,
                    breadcrumb_level=logging.INFO,
                    event_level=logging.ERROR,
                ),
            ],
        )
        logger.info("Sentry initialized for worker (env=%s)", settings.sentry_environment)
    except ImportError:
        logger.warning("SENTRY_DSN is set but sentry-sdk is not installed.")

app = FastAPI(title="Ngom CPU AI Worker", version="0.2.0")


class AnalyzeRequest(BaseModel):
    job_id: str
    source_url: Optional[str] = None
    video_path: Optional[str] = None
    subtitle_path: Optional[str] = None
    cookies_path: Optional[str] = None
    user_agent: Optional[str] = None
    source_lang: str = "auto"
    target_lang: str = "fr"
    translation_provider: str = "local"
    subtitles_already_translated: bool = False
    llm_base_url: Optional[str] = None
    llm_model: Optional[str] = None
    api_key: Optional[str] = None
    hf_token: Optional[str] = None
    skip_separation: bool = False
    separation_model: Optional[str] = None


class SynthesizeRequest(BaseModel):
    job_id: str
    target_lang: str
    speakers: list[dict]
    segments: list[dict]
    tts_engine: Optional[str] = None
    neutts_model: Optional[str] = None
    kokoro_voice: Optional[str] = None
    supertonic_voice: Optional[str] = None
    max_speedup_ratio: Optional[float] = None
    ducking_db: Optional[float] = None
    burn_subtitles: bool = False
    dual_track_mkv: bool = False
    pronunciation_lexicon: Optional[dict[str, str]] = None


class AutoClipRequest(BaseModel):
    job_id: str
    segments: list[dict]
    max_clips: int = 3
    min_duration_sec: float = 15.0
    max_duration_sec: float = 60.0
    burn_subtitles: bool = True
    llm_base_url: Optional[str] = None
    llm_model: Optional[str] = None
    api_key: Optional[str] = None


class RegenerateSegmentRequest(BaseModel):
    job_id: str
    target_lang: str = "fr"
    speakers: list[dict]
    segment: dict
    tts_engine: Optional[str] = None
    neutts_model: Optional[str] = None
    kokoro_voice: Optional[str] = None
    supertonic_voice: Optional[str] = None
    pronunciation_lexicon: Optional[dict[str, str]] = None


@app.get("/health")
def health():
    return {"status": "ok", "service": "ngom-worker-cpu"}


class WarmupRequest(BaseModel):
    tts_engine: Optional[str] = None
    neutts_model: Optional[str] = None


@app.post("/warmup")
def warmup(req: Optional[WarmupRequest] = None):
    engine = ((req.tts_engine if req else None) or settings.tts_engine or "supertonic").lower()
    result: dict[str, Optional[str]] = {"asr": "ok"}

    if engine in ("supertonic", "all"):
        try:
            from app.pipeline.tts_supertonic import get_supertonic_engine

            get_supertonic_engine()
            result["supertonic"] = "ok"
        except Exception as exc:
            result["supertonic"] = f"error: {exc}"

    if engine in ("neutts", "all"):
        try:
            from app.pipeline.tts_neutts import get_neutts_engine

            get_neutts_engine(req.neutts_model if req else None)
            result["neutts"] = "ok"
        except Exception as exc:
            result["neutts"] = f"error: {exc}"

    if engine in ("kokoro", "all"):
        try:
            from app.pipeline.tts_kokoro import get_kokoro_engine

            get_kokoro_engine()
            result["kokoro"] = "ok"
        except Exception as exc:
            result["kokoro"] = f"error: {exc}"

    status = "ok" if all(v == "ok" for v in result.values()) else "partial"
    return {"status": status, "details": result}


def _safe_media_path(raw_path: str, label: str = "path") -> Path:
    if not raw_path or not raw_path.strip():
        raise HTTPException(status_code=400, detail=f"Invalid {label}")
    base = Path(settings.media_dir).resolve()
    resolved = Path(raw_path.strip()).resolve()
    if not resolved.is_relative_to(base):
        raise HTTPException(status_code=403, detail=f"{label} must be inside MEDIA_DIR")
    return resolved


def _safe_job_dir(job_id: str) -> Path:
    if not job_id or "/" in job_id or "\\" in job_id or ".." in job_id:
        raise HTTPException(status_code=400, detail="Invalid job_id")
    base = Path(settings.media_dir).resolve()
    job_dir = (base / job_id).resolve()
    if not job_dir.is_relative_to(base) or job_dir == base:
        raise HTTPException(status_code=400, detail="Invalid job_id path")
    return job_dir


@app.post("/analyze")
def analyze(req: AnalyzeRequest):
    job_dir = _safe_job_dir(req.job_id)
    video_path_in = str(_safe_media_path(req.video_path, "video_path")) if req.video_path else None
    subtitle_path_in = str(_safe_media_path(req.subtitle_path, "subtitle_path")) if req.subtitle_path else None
    cookies_path_in = str(_safe_media_path(req.cookies_path, "cookies_path")) if req.cookies_path else None
    try:
        video_path, audio_wav, existing_subs = ingest_media(
            job_dir=job_dir,
            source_url=req.source_url,
            video_path=video_path_in,
            subtitle_path=subtitle_path_in,
            cookies_path=cookies_path_in,
            user_agent=req.user_agent,
        )
        vocals_wav, _accompaniment_wav = separate_vocals_and_music(
            job_dir,
            audio_wav,
            skip_separation=req.skip_separation,
            model_filename=req.separation_model,
        )
        speakers, segments = transcribe_and_diarize(
            job_dir=job_dir,
            vocals_wav=vocals_wav,
            source_lang=req.source_lang,
            existing_subtitles=existing_subs,
            hf_token=req.hf_token,
        )
        if req.subtitles_already_translated and existing_subs:
            for seg in segments:
                seg["translated_text"] = seg["original_text"]
        else:
            segments = translate_segments(
                segments=segments,
                source_lang=req.source_lang,
                target_lang=req.target_lang,
                provider=req.translation_provider,
                llm_base_url=req.llm_base_url,
                llm_model=req.llm_model,
                api_key=req.api_key,
            )
        return {
            "speakers": speakers,
            "segments": segments,
            "original_video_rel": video_path.name,
        }
    except (MediaIngestError, ValueError) as exc:
        logger.warning("Analyze pipeline rejected for job %s: %s", req.job_id, exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("Analyze pipeline failed for job %s", req.job_id)
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/synthesize")
def synthesize(req: SynthesizeRequest):
    job_dir = _safe_job_dir(req.job_id)
    try:
        original_video = job_dir / "original.mp4"
        accompaniment_wav = job_dir / "separated" / "no_vocals.wav"
        if not accompaniment_wav.exists():
            accompaniment_wav = (
                job_dir / "separated" / settings.demucs_model / "audio" / "no_vocals.wav"
            )

        if not original_video.exists() or not accompaniment_wav.exists():
            raise FileNotFoundError("Missing analyzed media artifacts for synthesis.")

        engine = (req.tts_engine or settings.tts_engine).lower().strip()
        if engine == "supertonic":
            synthesize_segments_with_supertonic(
                job_dir=job_dir,
                segments=req.segments,
                target_lang=req.target_lang,
                voice=req.supertonic_voice,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )
        elif engine == "kokoro":
            synthesize_segments_with_kokoro(
                job_dir=job_dir,
                segments=req.segments,
                target_lang=req.target_lang,
                voice=req.kokoro_voice,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )
        else:
            synthesize_segments_with_neutts(
                job_dir=job_dir,
                speakers=req.speakers,
                segments=req.segments,
                neutts_model=req.neutts_model,
                target_lang=req.target_lang,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )

        dubbed_video, mixed_wav, srt_path, updated_segments = time_stretch_and_mix(
            job_dir=job_dir,
            original_video=original_video,
            accompaniment_wav=accompaniment_wav,
            segments=req.segments,
            max_speedup_ratio=req.max_speedup_ratio,
            ducking_db=req.ducking_db,
            burn_subtitles=req.burn_subtitles,
            dual_track_mkv=req.dual_track_mkv,
        )
        return {
            "dubbed_video_rel": dubbed_video.name,
            "audio_wav_rel": mixed_wav.name,
            "subtitle_srt_rel": srt_path.name,
            "segments": updated_segments,
        }
    except (ValueError, FileNotFoundError) as exc:
        logger.warning("Synthesize pipeline rejected for job %s: %s", req.job_id, exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("Synthesize pipeline failed for job %s", req.job_id)
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/autoclip")
def autoclip(req: AutoClipRequest):
    job_dir = _safe_job_dir(req.job_id)
    try:
        from app.pipeline.autoclip import generate_autoclips_9_16

        clips = generate_autoclips_9_16(
            job_dir=job_dir,
            segments=req.segments,
            max_clips=req.max_clips,
            min_duration_sec=req.min_duration_sec,
            max_duration_sec=req.max_duration_sec,
            burn_subtitles=req.burn_subtitles,
            llm_base_url=req.llm_base_url,
            llm_model=req.llm_model,
            api_key=req.api_key,
        )
        return {"job_id": req.job_id, "clips": clips}
    except (ValueError, FileNotFoundError) as exc:
        logger.warning("AutoClip rejected for job %s: %s", req.job_id, exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("AutoClip failed for job %s", req.job_id)
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/regenerate_segment")
def regenerate_segment(req: RegenerateSegmentRequest):
    job_dir = _safe_job_dir(req.job_id)
    try:
        engine = (req.tts_engine or settings.tts_engine).lower().strip()
        if engine == "supertonic":
            paths = synthesize_segments_with_supertonic(
                job_dir=job_dir,
                segments=[req.segment],
                target_lang=req.target_lang,
                voice=req.supertonic_voice,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )
        elif engine == "kokoro":
            paths = synthesize_segments_with_kokoro(
                job_dir=job_dir,
                segments=[req.segment],
                target_lang=req.target_lang,
                voice=req.kokoro_voice,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )
        else:
            paths = synthesize_segments_with_neutts(
                job_dir=job_dir,
                speakers=req.speakers,
                segments=[req.segment],
                neutts_model=req.neutts_model,
                target_lang=req.target_lang,
                pronunciation_lexicon=req.pronunciation_lexicon,
            )

        if not paths:
            raise ValueError("Empty text; no audio generated.")
        rel_path = paths[0].relative_to(job_dir).as_posix()
        return {
            "segment_id": req.segment["id"],
            "audio_rel": rel_path,
        }
    except (ValueError, FileNotFoundError) as exc:
        logger.warning("Segment regeneration rejected for job %s: %s", req.job_id, exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("Segment regeneration failed for job %s", req.job_id)
        raise HTTPException(status_code=500, detail=str(exc)) from exc


class TtsCloneRequest(BaseModel):
    text: str
    out_path: str
    ref_audio_path: Optional[str] = None
    ref_text: str = ""
    target_lang: str = "fr"
    neutts_model: Optional[str] = None


def _safe_tts_path(raw_path: str, label: str = "path", require_wav: bool = True) -> Path:
    if not raw_path or not raw_path.strip():
        raise HTTPException(status_code=400, detail=f"Invalid {label}")
    resolved = Path(raw_path.strip()).resolve()
    allowed_roots = [Path(settings.media_dir).resolve()]
    story_dir = os.getenv("STORY_DATA_DIR", "").strip()
    if story_dir:
        allowed_roots.append(Path(story_dir).resolve())
    if not any(resolved.is_relative_to(root) for root in allowed_roots):
        raise HTTPException(status_code=403, detail=f"{label} must be inside an allowed data directory")
    if require_wav and resolved.suffix.lower() != ".wav":
        raise HTTPException(status_code=400, detail=f"{label} must be a .wav file")
    return resolved


@app.post("/tts_clone")
def tts_clone(req: TtsCloneRequest):
    out_path = _safe_tts_path(req.out_path, "out_path")
    ref_audio_path = str(_safe_tts_path(req.ref_audio_path, "ref_audio_path", require_wav=False)) if req.ref_audio_path else None
    try:
        out = synthesize_single_neutts_wav(
            text=req.text,
            out_path=out_path,
            ref_audio_path=ref_audio_path,
            ref_text=req.ref_text,
            target_lang=req.target_lang,
            neutts_model=req.neutts_model,
        )
        return {"ok": True, "out_path": str(out)}
    except (ValueError, FileNotFoundError) as exc:
        logger.warning("TTS clone rejected: %s", exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("TTS clone failed")
        raise HTTPException(status_code=500, detail=str(exc)) from exc


class TtsSupertonicRequest(BaseModel):
    text: str
    out_path: str
    voice: Optional[str] = None
    target_lang: str = "fr"
    speed: float = 1.05


@app.post("/tts_supertonic")
def tts_supertonic(req: TtsSupertonicRequest):
    out_path = _safe_tts_path(req.out_path, "out_path")
    try:
        out = synthesize_single_supertonic_wav(
            text=req.text,
            out_path=out_path,
            voice=req.voice,
            target_lang=req.target_lang,
            speed=req.speed,
        )
        return {"ok": True, "out_path": str(out)}
    except (ValueError, FileNotFoundError) as exc:
        logger.warning("Supertonic TTS rejected: %s", exc)
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except Exception as exc:
        logging.exception("Supertonic TTS failed")
        raise HTTPException(status_code=500, detail=str(exc)) from exc

