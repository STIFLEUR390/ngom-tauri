# Ngom

AI video translation/dubbing app: Nuxt 4 frontend, Rust (Axum) API orchestrator, Python (FastAPI) CPU worker, Tauri 2 desktop app, and MV3 browser extension. Three services share one media directory.

## Service boundaries

- `frontend/` — Nuxt 4 + Nuxt UI 4 (`ssr: false` SPA); source lives under `frontend/app/` (pages, components, types).
- `api/` — Rust Axum (`ngom-api` crate): jobs, SSE events, media serving, SQLite + Redis persistence, worker orchestration.
- `src-tauri/` — Tauri 2 desktop wrapper: embeds `ngom-api`, spawns bundled/local Python worker, and extracts offline AI models asynchronously.
- `worker/` — Python FastAPI: ingest, Demucs separation, Whisper/pyannote transcription, translation, TTS, mixing, plus PyInstaller bundler (`build_bundle.py`).
- `extension/` — Chrome/Edge MV3 extension for syncing Netscape YouTube cookies to Ngom.
- `scripts/` — `smoke_test.sh`, `deploy_with_rollback.sh`, `run_local.sh`.

## Verify

- Rust build prerequisite: Debian/Ubuntu `sudo apt-get install -y pkg-config libssl-dev` (plus `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf` for `src-tauri`); Fedora/Bluefin use `OPENSSL_DIR=$(brew --prefix openssl)` (Homebrew) or install `openssl-devel`.
- Rust API: `cargo check --manifest-path api/Cargo.toml && cargo test --manifest-path api/Cargo.toml`
- Rust Tauri: `cargo check --manifest-path src-tauri/Cargo.toml`
- Python compile (CI form): `cd worker && python3.12 -m py_compile app/main.py app/config.py app/pipeline/*.py tests/test_pipeline.py`
- Python compile (README form): `python3 -m compileall -q worker/app`
- Unit tests (lightweight, needs `num2words`): `cd worker && python3.12 -m unittest tests/test_phonetics.py`
- Unit tests (needs worker deps: numpy, soundfile, torch, etc.): `cd worker && python3.12 -m unittest tests.test_pipeline`
- Compose config: `docker compose --env-file .env.example config --quiet`

## Run locally

- Worker: `cd worker && python3 -m venv .venv && source .venv/bin/activate && pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu && pip install -r requirements.txt && pip install git+https://github.com/neuphonic/neutts.git || true && mkdir -p /tmp/ngom_media && MEDIA_DIR=/tmp/ngom_media uvicorn app.main:app --host 0.0.0.0 --port 8000 --reload`
- API: `cd api && MEDIA_DIR=/tmp/ngom_media WORKER_URL=http://localhost:8000 cargo run` (`REDIS_URL=redis://127.0.0.1:6379` optional)
- Frontend: `cd frontend && npm install && NUXT_PUBLIC_API_BASE=http://localhost:8080 npm run dev`

`MEDIA_DIR` must be identical for API and worker. Redis is optional; API falls back to disk `job.json`.

## Docker

- `cp .env.example .env`, configure provider, then `docker compose up --build -d`; UI on `:3000`.
- Local Ollama: uncomment the `ollama` service and `ollama_data` volume in `docker-compose.yml`, then `docker compose exec ollama ollama pull llama3.2:3b`.
- Dokploy: use `docker-compose.dokploy.yml` with `FRONTEND_DOMAIN`/`API_DOMAIN`/`NUXT_PUBLIC_API_BASE`.
- Rollback: `./scripts/deploy_with_rollback.sh` (standard compose, snapshots images and restores on healthcheck failure).
- Smoke test (services running, needs `jq` + `ffmpeg`): `./scripts/smoke_test.sh` (env: `API_URL`, `WORKER_URL`, `TTS_ENGINE`).

## Quirks

- Frontend is Nuxt 4: app code is under `frontend/app/`, not root `pages/`.
- No frontend lint/typecheck/test scripts; only `build`/`dev`/`generate`/`preview`.
- Dynamic per-job settings (LLM URL/model/key, HF_TOKEN, pronunciation lexicon, audio params) are passed per request and not persisted to disk.
- Translation providers: `local`, `openrouter`, `openai`, `gemini`, `deepl`.
- TTS engines: `neutts` (default) or `kokoro`; Kokoro needs `KOKORO_MODEL_PATH`/`KOKORO_VOICES_PATH` files.
- Worker endpoints: `/health`, `/analyze`, `/synthesize`, `/regenerate_segment`.
- API endpoints: `/health`, `/api/jobs`, `/api/jobs/:id`, `/api/jobs/:id/events` (SSE), `/api/jobs/:id/segments`, `/api/jobs/:id/segments/:seg_id/regenerate`, `/api/jobs/:id/render`, `/api/jobs/:id/media/*path`.
- Model cache persists in Docker volume `model_cache` mounted at `/root/.cache`.
- `.env` is gitignored; `.env.example` is committed and used by CI compose validation.
- Worker FastAPI handlers are synchronous (`def`) for CPU-heavy work (run in threadpool).
- Detailed project memory lives in `.ai-memory/` (start with `index.md`).