---
name: sonic-sounds-qa
description: Run unit tests, browser tests, QA screenshot capture, CSS audits, and secret scans before releasing Sonic Sounds.
---

# Sonic Sounds QA & Release Checklist

1. **Code**: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace`.
2. **Browser**: `cargo run -p sonic-tools -- web`, then `cargo run -p sonic-tools -- e2e`. Use `--only NAME` for one suite, and `SONIC_SOUNDS_HEADED=1` to see the browser.
3. **Package**: `cargo run -p sonic-tools -- package`, then `cargo run -p sonic-tools -- e2e --package dist`. It tests the archive outside the repository.
4. **Pictures**: `cargo run -p sonic-tools -- screenshots` takes the pictures of `qa_screenshots/` and `docs/` again. Look at them before you commit.
5. **Documents and security**:
   - `cargo run -p sonic-tools -- docs`
   - `cargo run -p sonic-tools -- css`
   - `cargo run -p sonic-tools -- security --offline --fail-on high`
   - `git status` shows no database, log or album media.
