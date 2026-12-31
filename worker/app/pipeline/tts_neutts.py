import hashlib
import logging
import re
import threading
from pathlib import Path
from typing import Optional

import numpy as np
import soundfile as sf

from app.config import settings
from app.pipeline.phonetics import resolve_segment_tts_input
from app.pipeline.tts_audit import audit_tts_audio

logger = logging.getLogger(__name__)
_tts_engines: dict[str, object] = {}
_neutts_lock = threading.Lock()


def get_neutts_engine(model_repo: Optional[str] = None):
    repo = (model_repo or settings.neutts_model).strip()
    with _neutts_lock:
        if repo in _tts_engines:
            return _tts_engines[repo]

        try:
            from neutts import NeuTTSMini

            logger.info("Loading NeuTTS model=%s on CPU...", repo)
            engine = NeuTTSMini(backbone_repo=repo, language="en")
            _tts_engines[repo] = engine
            return engine
        except ImportError as exc:
            raise RuntimeError(
                "NeuTTS package is not installed. Install with: pip install git+https://github.com/neuphonic/neutts.git"
            ) from exc


def chunk_text_for_neutts(text: str, max_chars: int = 240) -> list[str]:
    """
    Split long segments into sentence-aware chunks so NeuTTS's 2048-token
    context window (~30s audio including reference prompt) is never exceeded.
    """
    cleaned = " ".join(text.split())
    if len(cleaned) <= max_chars:
        return [cleaned] if cleaned else []

    sentences = re.split(r"(?<=[.!?])\s+", cleaned)
    chunks: list[str] = []
    current = ""
    for sent in sentences:
        if not current:
            current = sent
        elif len(current) + 1 + len(sent) <= max_chars:
            current = f"{current} {sent}"
        else:
            chunks.append(current)
            current = sent
    if current:
        chunks.append(current)
    return chunks


def _is_clean_reference(ref_path: Path, min_sec: float = 1.5) -> bool:
    if not ref_path.exists():
        return False
    try:
        info = sf.info(str(ref_path))
        return info.duration >= min_sec
    except Exception:
        return False


