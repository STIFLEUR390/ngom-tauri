import hashlib
import logging
import os
import threading
from pathlib import Path
from typing import Optional

import numpy as np
import soundfile as sf

from app.config import settings
from app.pipeline.phonetics import resolve_segment_tts_input
from app.pipeline.tts_audit import audit_tts_audio
from app.pipeline.tts_kokoro import synthesize_segments_with_kokoro

logger = logging.getLogger(__name__)
_supertonic_engine = None
_supertonic_lock = threading.Lock()

SUPERTONIC_VOICES = ("F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5")
SUPERTONIC_SUPPORTED_LANGS = {
    "ar", "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de",
    "el", "hi", "hu", "id", "it", "ja", "ko", "lv", "lt", "pl", "pt",
    "ro", "ru", "sk", "sl", "es", "sv", "tr", "uk", "vi",
}


def _resolve_model_dir() -> Path:
    env_dir = os.getenv("SUPERTONIC_CACHE_DIR", "").strip()
    if env_dir:
        return Path(env_dir)
    return Path(settings.supertonic_cache_dir)


def get_supertonic_engine():
    global _supertonic_engine
    with _supertonic_lock:
        if _supertonic_engine is not None:
            return _supertonic_engine

        from supertonic import TTS

        model_dir = _resolve_model_dir()
        model_dir.mkdir(parents=True, exist_ok=True)
        logger.info("Loading Supertonic 3 ONNX model (dir=%s) on CPU...", model_dir)
        _supertonic_engine = TTS(
            model="supertonic-3",
            model_dir=model_dir,
            auto_download=True,
        )
        return _supertonic_engine


def _normalize_lang(target_lang: str) -> Optional[str]:
    code = (target_lang or "").strip().lower().split("-")[0]
    if code in SUPERTONIC_SUPPORTED_LANGS:
        return code
    return None


def _normalize_voice(voice: Optional[str]) -> str:
    candidate = (voice or settings.supertonic_voice or "F1").strip().upper()
    if candidate in SUPERTONIC_VOICES:
        return candidate
    return "F1"


def synthesize_single_supertonic_wav(
    text: str,
    out_path: Path,
    voice: Optional[str] = None,
    target_lang: str = "fr",
    speed: float = 1.05,
    total_steps: int = 8,
) -> Path:
    lang_code = _normalize_lang(target_lang)
    if lang_code is None:
        raise ValueError(
            f"Langue '{target_lang}' non supportée par Supertonic 3 (utiliser Kokoro ONNX en repli)."
        )

    tts = get_supertonic_engine()
    selected_voice = _normalize_voice(voice)
    style = tts.get_voice_style(voice_name=selected_voice)
    sr = int(getattr(tts, "sample_rate", 44100))

    samples = None
    for attempt in range(2):
        wav, _duration = tts.synthesize(
            text=text,
            voice_style=style,
            total_steps=total_steps,
            speed=max(0.7, min(2.0, float(speed))),
            lang=lang_code,
            verbose=False,
        )
        samples = np.asarray(wav, dtype=np.float32).squeeze()
        ok, issues = audit_tts_audio(samples, sr)
        if ok:
            break
        if attempt == 0:
            logger.info("Retrying Supertonic 3 after audit failure: %s", issues)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = out_path.with_suffix(".part.wav")
    sf.write(str(tmp_path), samples, sr, subtype="PCM_16")
    os.replace(tmp_path, out_path)
    return out_path


def synthesize_segments_with_supertonic(
    job_dir: Path,
    segments: list[dict],
    target_lang: str,
    voice: Optional[str] = None,
    pronunciation_lexicon: Optional[dict[str, str]] = None,
) -> list[Path]:
    """
    Synthesize each translated segment using Supertonic 3 (99M ONNX, 31 languages, 44.1kHz).
    Automatically falls back to Kokoro ONNX for unsupported languages such as Chinese (zh/cmn).
    """
    lang_code = _normalize_lang(target_lang)
    if lang_code is None:
        logger.info(
            "Target language '%s' is outside Supertonic 3's 31 languages; falling back to Kokoro ONNX.",
            target_lang,
        )
        return synthesize_segments_with_kokoro(
            job_dir=job_dir,
            segments=segments,
            target_lang=target_lang,
            pronunciation_lexicon=pronunciation_lexicon,
        )

    tts_dir = job_dir / "tts"
    tts_dir.mkdir(parents=True, exist_ok=True)

    tts = get_supertonic_engine()
    selected_voice = _normalize_voice(voice)
    style = tts.get_voice_style(voice_name=selected_voice)
    sr = int(getattr(tts, "sample_rate", 44100))

    output_paths: list[Path] = []
    for seg in segments:
        seg_id = seg["id"]
        out_path = tts_dir / f"seg_{seg_id:04d}.wav"

        if seg.get("dirty") is False and out_path.exists():
            output_paths.append(out_path)
            continue

        tts_input, _ = resolve_segment_tts_input(
            seg,
            target_lang=target_lang,
            custom_lexicon=pronunciation_lexicon,
            allow_ipa=False,
        )
        if not tts_input:
            continue

        sig_path = tts_dir / f"seg_{seg_id:04d}.sha256"
        sig = hashlib.sha256(
            f"supertonic3|{selected_voice}|{lang_code}|{tts_input}".encode("utf-8")
        ).hexdigest()
        if out_path.exists() and sig_path.exists() and sig_path.read_text(encoding="utf-8") == sig:
            output_paths.append(out_path)
            continue

        samples = None
        for attempt in range(2):
            wav, _duration = tts.synthesize(
                text=tts_input,
                voice_style=style,
                total_steps=8,
                speed=1.05,
                lang=lang_code,
                verbose=False,
            )
            samples = np.asarray(wav, dtype=np.float32).squeeze()
            ok, issues = audit_tts_audio(samples, sr)
            if ok:
                break
            if attempt == 0:
                logger.info("Retrying Supertonic 3 seg_%04d after audit failure: %s", seg_id, issues)

        sf.write(str(out_path), samples, sr, subtype="PCM_16")
        sig_path.write_text(sig, encoding="utf-8")
        output_paths.append(out_path)

    return output_paths
