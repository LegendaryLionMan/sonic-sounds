---
name: sonic-sounds-pipeline
description: Work safely on the Sonic Sounds 12-layer SQLite album pipeline, daemon routes, and WebAssembly interface.
---

# Sonic Sounds Pipeline Workflow

1. **Where things are**:
   - `crates/studio/src/api/` has one module per group of routes. Each handler opens its own database connection on a worker thread. `/` opens the workspace.
   - `crates/core/src/storage.rs` manages the 12-folder album, its files and the lyrics.
   - `crates/core/src/db/` has the tables, the numbered migrations and the 12 layers of `pipeline-deps.json`.
   - `crates/core/src/runner.rs` runs one job, from claim to final state.
2. **After you change the database or a route**:
   - Run `cargo test --locked --workspace`.
   - `crates/studio/tests/parity.rs` compares the answers with version 0.5.4. If you change an answer on purpose, add it to `DEVIATIONS` with the reason.
   - Tests use a temporary database and temporary albums. Keep it so.
3. **After you change the interface**:
   - The logic is in `crates/web`, the pages and styles in `site/`. Build with `cargo run -p sonic-tools -- web`.
   - Keep the six themes, the clean `78×46` cassette and the order `⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`.
   - Run `cargo run -p sonic-tools -- css` and `cargo run -p sonic-tools -- e2e`.
