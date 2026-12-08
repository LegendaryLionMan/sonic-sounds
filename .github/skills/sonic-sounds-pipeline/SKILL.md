---
name: sonic-sounds-pipeline
description: Work safely on the Sonic Sounds 12-layer SQLite album pipeline, Quart daemon blueprints, and zero-build frontend.
---

# Sonic Sounds Pipeline Workflow

1. **Architecture**:
   - `src/build/serve.py` creates the Quart ASGI app and registers 6 blueprints (`albums`, `sessions`, `events`, `decisions`, `build`, `intake`).
   - `src/db/connection.py` manages per-thread SQLite WAL connections; always pair `open_db()` with `close_db()` inside `_run()` thread wrappers.
   - `src/db/pipeline.py` enforces the 12-layer DAG declared in `pipeline-deps.json` and tracked migrations in `src/db/migrations/`.
2. **After DB or Handler Edits**:
   - Run `python -m pytest tests/ -q`.
   - Never break per-test `SONIC_SOUNDS_DB_PATH` isolation (avoid binding `db.*` functions at module top level inside `src/build/serve.py` routes).
3. **After UI Edits (`site/`)**:
   - Preserve the 6 themes in `site/themes.css`, the `78×46` clean cassette visual, and transport order `⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`.
   - Run `python scripts/css_audit.py` and `python e2e/run_all.py`.
