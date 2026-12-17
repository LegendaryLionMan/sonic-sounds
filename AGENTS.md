# AI Agent Quick-Start Guide — Sonic Sounds

Sonic Sounds is a **local-first music-album design + production studio** powered by a Quart ASGI daemon (`src/build/serve.py`), SQLite WAL state (`src/db/`), 5 background sweepers (`src/sweepers/`), a zero-build frontend (`site/`), and MiniMax `mmx` (`1.0.31+`) multimodality (`src/sonic_sounds/mmx.py`).

---

## 1. Non-Negotiable Invariants

1. **Local-First, Zero Cloud Dependency**:
   - SQLite database lives at `.meta/sonic-sounds.db` (override via `SONIC_SOUNDS_DB_PATH`).
   - Daemon binds strictly to `127.0.0.1:8765` (never `0.0.0.0`).
   - Zero telemetry, zero analytics, zero committed secrets (`.env*`, `*.key`, `*.pem` are gitignored).
2. **Zero-Build Frontend (`site/`)**:
   - Plain HTML, CSS custom properties (`site/themes.css`), and ES/IIFE JS (`site/*.js`). No Vite, Webpack, or transpile step.
   - All 6 themes (`mixtape85`, `tokyo-night`, `catppuccin-latte`, `gruvbox-dark`, `everforest`, `kanagawa`) live in `site/themes.css` under `:root[data-theme="..."]` blocks.
3. **Header Music Player Visual & UX Locks (`site/header-player.js`, `site/header-player.css`)**:
   - **Cassette geometry**: `78×46` rectangle (aspect `1.70`), neutral near-black background, clean artwork (never overlay extra pips/glows on top of the sticker).
   - **Transport order**: `⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀` — shuffle stays at position 7 (after repeat).
   - **±15s glyphs**: always `⟲` / `⟳` (never `'−15'`/`'+15'` text).
   - **Sleep icon**: stays `⏱` (state conveyed via `.is-active` class, never replaced by digits).
   - **Volume bar**: gradient fill driven by `--vol-pct` CSS custom property; clicking speaker toggles mute while preserving slider position.
4. **Windows Process & Path Safety**:
   - `src/build/singleton.py:is_pid_alive()` MUST use `ctypes.windll.kernel32.OpenProcess` on Windows — never `os.kill(pid, 0)`.
   - Never hardcode `C:\Users\<user>\...`; always resolve via `src/sonic_sounds/paths.py` (`PROJ_ROOT`, `Path.home()`, `tempfile.gettempdir()`).
   - Per-thread SQLite connections in `src/db/connection.py` must be closed via `close_db()` in handler `finally` blocks; tests isolating `SONIC_SOUNDS_DB_PATH` drop and reload `db.*` / `build.*` modules cleanly.

---

## 2. MiniMax `mmx` Multimodality (`1.0.31+`)

Use `src/sonic_sounds/mmx.py` (never invoke raw `mmx` ad-hoc with stale flags):

| Modality | Command / Mechanism | Latest Model | Notes |
|---|---|---|---|
| **Text / Lyrics** | `mmx text chat` | `MiniMax-M3.1-Flash` / `MiniMax-M4` | Never combine `--quiet --output json` on `text chat` |
| **Image / Cover** | `mmx image generate` | `MiniMax-H3-Image` (`image-01` fallback) | Supports `--aspect-ratio`, `--size`, `--area`, `--image` (1–16 refs), `--out-dir` / `--out` |
| **Video / Visualizer** | `mmx video generate` | `MiniMax-H3` (`Hailuo-2.3` legacy) | 4–15s, `--ratio`, `--image`, `--last-frame`, `--reference-image/video/audio` |
| **Speech (TTS)** | `mmx speech synthesize` | `speech-2.8-hd` (`speech-2.8-turbo`) | `--out`, `--voice`, `--emotion`, `--format` |
| **Transcription (ASR)** | `mmx speech transcribe` | `asr-1.0` | Generates `json` / `verbose_json` / `srt` / `vtt` lyrics timings |
| **Vision** | `mmx vision describe` | MiniMax VLM | Visual layout & cover-art QA |
| **Search** | `mmx search query` | MiniMax Web Search | Reference-artist research (`--q`) |
| **Music** | `MiniMax-Music3` (`music-3.0`) | `music-3.0` | `mmx music` was retired in upstream `mmx-cli`; `music-3.0` runs via `SONIC_SOUNDS_MUSIC_API_URL` or custom `SONIC_SOUNDS_MMX_CMD`. Never use `music-2.6` or older. |

---

## 3. Repository Layout

