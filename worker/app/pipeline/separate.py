import logging
import shutil
import threading
from pathlib import Path
from typing import Optional

import numpy as np
import soundfile as sf

from app.config import settings

logger = logging.getLogger(__name__)

_separator_cache: dict[str, object] = {}
_separator_lock = threading.Lock()


def get_separator(model_filename: Optional[str] = None):
    model_name = (model_filename or settings.separation_model or "Kim_Vocal_2.onnx").strip()
    with _separator_lock:
        if model_name not in _separator_cache:
            from audio_separator.separator import Separator

            models_dir = Path(settings.separation_models_dir)
            models_dir.mkdir(parents=True, exist_ok=True)
            sep = Separator(
                log_level=logging.INFO,
                model_file_dir=str(models_dir),
                output_format="WAV",
                mdx_params={
                    "hop_length": 1024,
                    "segment_size": 256,
                    "overlap": 0.25,
                    "batch_size": 1,
                    "enable_denoise": False,
                },
            )
            sep.load_model(model_filename=model_name)
            _separator_cache[model_name] = sep
        return _separator_cache[model_name]


def separate_vocals_and_music(
    job_dir: Path,
    audio_wav: Path,
    skip_separation: bool = False,
    model_filename: Optional[str] = None,
) -> tuple[Path, Path]:
    """
    Split audio into clean vocals and background accompaniment/music on CPU using
    audio-separator MDX-Net ONNX (Kim_Vocal_2.onnx by default), or bypass separation
    in fast mode for speech-only videos.
    Returns: (vocals_wav_path, accompaniment_wav_path)
    """
    sep_out = job_dir / "separated"
    sep_out.mkdir(parents=True, exist_ok=True)
    vocals = sep_out / "vocals.wav"
    accompaniment = sep_out / "no_vocals.wav"

    if skip_separation:
        logger.info("Fast mode: skipping vocal/music separation for %s", audio_wav)
        shutil.copy2(audio_wav, vocals)
        info = sf.info(str(audio_wav))
        silence = np.zeros((info.frames, info.channels), dtype=np.float32)
        sf.write(str(accompaniment), silence, info.samplerate, subtype="PCM_16")
        return vocals, accompaniment

    sep = get_separator(model_filename=model_filename)
    with _separator_lock:
        sep.output_dir = str(sep_out)
        if getattr(sep, "model_instance", None) is not None:
            sep.model_instance.output_dir = str(sep_out)
        output_files = sep.separate(str(audio_wav))

    vocals_src: Optional[Path] = None
    inst_src: Optional[Path] = None
    for rel_or_abs in output_files:
        p = Path(rel_or_abs)
        if not p.is_absolute():
            candidate = sep_out / p
            p = candidate if candidate.exists() else (Path.cwd() / p)
        lower = p.name.lower()
        if "(vocals)" in lower or ("vocal" in lower and "instrumental" not in lower):
            vocals_src = p
        elif "(instrumental)" in lower or "no_vocals" in lower or "inst" in lower:
            inst_src = p

    if vocals_src is None or inst_src is None:
        raise FileNotFoundError(
            f"Expected vocal and instrumental outputs from audio-separator, got: {output_files}"
        )

    if vocals.exists():
        vocals.unlink()
    if accompaniment.exists():
        accompaniment.unlink()
    shutil.move(str(vocals_src), str(vocals))
    shutil.move(str(inst_src), str(accompaniment))

    return vocals, accompaniment
