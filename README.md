# Ngom Desktop (Tauri 2)

Version application de bureau (**Tauri 2**) du studio de doublage vidéo IA **Ngom** (basée sur [RoyalDigital16/ngom](https://github.com/RoyalDigital16/ngom)).

## Architecture Desktop

- **Interface (`frontend/`)** : Nuxt 4 + Nuxt UI 4 compilé en mode SPA statique (`ssr: false`, `npm run generate`).
- **Backend embarqué (`src-tauri/` + `api/`)** : l'API Rust Axum (`ngom-api`) est intégrée directement dans le binaire Tauri et démarre automatiquement sur `http://127.0.0.1:8080`, avec stockage local SQLite et médias dans le dossier `app_data_dir` du système.
- **Worker IA (`worker/`)** : FastAPI Python (Demucs, WhisperX, pyannote, traduction, NeuTTS / Kokoro, FFmpeg + Deno). Au démarrage, Tauri lance automatiquement le worker local sur `http://127.0.0.1:8000` si un environnement Python/`worker` est présent, ou se connecte à un worker distant via `NGOM_WORKER_URL`.

## Prérequis

- **Rust** (`rustup`)
- **Node.js 22+**
- **Python 3.12** + `ffmpeg`, `espeak-ng`, `rubberband-cli`, `deno` (pour le worker IA local)
- **Linux uniquement** :
  ```bash
  sudo apt-get update && sudo apt-get install -y \
    libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf pkg-config libssl-dev
  ```

## Développement local

1. Installer le worker Python :
   ```bash
   cd worker
   python3 -m venv .venv && source .venv/bin/activate
   pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu
   pip install -r requirements.txt
   pip install neutts
   cd ..
   ```
2. Installer les dépendances Node + Tauri :
   ```bash
   npm install
   npm --prefix frontend install
   ```
3. Lancer l'application desktop :
   ```bash
   npm run tauri:dev
   ```

## Build de l'installateur desktop

```bash
npm run tauri:build
```

Les installateurs générés se trouvent dans `src-tauri/target/release/bundle/` (`.deb`, `.AppImage`, `.msi`, `.dmg`).

### Mode Worker distant (optionnel)

Si tu exécutes le worker IA sur un serveur Docker séparé :
```bash
NGOM_AUTO_START_WORKER=0 NGOM_WORKER_URL=https://worker.mon-serveur.fr npm run tauri:dev
```
