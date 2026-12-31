"""Preload AI models into /root/.cache for the full worker Docker image."""

import logging
import os
from pathlib import Path

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
logger = logging.getLogger("preload_models")


def main() -> None:
    logger.info("1/4 Preloading faster-whisper model...")
    from app.pipeline.transcribe import get_whisper

    get_whisper()

    logger.info("2/4 Preloading Kokoro ONNX model & voices...")
    from app.pipeline.tts_kokoro import get_kokoro_engine

    get_kokoro_engine()

    logger.info("3/4 Preloading NeuTTSMini model...")
    from app.pipeline.tts_neutts import get_neutts_engine

    get_neutts_engine()

    logger.info("4/4 Preloading Demucs htdemucs model...")
    from demucs.pretrained import get_model

    get_model("htdemucs")

    hf_token = os.getenv("HF_TOKEN", "").strip()
    secret_file = Path("/run/secrets/hf_token")
    if not hf_token and secret_file.exists():
        hf_token = secret_file.read_text(encoding="utf-8").strip()

    if hf_token:
        logger.info("Optional: Preloading pyannote/speaker-diarization-3.1 with HF_TOKEN...")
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
