#!/usr/bin/env bash
set -euo pipefail

API_URL="${API_URL:-http://localhost:8080}"
WORKER_URL="${WORKER_URL:-http://localhost:8000}"
TTS_ENGINE="${TTS_ENGINE:-kokoro}"

echo "==> Checking service health..."
curl -fsS "${WORKER_URL}/health" | jq .
curl -fsS "${API_URL}/health" | jq .

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

echo "==> Generating 3s synthetic test video and SRT..."
ffmpeg -y -f lavfi -i color=c=blue:s=320x240:d=3 \
  -f lavfi -i sine=frequency=440:duration=3 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest \
  "${TMP_DIR}/sample.mp4" >/dev/null 2>&1

cat > "${TMP_DIR}/sample.srt" <<'EOF'
1
00:00:00,200 --> 00:00:02,500
Bonjour, ceci est un test de doublage automatique.
EOF

echo "==> Submitting dubbing job (tts_engine=${TTS_ENGINE})..."
JOB_JSON=$(curl -fsS -X POST "${API_URL}/api/jobs" \
  -F "video=@${TMP_DIR}/sample.mp4" \
  -F "subtitle=@${TMP_DIR}/sample.srt" \
  -F "source_lang=fr" \
  -F "target_lang=fr" \
  -F "subtitles_already_translated=true" \
  -F "tts_engine=${TTS_ENGINE}" \
  -F "auto_render=true")

JOB_ID=$(echo "${JOB_JSON}" | jq -r '.id')
echo "==> Created job: ${JOB_ID}"

while true; do
  STATUS_JSON=$(curl -fsS "${API_URL}/api/jobs/${JOB_ID}")
  STATUS=$(echo "${STATUS_JSON}" | jq -r '.status')
  PROGRESS=$(echo "${STATUS_JSON}" | jq -r '.progress')
  STEP=$(echo "${STATUS_JSON}" | jq -r '.current_step')
  echo "    [${PROGRESS}%] ${STATUS} — ${STEP}"

  if [[ "${STATUS}" == "completed" ]]; then
    DUBBED_URL=$(echo "${STATUS_JSON}" | jq -r '.dubbed_video_url')
    WAV_URL=$(echo "${STATUS_JSON}" | jq -r '.audio_wav_url')
    SRT_URL=$(echo "${STATUS_JSON}" | jq -r '.subtitle_srt_url')
    curl -fsSI "${API_URL}${DUBBED_URL}" >/dev/null
    curl -fsSI "${API_URL}${WAV_URL}" >/dev/null
    curl -fsSI "${API_URL}${SRT_URL}" >/dev/null
    echo "==> Smoke test PASSED! Outputs verified."
    break
  elif [[ "${STATUS}" == "failed" ]]; then
    echo "==> Smoke test FAILED:"
    echo "${STATUS_JSON}" | jq .
    exit 1
  fi
  sleep 3
done
