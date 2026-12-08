# Contributing to Sonic Sounds

Thank you for contributing to **Sonic Sounds**! Please follow these guidelines to keep the studio local-first, zero-build, and well-tested.

## Development Setup

```powershell
git clone https://github.com/LegendaryLionMan/sonic-sounds.git
cd sonic-sounds
python -m pip install -e ".[test]"
python -m playwright install chromium
python -m cli doctor
```

## Project Layout

- `src/sonic_sounds/` — package metadata, portable path helpers (`paths.py`), and MiniMax `mmx` 1.0.31+ multimodality (`mmx.py`)
- `src/build/` — Quart ASGI daemon, blueprints (`handlers_*.py`), build runner, lock, and Windows-safe singleton lock
- `src/db/` — SQLite WAL connection pool, `schema.sql`, tracked migrations (`migrations/`), and seed
- `src/sweepers/` — 5 background health threads (`idle_pause`, `wal_checkpoint`, `quota`, `mirror`, `log_rotate`)
- `src/cli.py` — CLI verb surface (`serve`, `status`, `list`, `chat`, `invoke`, `finalize`, `doctor`)
- `site/` — zero-build HTML, CSS custom properties (`themes.css`), and plain JS (`header-player.js`, etc.)
- `tests/` & `e2e/` — unit, HTTP integration, Playwright E2E, and 10-suite advanced verification

## Non-Negotiable Rules

1. **Zero-Build Frontend (`site/`)**: Plain HTML/CSS/JS only. Keep the 6 themes in `site/themes.css` and preserve the `78×46` clean cassette visual and transport order (`⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`) in `site/header-player.js`.
2. **Local-First & Safe**: Daemon binds to `127.0.0.1` only. Never commit secrets, `.env*`, `*.key`, `*.pem`, or `.meta/*.db*`.
3. **Portable Paths & Windows Safety**: Resolve project paths through `src/sonic_sounds/paths.py`. Never use `os.kill(pid, 0)` on Windows or hardcode user home directories.
4. **MiniMax `mmx` Integration**: Route all multimodal calls through `src/sonic_sounds/mmx.py` (never combine `--quiet --output json` on `mmx text chat`; never allow `music-2.6` or older).

## Verification Before Opening a PR

Run all checks locally:

```powershell
python -m pytest tests/ -q
python e2e/run_all.py
python tools/security_audit.py
python scripts/css_audit.py
```