def synthesize_segments_with_neutts(
    job_dir: Path,
    speakers: list[dict],
    segments: list[dict],
    neutts_model: Optional[str] = None,
    target_lang: str = "fr",
    pronunciation_lexicon: Optional[dict[str, str]] = None,
) -> list[Path]:
    """
    Clone each speaker's voice using their reference WAV + reference text via NeuTTS,
    borrow clean reference candidates when missing/too short, audit synthesized WAVs
    with 1 auto-retry on defects, and skip unchanged segments when dirty=False.
    """
    tts_dir = job_dir / "tts"
    tts_dir.mkdir(parents=True, exist_ok=True)

    engine = get_neutts_engine(neutts_model)
    speaker_map = {s["id"]: s for s in speakers}
    voice_ready: set[str] = set()
    resolved_job = job_dir.resolve()

    # Collect clean reference candidates for cross-speaker fallback
    fallback_ref: Optional[tuple[Path, str]] = None
    for spk in speakers:
        ref_rel = spk.get("reference_audio_url")
        ref_text = spk.get("reference_text", "") or ""
        if ref_rel and ref_text:
            candidate = (resolved_job / ref_rel.lstrip("/")).resolve()
            if candidate.is_relative_to(resolved_job) and _is_clean_reference(candidate):
                fallback_ref = (candidate, ref_text)
                break

    for spk_id, spk in speaker_map.items():
        ref_rel: Optional[str] = spk.get("reference_audio_url")
        ref_text = spk.get("reference_text", "") or ""
        ref_path: Optional[Path] = None
        if ref_rel:
            candidate = (resolved_job / ref_rel.lstrip("/")).resolve()
            if candidate.is_relative_to(resolved_job) and _is_clean_reference(candidate):
                ref_path = candidate
            else:
                logger.warning("Reference audio invalid/too short for %s, checking fallback", spk_id)

        if ref_path is None and fallback_ref is not None:
            ref_path, ref_text = fallback_ref

        voice_id = f"{job_dir.name}_{spk_id}"
        if ref_path is not None and ref_path.exists() and ref_text:
            try:
                with _neutts_lock:
                    engine.add_voice(voice_id, str(ref_path), ref_text)
                voice_ready.add(spk_id)
            except Exception as exc:
                logger.warning("NeuTTS add_voice failed for %s: %s", spk_id, exc)

    output_paths: list[Path] = []
    for seg in segments:
        seg_id = seg["id"]
        spk_id = seg["speaker_id"]
        out_path = tts_dir / f"seg_{seg_id:04d}.wav"

        if seg.get("dirty") is False and out_path.exists():
            output_paths.append(out_path)
            continue

        tts_text, _ = resolve_segment_tts_input(
            seg,
            target_lang=target_lang,
            custom_lexicon=pronunciation_lexicon,
            allow_ipa=False,
        )

        chunks = chunk_text_for_neutts(tts_text)
        if not chunks:
            continue

        has_voice = spk_id in voice_ready
        voice_id = f"{job_dir.name}_{spk_id}"
        lang_code = target_lang.lower().split("-")[0] if target_lang else "en"
        repo_name = (neutts_model or settings.neutts_model).strip()
        sig_path = tts_dir / f"seg_{seg_id:04d}.sha256"
        sig = hashlib.sha256(
            f"neutts|{repo_name}|{voice_id if has_voice else ''}|{lang_code}|{tts_text}".encode("utf-8")
        ).hexdigest()
        if out_path.exists() and sig_path.exists() and sig_path.read_text(encoding="utf-8") == sig:
            output_paths.append(out_path)
            continue

        combined = np.array([], dtype=np.float32)
        for attempt in range(2):
            audio_parts = []
            for chunk in chunks:
                with _neutts_lock:
                    wav = engine.infer(chunk, speaker=voice_id if has_voice else None, language=lang_code)
                audio_parts.append(np.asarray(wav, dtype=np.float32))
            combined = np.concatenate(audio_parts) if len(audio_parts) > 1 else audio_parts[0]
            ok, issues = audit_tts_audio(combined, engine.sample_rate)
            if ok:
                break
            if attempt == 0:
                logger.info("Retrying NeuTTS seg_%04d after audit failure: %s", seg_id, issues)

        sf.write(str(out_path), combined, engine.sample_rate)
        sig_path.write_text(sig, encoding="utf-8")
        output_paths.append(out_path)

    return output_paths


def synthesize_single_neutts_wav(
    text: str,
    out_path: Path,
    ref_audio_path: Optional[str] = None,
    ref_text: str = "",
    target_lang: str = "fr",
    neutts_model: Optional[str] = None,
) -> Path:
    """Synthesize a single WAV file using NeuTTS, optionally cloning a reference audio."""
    engine = get_neutts_engine(neutts_model)
    chunks = chunk_text_for_neutts(text)
    if not chunks:
        raise ValueError("Empty text; no audio generated.")

    speaker_id: Optional[str] = None
    if ref_audio_path:
        ref_p = Path(ref_audio_path)
        if not ref_p.is_file():
            raise FileNotFoundError(f"Reference audio not found: {ref_audio_path}")
        speaker_id = f"clone_{hashlib.sha256(f'{ref_p}|{ref_text}'.encode('utf-8')).hexdigest()[:12]}"
        with _neutts_lock:
            engine.add_voice(speaker_id, str(ref_p), ref_text or "Bonjour.")

    lang_code = target_lang.lower().split("-")[0] if target_lang else "fr"
    audio_parts = []
    for chunk in chunks:
        with _neutts_lock:
            wav = engine.infer(chunk, speaker=speaker_id, language=lang_code)
        audio_parts.append(np.asarray(wav, dtype=np.float32))
    combined = np.concatenate(audio_parts) if len(audio_parts) > 1 else audio_parts[0]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    sf.write(str(out_path), combined, engine.sample_rate)
    return out_path

