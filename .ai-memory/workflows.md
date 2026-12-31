# Workflows

## Local dev
1. Start worker on `:8000` with shared `MEDIA_DIR`.
2. Start API on `:8080` with same `MEDIA_DIR` and `WORKER_URL`.
3. Start frontend on `:3000` with `NUXT_PUBLIC_API_BASE`.

## Docker
1. `cp .env.example .env`; set provider/keys.
2. `docker compose up --build -d`.
3. Optional local Ollama: uncomment service + volume, pull `llama3.2:3b`.

## Dokploy
- Use `docker-compose.dokploy.yml`.
- Set `FRONTEND_DOMAIN`, `API_DOMAIN`, `NUXT_PUBLIC_API_BASE` and translation vars.

## Rollback
- Standard compose: `./scripts/deploy_with_rollback.sh` snapshots images and restores on healthcheck failure.