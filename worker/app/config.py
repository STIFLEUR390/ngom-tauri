import os
from dataclasses import dataclass


@dataclass
class Settings:
    media_dir: str = os.getenv("MEDIA_DIR", "/data/media")

    # Translation settings
    translation_provider: str = os.getenv("TRANSLATION_PROVIDER", "local")
    local_llm_base_url: str = os.getenv("LOCAL_LLM_BASE_URL", "http://ollama:11434/v1")
    local_llm_model: str = os.getenv("LOCAL_LLM_MODEL", "qwen2.5:7b")
    local_llm_api_key: str = os.getenv("LOCAL_LLM_API_KEY", "")

    openrouter_api_key: str = os.getenv("OPENROUTER_API_KEY", "")
    openrouter_model: str = os.getenv("OPENROUTER_MODEL", "openrouter/auto")
    openrouter_site_url: str = os.getenv("OPENROUTER_SITE_URL", "https://github.com/RoyalDigital16/ngom")
    openrouter_app_title: str = os.getenv("OPENROUTER_APP_TITLE", "Ngom")

    openai_api_key: str = os.getenv("OPENAI_API_KEY", "")
    openai_model: str = os.getenv("OPENAI_MODEL", "gpt-4o-mini")

    gemini_api_key: str = os.getenv("GEMINI_API_KEY", "")
    gemini_model: str = os.getenv("GEMINI_MODEL", "gemini-2.5-flash")

    deepl_api_key: str = os.getenv("DEEPL_API_KEY", "")

    # CPU AI models
    whisper_model: str = os.getenv("WHISPER_MODEL", "small")
    whisper_compute_type: str = os.getenv("WHISPER_COMPUTE_TYPE", "int8")
    demucs_model: str = os.getenv("DEMUCS_MODEL", "htdemucs")
    separation_model: str = os.getenv("SEPARATION_MODEL", "Kim_Vocal_2.onnx")
    separation_models_dir: str = os.getenv("SEPARATION_MODELS_DIR", os.path.expanduser("~/.cache/audio-separator"))
    tts_engine: str = os.getenv("TTS_ENGINE", "supertonic")
    neutts_model: str = os.getenv("NEUTTS_MODEL", "neuphonic/neutts-mini-1")
    supertonic_cache_dir: str = os.getenv("SUPERTONIC_CACHE_DIR", os.path.expanduser("~/.cache/supertonic3"))
    supertonic_voice: str = os.getenv("SUPERTONIC_VOICE", "F1")
    kokoro_model_path: str = os.getenv("KOKORO_MODEL_PATH", os.path.expanduser("~/.cache/kokoro/kokoro-v1.0.onnx"))
    kokoro_voices_path: str = os.getenv("KOKORO_VOICES_PATH", os.path.expanduser("~/.cache/kokoro/voices-v1.0.bin"))
    kokoro_voice: str = os.getenv("KOKORO_VOICE", "ff_siwis")
    hf_token: str = os.getenv("HF_TOKEN", "")
    pronunciation_lexicon_path: str = os.getenv("PRONUNCIATION_LEXICON_PATH", "")

    # Audio mixing
    max_speedup_ratio: float = float(os.getenv("MAX_SPEEDUP_RATIO", "1.30"))
    ducking_db: float = float(os.getenv("DUCKING_DB", "-3.0"))

    # Observability (Sentry Issues & Logs)
    sentry_dsn: str = (
        os.getenv("SENTRY_DSN", "").strip()
        or "https://997458c072cf44dd812335e6545a4cca@rustrak-api.applix.fr/14"
    )
    sentry_environment: str = os.getenv("SENTRY_ENVIRONMENT", "production").strip() or "production"
    sentry_traces_sample_rate: float = float(os.getenv("SENTRY_TRACES_SAMPLE_RATE", "0.2"))


settings = Settings()
