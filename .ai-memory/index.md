# Ngom — AI Memory Index

Project: AI video translation/dubbing (CPU + Docker + Tauri 2 Desktop). Nuxt 4 frontend, Rust Axum API (`ngom-api`), Python FastAPI worker, Tauri 2 wrapper (`src-tauri/`), and MV3 YouTube cookies extension (`extension/`).

## Files
- [architecture.md](architecture.md) — services, data flow, pipeline
- [commands.md](commands.md) — build/test/run/deploy commands
- [errors.md](errors.md) — known failures and fixes
- [gotchas.md](gotchas.md) — operational quirks
- [tests.md](tests.md) — test commands and coverage
- [workflows.md](workflows.md) — local/Docker/deploy workflows

## Rules not to break
- `MEDIA_DIR` must be identical for API and worker.
- Do not persist per-job secrets (LLM keys, HF_TOKEN) to disk; they are request-scoped.
- Frontend source lives under `frontend/app/` (Nuxt 4).
- Worker FastAPI handlers are synchronous (`def`) for CPU-bound work; keep them sync or use threadpool.
- `.env` is gitignored; `.env.example` is committed and used by CI compose validation.