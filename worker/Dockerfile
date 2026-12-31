FROM python:3.12-slim AS builder

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    librubberband-dev \
    libsndfile1 \
    git \
    build-essential \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Install CPU-only PyTorch first to keep image lean on CPU environments
RUN pip install --upgrade pip && \
    pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu

COPY requirements.txt ./
RUN CMAKE_BUILD_PARALLEL_LEVEL=4 pip install --extra-index-url https://abetlen.github.io/llama-cpp-python/whl/cpu -r requirements.txt

# Install NeuTTS (Neuphonic) for CPU voice cloning
RUN pip install neutts


FROM python:3.12-slim AS runtime

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1

# Runtime-only system dependencies (no build-essential, git, or -dev headers)
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    ffmpeg \
    espeak-ng \
    libespeak-ng1 \
    rubberband-cli \
    libsndfile1 \
    libgomp1 \
    curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=denoland/deno:bin /deno /usr/local/bin/deno

WORKDIR /app

COPY --from=builder /usr/local/lib/python3.12/site-packages /usr/local/lib/python3.12/site-packages
COPY --from=builder /usr/local/bin /usr/local/bin

COPY app ./app
COPY scripts/preload_models.py ./scripts/preload_models.py

ARG PRELOAD_MODELS=false
ARG PRELOAD_CACHE_BUST=1
RUN --mount=type=secret,id=ca_bundle \
    --mount=type=secret,id=hf_token \
    if [ "$PRELOAD_MODELS" = "true" ]; then \
      if [ -f /run/secrets/ca_bundle ]; then export SSL_CERT_FILE=/run/secrets/ca_bundle; fi; \
      if [ -s /run/secrets/hf_token ]; then \
        export HF_TOKEN="$(cat /run/secrets/hf_token)"; \
        export HUGGING_FACE_HUB_TOKEN="$HF_TOKEN"; \
        mkdir -p /root/.cache/huggingface && printf '%s' "$HF_TOKEN" > /root/.cache/huggingface/token; \
      else \
        echo "WARN: /run/secrets/hf_token missing or empty"; \
      fi; \
      PYTHONPATH=/app python3 /app/scripts/preload_models.py; \
      rm -f /root/.cache/huggingface/token /root/.cache/huggingface/stored_tokens; \
    fi

EXPOSE 8000
CMD ["sh", "-c", "uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers ${WORKER_CONCURRENCY:-1}"]
