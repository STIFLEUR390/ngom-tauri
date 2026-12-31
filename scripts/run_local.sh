#!/usr/bin/env bash
# Lance Ngom en local (worker + API + frontend) et arrête les instances précédentes.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDIA_DIR="${MEDIA_DIR:-/tmp/ngom_media}"
API_PORT="${API_PORT:-8080}"
WORKER_PORT="${WORKER_PORT:-8000}"
FRONTEND_PORT="${FRONTEND_PORT:-3000}"

mkdir -p "$MEDIA_DIR" /tmp/opencode

kill_port() {
    local port="$1"
    local pids
    pids=$(ss -ltnp "sport = :$port" 2>/dev/null | grep -oP 'pid=\K[0-9]+' | sort -u || true)
    for pid in $pids; do
        kill "$pid" 2>/dev/null || true
    done
    for _ in $(seq 1 10); do
        pids=$(ss -ltnp "sport = :$port" 2>/dev/null | grep -oP 'pid=\K[0-9]+' | sort -u || true)
        [ -z "$pids" ] && return 0
        sleep 0.5
    done
}

echo "==> Arrêt des instances précédentes..."
kill_port "$WORKER_PORT"
kill_port "$API_PORT"
kill_port "$FRONTEND_PORT"
pkill -f "uvicorn app.main:app" 2>/dev/null || true
pkill -f "target/debug/ngom-api" 2>/dev/null || true
pkill -f "nuxt dev" 2>/dev/null || true
sleep 1

OPENSSL_DIR="${OPENSSL_DIR:-$(brew --prefix openssl 2>/dev/null || true)}"
export OPENSSL_DIR

if [ ! -x "$ROOT_DIR/worker/.venv/bin/uvicorn" ]; then
    echo "ERREUR: worker/.venv introuvable. Lance d'abord :"
    echo "  cd worker && python3.12 -m venv .venv && source .venv/bin/activate && pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu && pip install -r requirements.txt"
    exit 1
fi
echo "==> Démarrage du worker (port $WORKER_PORT)..."
(
    cd "$ROOT_DIR/worker"
    source .venv/bin/activate
    env MEDIA_DIR="$MEDIA_DIR" \
        uvicorn app.main:app --host 0.0.0.0 --port "$WORKER_PORT" --reload
) > /tmp/opencode/ngom-worker.log 2>&1 &
WORKER_PID=$!

echo "==> Démarrage de l'API (port $API_PORT)..."
(
    cd "$ROOT_DIR/api"
    env MEDIA_DIR="$MEDIA_DIR" \
        WORKER_URL="http://localhost:$WORKER_PORT" \
        cargo run
) > /tmp/opencode/ngom-api.log 2>&1 &
API_PID=$!

echo "==> Démarrage du frontend (port $FRONTEND_PORT)..."
(
    cd "$ROOT_DIR/frontend"
    env NUXT_PUBLIC_API_BASE="http://localhost:$API_PORT" \
        npm run dev -- --port "$FRONTEND_PORT"
) > /tmp/opencode/ngom-frontend.log 2>&1 &
FRONTEND_PID=$!

cleanup() {
    echo
    echo "==> Arrêt des services..."
    kill "$FRONTEND_PID" "$API_PID" "$WORKER_PID" 2>/dev/null || true
    wait "$FRONTEND_PID" "$API_PID" "$WORKER_PID" 2>/dev/null || true
}
trap cleanup INT TERM EXIT

echo
echo "Services lancés :"
echo "  worker   -> http://localhost:$WORKER_PORT  (logs: /tmp/opencode/ngom-worker.log)"
echo "  api      -> http://localhost:$API_PORT     (logs: /tmp/opencode/ngom-api.log)"
echo "  frontend -> http://localhost:$FRONTEND_PORT (logs: /tmp/opencode/ngom-frontend.log)"
echo
echo "Ctrl+C pour tout arrêter."

wait
