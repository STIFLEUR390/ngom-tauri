# Gotchas

- `MEDIA_DIR` must match between API and worker.
- Redis is optional; API falls back to disk `job.json`.
- Per-job secrets are request-scoped and never persisted.
- Frontend is Nuxt 4: source under `frontend/app/`, not root `pages/`.
- No frontend lint/typecheck/test scripts.
- Worker handlers are sync (`def`) for CPU-heavy work; FastAPI runs them in threadpool.
- TTS engines: `neutts` (default, cloning) or `kokoro` (fast fixed voice).
- Speedup ratio clamped to 1.0-2.0; ducking clamped -24..0.
- `serve_media` blocks `..` in paths.
- Smoke test requires `jq` and `ffmpeg`.