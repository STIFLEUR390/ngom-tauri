# Architecture

## Services
- `frontend/` — Nuxt 4 + Nuxt UI 4; app code under `frontend/app/`.
- `api/` — Rust Axum orchestrator: jobs, SSE `/api/jobs/:id/events`, media serving, worker calls.
- `worker/` — Python FastAPI: ingest, Demucs separation, Whisper/pyannote transcription, translation, TTS, mixing.

## Data flow
1. API `create_job` creates job dir under `MEDIA_DIR/<job_id>`, spawns analyze pipeline.
2. Worker `/analyze`: ingest video/audio + optional subtitles, Demucs split, transcribe/diarize, translate unless `subtitles_already_translated`.
3. API stores job in memory + Redis if `REDIS_URL`, else disk `job.json`.
4. Frontend edits segments, calls `/api/jobs/:id/render`; API spawns synthesize pipeline.
5. Worker `/synthesize`: TTS per segment, time-stretch/mix, optional hardsubs, mux final video.

## Key modules
- `worker/app/pipeline/ingest.py` — yt-dlp/ffmpeg, SRT/VTT parsing.
- `transcribe.py` — faster-whisper + pyannote or acoustic fallback; extracts reference clips.
- `translate.py` — providers: local/openrouter/openai/gemini/deepl.
- `phonetics.py` — normalization, acronyms, num2words, inline `[[display|phonetic]]`, IPA.
- `tts_neutts.py` / `tts_kokoro.py` — voice cloning / fixed voice TTS.
- `mix.py` — pyrubberband + ffmpeg atempo fallback, streaming 30s-block mix, hardsubs.

## Quirks
- Redis optional; fallback disk persistence.
- Dynamic per-job settings are request-scoped and not persisted.
- Model cache at `/root/.cache` (Docker volume `model_cache`).