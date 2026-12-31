# Errors

- `cargo check` fails with `openssl-sys` not finding OpenSSL: Debian/Ubuntu install `pkg-config libssl-dev`; on Bluefin/Fedora with Homebrew use `OPENSSL_DIR=$(brew --prefix openssl)`.
- `tests/test_pipeline.py` fails to import `numpy`/`soundfile`: install worker requirements or run only `test_phonetics.py`.
- `test_phonetics.py` must be run from repo root as `python3 -m unittest worker/tests/test_phonetics.py`; it inserts worker path itself.
- Docker compose validation in CI uses `--env-file .env.example`; missing `.env` locally is okay for config check.
- Kokoro model/voices download at runtime if missing; ensure write access to `KOKORO_MODEL_PATH` parent.
- NeuTTS install is optional (`|| true`); worker still runs with Kokoro if NeuTTS unavailable.