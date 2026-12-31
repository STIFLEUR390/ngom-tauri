# Commands

## Verify
- Rust prereq (Debian/Ubuntu): `sudo apt-get install -y pkg-config libssl-dev`
- Rust: `cargo check --manifest-path api/Cargo.toml`
- Python compile (CI): `cd worker && python3.12 -m py_compile app/main.py app/config.py app/pipeline/*.py tests/test_pipeline.py`
- Python compile: `python3.12 -m compileall -q worker/app`
- Unit tests light: `python3.12 -m unittest worker/tests/test_phonetics.py`
- Unit tests heavy: `cd worker && python3.12 -m unittest tests.test_pipeline`
- Compose config: `docker compose --env-file .env.example config --quiet`

## Run locally
- Worker: `cd worker && python3.12 -m venv .venv && source .venv/bin/activate && pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu && pip install -r requirements.txt && pip install git+https://github.com/neuphonic/neutts.git || true && mkdir -p /tmp/ngom_media && MEDIA_DIR=/tmp/ngom_media uvicorn app.main:app --host 0.0.0.0 --port 8000 --reload`
- API: `cd api && MEDIA_DIR=/tmp/ngom_media WORKER_URL=http://localhost:8000 cargo run`
- Frontend: `cd frontend && npm install && NUXT_PUBLIC_API_BASE=http://localhost:8080 npm run dev`

## Docker
- `cp .env.example .env && docker compose up --build -d`
- Smoke: `./scripts/smoke_test.sh` (needs `jq`, `ffmpeg`, running services; env `API_URL`, `WORKER_URL`, `TTS_ENGINE`)