```text
sonic-sounds/
├── src/
│   ├── sonic_sounds/      # Package metadata, portable paths.py, storage.py (12-folder vault), mmx.py
│   ├── build/             # Quart ASGI daemon, blueprints, runner, lock, singleton
│   ├── db/                # SQLite WAL connection, schema.sql, tracked migrations/, seed
│   ├── sweepers/          # 5 background health threads (idle_pause, wal, quota, mirror, log)
│   └── cli.py             # CLI surface (serve, status, list, chat, invoke, finalize, doctor)
├── site/                  # Zero-build HTML/CSS/JS frontend (`workspace.html` 3-pane deck + classic views, 6 themes)
├── scripts/               # Audio mastering, ID3 tagging, drift guard, CSS/HTML audits
├── tests/                 # Full unittest/pytest suite
├── e2e/                   # 5-layer E2E orchestrator (API, surfaces, Playwright, lint, 10 advanced suites)
├── tools/                 # Branding renderer, QA screenshot capture, security audit, CDP browser helper
├── docs/                  # USER_MANUAL.md, TECHNICAL.md, DESIGN.md, STRUCTURE-POLICY.md, header-banner.png
├── qa_screenshots/        # Deterministic Playwright captures of core pages & themes
├── intake-data/           # 26-question schema (schema.json)
└── .github/skills/        # Project-specific agent workflows
```

---

## 4. Env Vars & Verification Commands

| Var | Default | Purpose |
|---|---|---|
| `SONIC_SOUNDS_DB_PATH` | `.meta/sonic-sounds.db` | SQLite database file |
| `SONIC_SOUNDS_ALBUMS_ROOT` | `albums/` | Local root directory for 12-folder album workspaces |
| `SONIC_SOUNDS_LOCK_PATH` | `.meta/daemon.lock` | Singleton daemon lock |
| `SONIC_SOUNDS_LOG_PATH` | `.meta/daemon.log` | Daemon log file |
| `SONIC_SOUNDS_MMX_CMD` | auto-resolved (`mmx`) | Override `mmx` binary path |
| `SONIC_SOUNDS_MUSIC_API_URL` | unset | Optional open-weights `MiniMax-Music3` HTTP endpoint |
| `SONIC_SOUNDS_ALBUM_CANONICAL` | `~/OneDrive/Hermes/albums/Half-Light-Hours` | Canonical seed media directory |
| `SONIC_SOUNDS_E2E_BASE` | `http://127.0.0.1:8793` | E2E daemon base URL |
| `SONIC_SOUNDS_E2E_PORT` | `8793` | E2E daemon port |

```powershell
python -m cli doctor                  # Verify Python, DB, ffmpeg, and mmx 1.0.31
python -m pytest tests/ -q            # Full unit & HTTP integration suite
python e2e/run_all.py                 # Full 5-suite E2E + Playwright verification
python tools/security_audit.py        # Secret & credential scan
python tools/security_gate.py --profile webapp --offline --fail-on high
python tools/check_documentation.py   # Blocking doc/visual check (--advisory for tips)
python scripts/css_audit.py           # Theme token audit
```

Follow [`docs/WRITING-GUIDE.md`](docs/WRITING-GUIDE.md), [`docs/VISUAL-GUIDE.md`](docs/VISUAL-GUIDE.md), and [`docs/GLOSSARY.md`](docs/GLOSSARY.md) when updating documentation or HTML surfaces.

## Versioning and releases (any harness)

Every pull request merged into `master` publishes a release: fewer than 5 pull requests in the release → patch (`v0.4.0` → `v0.4.1`), 5 or more → minor (`v0.4.4` → `v0.5.0`); the major number changes only with the owner's approval (Actions → *Release on merge* → Run workflow → `bump: major`).

`.github/workflows/auto-release.yml` and `tools/auto_release.py` (from the WebApp Boilerplate), configured by `tools/release.json`, bump `pyproject.toml`, `src/sonic_sounds/__init__.py`, the workspace badge in `site/workspace.html` and the README badge and links, move `## [Unreleased]` in `CHANGELOG.md` into `## [X.Y.Z] — date` with the list of pull requests, open and merge the pull request `release: vX.Y.Z` once the required checks pass, tag it and publish the GitHub Release with that CHANGELOG section as notes.

The rule holds for every harness and LLM because GitHub enforces it: `master` is protected (pull request + required checks), and the CI step *Versions are bumped only by the release workflow* fails any pull request that changes the version. In a pull request never edit the version, push tags or run `gh release create`; describe the change under `## [Unreleased]` in `CHANGELOG.md` (the release moves it into the new version section; the pull request titles are listed there too). The release pull request is opened with the repository secret `RELEASE_TOKEN` (the owner's fine-grained personal access token: Contents, Pull requests and Workflows read and write), so its checks run like those of any pull request; without it GitHub holds them on every release until the owner clicks *Approve and run workflows*.

