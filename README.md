<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Ngom Studio" width="96" />
</p>

# Ngom Studio (Tauri 2)

Application desktop **local-first** unifiant deux studios de création vidéo par IA dans un environnement natif unique :

1. **Doublage vidéo IA (`/` et `/jobs/:id`)** : traduction et doublage multi-locuteurs avec clonage vocal, séparation voix/musique, diarisation, édition phonétique par segment et mixage audio.
2. **Création d’histoires 9:16 (`/stories`, `/stories/wizard`, `/stories/studio`)** : transformation de contes ou récits en épisodes vidéo verticaux (TikTok, YouTube Shorts, Reels) avec bible narrative, découpage LLM, storyboard, voix off locale (Kokoro ONNX / NeuTTS) ou cloud, lexique de prononciation, sous-titres ASS, bande son, rendu FFmpeg et audit QA.

> **Documentation complète, captures d'écran et vidéos de démonstration** : [https://ngom-docs.vercel.app](https://ngom-docs.vercel.app) ([STIFLEUR390/ngom-docs](https://github.com/STIFLEUR390/ngom-docs))

---

## Architecture unifiée

- **Interface (`frontend/`)** : **Nuxt 4 + Nuxt UI 4** compilé en SPA statique (`ssr: false`, `npm --prefix frontend run generate`), communiquant avec :
  - l’API HTTP/SSE locale `ngom-api` (`http://127.0.0.1:8080`) pour le doublage vidéo ;
  - les commandes **Tauri IPC** (`@tauri-apps/api`) de `story-core` pour la création d’histoires 9:16 et les réglages système.
- **Backend Desktop (`src-tauri/` + `api/` + `story-core/`)** :
  - `ngom-api` ([api/](api/Cargo.toml)) : orchestrateur Rust Axum embarqué (jobs, SSE, SQLite WAL, Redis optionnel, endpoint ASR natif `/internal/asr` propulsé par **TinyASR** + **TinyLID** pour `fr`, `en`, `es`, `de`, `ja`, `zh`, `hi`).
  - `story-core` ([story-core/](story-core/Cargo.toml)) : moteur Rust complet de Story Creator (SQLite versionné, trousseau OS `keyring`, TTS local **Supertonic 3** / **Kokoro ONNX** / **NeuTTS**, générateur ASS, packs textes réseaux sociaux & export ZIP toutes parties, moteur FFmpeg/ffprobe et QA).
  - **Ressources partagées & nettoyage** : les deux modules partagent le même dossier `app_data_dir` et les mêmes binaires `ffmpeg` / `ffprobe` (`src-tauri/resources/bin` ou sidecars) ; la suppression d’un projet ou d’un job nettoie automatiquement les fichiers média et tâches résiduelles.
- **Worker IA (`worker/`)** : FastAPI Python CPU-first (séparation **MDX-Net ONNX** `Kim_Vocal_2.onnx` + mode rapide, pyannote / clustering acoustique, traduction Ollama / OpenAI / OpenRouter / Gemini / DeepL, **Supertonic 3** / **NeuTTS** / **Kokoro ONNX** ; la transcription audio passe par `ngom-api` + **TinyASR**). Au démarrage, Tauri lance automatiquement le worker local sur `http://127.0.0.1:8000` (ou se connecte à un worker distant via `NGOM_WORKER_URL`).
- **Extension navigateur cross-browser ([STIFLEUR390/ngom-extension](https://github.com/STIFLEUR390/ngom-extension))** : dépôt autonome propulsé par **WXT** (Chrome, Edge, Firefox, Safari, Brave, Opera) préconfiguré pour **Ngom Desktop** (`http://127.0.0.1:8080`) avec détection d’état `/health` et synchronisation des cookies YouTube en 1 clic.
- **Desktop Tauri 2 (Linux, Windows, macOS)** : instance unique (`single-instance`), notifications natives, panneau **Santé des Services & Remédiation guidée** (`tauri-plugin-shell` avec confirmation utilisateur) et mises à jour signées (`latest.json` + `.sig`) depuis **Réglages** (`/stories/settings`).

---

## Prérequis

- **Rust** (`rustup`, édition 2024)
- **Node.js 22+**
- **Python 3.12** + `ffmpeg`, `espeak-ng`, `rubberband-cli`, `deno` (pour le worker IA local)
- **Linux uniquement** :
  ```bash
  sudo apt-get update && sudo apt-get install -y \
    libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf pkg-config libssl-dev
  ```

---

## Développement local

1. **Installer le worker Python** :
   ```bash
   cd worker
   python3 -m venv .venv && source .venv/bin/activate
   pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu
   pip install -r requirements.txt
   pip install neutts
   cd ..
   ```
2. **Installer les dépendances Node + Tauri** :
   ```bash
   npm install
   npm --prefix frontend install
   ```
3. **(Optionnel) Télécharger les sidecars `ffmpeg`/`ffprobe`** :
   ```bash
   node scripts/fetch-ffmpeg.mjs
   ```
4. **Lancer l'application desktop** :
   ```bash
   npm run tauri:dev
   ```

### Mode Worker distant (optionnel)

Pour exécuter le worker IA sur un serveur Docker séparé :
```bash
NGOM_AUTO_START_WORKER=0 NGOM_WORKER_URL=https://worker.mon-serveur.fr npm run tauri:dev
```

---

## Build & Vérifications

```bash
# Frontend Nuxt 4
npm --prefix frontend run generate

# Backend Rust (API + Desktop + Story Core)
cargo check --manifest-path api/Cargo.toml
cargo test --manifest-path api/Cargo.toml
cargo check --manifest-path src-tauri/Cargo.toml

# Installateur desktop complet (.deb, .AppImage, .exe NSIS, .dmg)
npm run tauri:build
```

Les installateurs générés se trouvent dans `src-tauri/target/release/bundle/`.
Les releases officielles signées sont publiées automatiquement sur [GitHub Releases](https://github.com/STIFLEUR390/ngom-tauri/releases) via `.github/workflows/tauri-release.yml`.
