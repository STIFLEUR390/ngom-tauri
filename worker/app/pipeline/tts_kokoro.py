import hashlib
import logging
import os
import threading
from pathlib import Path
from typing import Optional

import httpx
import soundfile as sf

from app.config import settings
from app.pipeline.phonetics import resolve_segment_tts_input
from app.pipeline.tts_audit import audit_tts_audio

logger = logging.getLogger(__name__)
_kokoro_engine = None
_kokoro_lock = threading.Lock()

_KOKORO_MODEL_URL = (
    "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx"
)
_KOKORO_VOICES_URL = (
    "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin"
)

_LANG_MAP = {
    "fr": "fr-fr",
    "en": "en-us",
    "es": "es",
    "it": "it",
    "pt": "pt-br",
    "ja": "ja",
    "zh": "cmn",
}


def _ensure_kokoro_files() -> tuple[Path, Path]:
    model_path = Path(settings.kokoro_model_path)
    voices_path = Path(settings.kokoro_voices_path)
    model_path.parent.mkdir(parents=True, exist_ok=True)
    voices_path.parent.mkdir(parents=True, exist_ok=True)

    for url, dest in [(_KOKORO_MODEL_URL, model_path), (_KOKORO_VOICES_URL, voices_path)]:
        if not dest.exists():
            logger.info("Downloading Kokoro asset %s -> %s", url, dest)
            tmp_dest = dest.with_suffix(dest.suffix + ".tmp")
            with httpx.stream("GET", url, follow_redirects=True, timeout=180.0) as resp:
                resp.raise_for_status()
                with open(tmp_dest, "wb") as f:
                    for chunk in resp.iter_bytes():
                        f.write(chunk)
            os.replace(tmp_dest, dest)
    return model_path, voices_path


def get_kokoro_engine():
    global _kokoro_engine
    with _kokoro_lock:
        if _kokoro_engine is not None:
            return _kokoro_engine

        from kokoro_onnx import Kokoro

        model_path, voices_path = _ensure_kokoro_files()
        logger.info("Loading Kokoro ONNX model=%s on CPU...", model_path)
        _kokoro_engine = Kokoro(str(model_path), str(voices_path))
        return _kokoro_engine


def synthesize_segments_with_kokoro(
    job_dir: Path,
    segments: list[dict],
    target_lang: str,
    voice: Optional[str] = None,
    pronunciation_lexicon: Optional[dict[str, str]] = None,
) -> list[Path]:
    """
    Synthesize each translated segment using Kokoro ONNX (fast CPU fixed-voice TTS)
    with phonetic normalization, optional IPA overrides, dirty-flag skip, and WAV audit.
    """
    tts_dir = job_dir / "tts"
    tts_dir.mkdir(parents=True, exist_ok=True)

    kokoro = get_kokoro_engine()
    selected_voice = voice or settings.kokoro_voice
    lang_code = _LANG_MAP.get(target_lang.lower(), target_lang.lower())

    output_paths: list[Path] = []
    for seg in segments:
        seg_id = seg["id"]
        out_path = tts_dir / f"seg_{seg_id:04d}.wav"

        if seg.get("dirty") is False and out_path.exists():
            output_paths.append(out_path)
            continue

        tts_input, is_phonemes = resolve_segment_tts_input(
            seg,
            target_lang=target_lang,
            custom_lexicon=pronunciation_lexicon,
            allow_ipa=True,
        )
        if not tts_input:
            continue

        sig_path = tts_dir / f"seg_{seg_id:04d}.sha256"
        sig = hashlib.sha256(
            f"kokoro|{selected_voice}|{lang_code}|{int(is_phonemes)}|{tts_input}".encode("utf-8")
        ).hexdigest()
        if out_path.exists() and sig_path.exists() and sig_path.read_text(encoding="utf-8") == sig:
            output_paths.append(out_path)
            continue

        samples = None
        sr = 24000
        for attempt in range(2):
            if is_phonemes:
                samples, sr = kokoro.create(
                    tts_input, voice=selected_voice, speed=1.0, lang=lang_code, is_phonemes=True
                )
            else:
                samples, sr = kokoro.create(
                    tts_input, voice=selected_voice, speed=1.0, lang=lang_code
                )
            ok, issues = audit_tts_audio(samples, sr)
            if ok:
                break
            if attempt == 0:
                logger.info("Retrying Kokoro seg_%04d after audit failure: %s", seg_id, issues)

        sf.write(str(out_path), samples, sr)
        sig_path.write_text(sig, encoding="utf-8")
        output_paths.append(out_path)

    return output_paths
