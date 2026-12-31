"""Preload AI models into /root/.cache or pack directory."""

import logging
import os
from pathlib import Path

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
logger = logging.getLogger("preload_models")


def main() -> None:
    logger.info("1/5 Preloading Supertonic 3 ONNX model (31 languages, 44.1kHz)...")
    from app.pipeline.tts_supertonic import get_supertonic_engine

    get_supertonic_engine()

    logger.info("2/5 Preloading Kokoro ONNX model & voices (zh fallback)...")
    from app.pipeline.tts_kokoro import get_kokoro_engine

    get_kokoro_engine()

    logger.info("3/5 Preloading NeuTTSMini model...")
    from app.pipeline.tts_neutts import get_neutts_engine

    get_neutts_engine()

    logger.info("4/5 Preloading MDX-Net Kim_Vocal_2.onnx vocal separation model...")
    from app.pipeline.separate import get_separator

    get_separator()

    hf_token = os.getenv("HF_TOKEN", "").strip()
    secret_file = Path("/run/secrets/hf_token")
    if not hf_token and secret_file.exists():
        hf_token = secret_file.read_text(encoding="utf-8").strip()

    if hf_token:
        logger.info("5/5 Optional: Preloading pyannote/speaker-diarization-3.1 with HF_TOKEN...")
        try:
            from pyannote.audio import Pipeline

            Pipeline.from_pretrained("pyannote/speaker-diarization-3.1", token=hf_token)
        except Exception as exc:
            logger.warning(
                "Skipping optional pyannote preload (%s). Acoustic fallback remains available.",
                exc,
            )

    logger.info("All models preloaded successfully.")


if __name__ == "__main__":
    main()
