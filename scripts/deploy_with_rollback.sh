#!/usr/bin/env bash
set -euo pipefail

COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.dokploy.yml}"
SERVICES=("worker" "api" "frontend")

echo "==> Snapshotting current running images for rollback (${COMPOSE_FILE})..."
SNAPSHOT_EXISTS=false
for svc in "${SERVICES[@]}"; do
  CID="$(docker compose -f "${COMPOSE_FILE}" ps -q "${svc}" || true)"
  if [[ -n "${CID}" ]]; then
    IMG_ID="$(docker inspect --format='{{.Image}}' "${CID}" 2>/dev/null || true)"
    REPO_TAG="$(docker compose -f "${COMPOSE_FILE}" images -q "${svc}" 2>/dev/null || true)"
    if [[ -n "${IMG_ID}" ]]; then
      docker tag "${IMG_ID}" "ngom-${svc}:rollback"
      SNAPSHOT_EXISTS=true
      echo "    Saved ${svc} -> ngom-${svc}:rollback"
    fi
  fi
done

echo "==> Building & deploying new containers with healthcheck verification..."
if docker compose -f "${COMPOSE_FILE}" up -d --build --wait --wait-timeout 180; then
  echo "==> Deployment SUCCEEDED! All services are healthy."
  exit 0
fi

echo "==> Deployment FAILED! Initiating automatic rollback..."
if [[ "${SNAPSHOT_EXISTS}" == "false" ]]; then
  echo "    No previous healthy image snapshot found to roll back to."
  exit 1
fi

for svc in "${SERVICES[@]}"; do
  if docker image inspect "ngom-${svc}:rollback" >/dev/null 2>&1; then
    CURRENT_IMG="$(docker compose -f "${COMPOSE_FILE}" config --format json | jq -r ".services.${svc}.image // empty")"
    if [[ -n "${CURRENT_IMG}" ]]; then
      docker tag "ngom-${svc}:rollback" "${CURRENT_IMG}"
    else
      PROJECT_NAME="$(basename "$(pwd)" | tr '[:upper:]' '[:lower:]')"
      docker tag "ngom-${svc}:rollback" "${PROJECT_NAME}-${svc}:latest" || true
    fi
  fi
done

docker compose -f "${COMPOSE_FILE}" up -d --no-build --wait --wait-timeout 120
echo "==> Rollback COMPLETED. Previous version restored."
exit 1
