# TODO — Prochaines étapes pour Ngom

Ce document suit l'avancement des tâches pour finaliser et industrialiser le projet **Ngom**.

## 1. Tests d'intégration & Docker
- [ ] Construire et lancer la stack complète avec `docker compose up --build` sur un environnement Docker hôte.
- [ ] Tester le téléchargement d'une vidéo YouTube (`yt-dlp`), l'upload local `.mp4` et l'import de sous-titres `.srt` / `.vtt`.
- [ ] Vérifier le téléchargement et le cache persistant des modèles (`Demucs`, `faster-whisper`, `NeuTTS Mini 1`, `Kokoro ONNX`) dans le volume `model_cache`.
- [ ] Valider le mode LLM local en décommentant `ollama` (`alpine/ollama:latest` + `llama3.2:3b`) dans `docker-compose.yml`.

## 2. Pipeline IA & Audio (`worker/`)
- [x] Ajouter un fallback de diarisation acoustique sans token HuggingFace (clustering spectral `numpy` sur `vocals.wav`) lorsque `HF_TOKEN` n'est pas configuré.
- [x] Permettre la sélection dynamique du variant NeuTTS (`neutts-mini-1`, `neutts-nano`, `neutts-air`) depuis l'interface ou la config.
- [x] Migrer vers `NeuTTSMini` avec enregistrement des voix (`add_voice`) et fréquence d'échantillonnage dynamique (`engine.sample_rate`), et utiliser des chemins de cache Kokoro relatifs à `$HOME` (`~/.cache/kokoro`).
- [x] Ajouter la régénération d'un seul segment TTS (`POST /regenerate_segment`) sans relancer tout le doublage.
- [x] Supporter le lissage des transitions audio (fade-in / fade-out de 20 ms) et le mixage streaming basse RAM.
- [x] Ajouter la normalisation phonétique TTS (`num2words`, `phonemizer`, lexique des anglicismes/sigles, balises `[[mot|phonétique]]` et `ipa:...`) pour **NeuTTS** et **Kokoro**.
- [x] Fiabiliser `yt-dlp` et `demucs` (fallback `python -m`, support `--cookies` / `--user-agent` / `--js-runtimes node`, suppression auto des cookies après téléchargement), ajouter le shim PyAV (`metadata_errors`) pour `faster-whisper`, les verrous thread-safe sur les modèles, et l'endpoint `POST /warmup` adaptatif.

## 3. API & Orchestration (`api/`)
- [x] Connecter `redis` dans l'API Rust (`MultiplexedConnection` + `HSET`/`HGETALL`/`HDEL`) avec fallback disque `job.json`.
- [x] Remplacer le polling côté frontend par des événements temps réel (**SSE** `/api/jobs/:id/events`) pour suivre la progression en direct.
- [x] Ajouter la configuration dynamique des clés API / URL Ollama par requête sans redémarrer les conteneurs ni persister les secrets sur disque.
- [x] Relayer `phonetic_text` par segment et `pronunciation_lexicon` global entre l'UI, l'API Rust et le worker.
- [x] Relayer les cookies YouTube (`.txt` Netscape) et le `user_agent` sur `POST /api/jobs` et exposer `POST /api/setup/warmup`.
- [x] Ajouter la persistance **SQLite** (`<MEDIA_DIR>/ngom.db`, mode WAL, migration automatique depuis `job.json`) pour les tâches et les préférences UI (`GET/PUT /api/settings`).
- [x] Supporter les transcriptions en parallèle via `MAX_CONCURRENT_JOBS` (file d'attente `Semaphore`), `WORKER_CONCURRENCY` (`uvicorn --workers`) et `WORKER_URLS` (round-robin multi-workers).

## 4. Frontend Nuxt 4 + Nuxt UI 4 (`frontend/`)
- [x] Ajouter une fenêtre de **Paramètres** (`UModal`) pour configurer les options audio (`max_speedup_ratio`, `ducking_db`), les surcharges API/Ollama et le lexique phonétique TTS.
- [x] Synchroniser les préférences UI non-secrètes avec **SQLite** (`/api/settings`), avec option opt-in `localStorage` pour les clés API, bouton **Réinitialiser** et **Télécharger les modèles** (`/api/setup/warmup`).
- [x] Améliorer le Studio avec synchronisation au clic entre le lecteur vidéo et les timecodes de la timeline, et édition phonétique par segment.
- [x] Ajouter le téléchargement de la piste audio seule (`.wav`).
- [x] Ajouter l'option de sous-titres incrustés (*hardsubs* via `ffmpeg`).

## 5. CI/CD & Qualité
- [x] Ajouter un workflow GitHub Actions (`.github/workflows/ci.yml`) pour exécuter `cargo check`, `py_compile` et la validation Docker Compose.
