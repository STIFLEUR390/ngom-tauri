# Tests

- CI (`ci.yml`):
  - Rust: `cargo check` in `api/`
  - Python: `py_compile` for `app/main.py`, `app/config.py`, `app/pipeline/*.py`, `tests/test_pipeline.py`
  - Compose: `docker compose --env-file .env.example config --quiet`
- Local unit tests:
  - `worker/tests/test_phonetics.py` (8 tests, lightweight)
  - `worker/tests/test_pipeline.py` (helper tests, needs numpy/soundfile/torch)
- Integration: `scripts/smoke_test.sh` against running services.