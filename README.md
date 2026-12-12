<p align="center">
  <img src="docs/header-banner.png" alt="Sonic Sounds — Local-First Music-Album Design & Production Studio" width="100%">
</p>

<h1 align="center">Sonic Sounds</h1>

<p align="center">
  A local-first <strong>music-album design &amp; production studio</strong> powered by a Quart ASGI daemon, SQLite WAL state, a zero-build 6-theme studio UI with a persistent cassette music player, and <strong>MiniMax <code>mmx</code> (1.0.31+)</strong> multimodality.
</p>

<p align="center">
  <a href="https://github.com/LegendaryLionMan/sonic-sounds/releases/tag/v0.4.0"><img src="https://img.shields.io/badge/release-v0.4.0-f0c53c?style=for-the-badge" alt="Release v0.4.0"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2dd8f0?style=for-the-badge" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/python-3.11%2B-3776ab?style=for-the-badge" alt="Python 3.11+">
  <img src="https://img.shields.io/badge/MiniMax-mmx%201.0.31-f25cb0?style=for-the-badge" alt="MiniMax mmx 1.0.31">
</p>

<p align="center">
  <a href="#studio-elements-map">Studio Map</a> ·
  <a href="#views--themes-at-a-glance">Views &amp; Themes</a> ·
  <a href="#minimax-mmx-multimodal-pipeline">MiniMax mmx</a> ·
  <a href="#header-music-player">Music Player</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#architecture--developer-guide">Architecture</a> ·
  <a href="#versioning--releases">Releases</a>
</p>

---

## Studio Elements Map

Everything in the **v0.4.0 3-Pane Unified Workspace** at a glance — persistent cassette player, left navigation & album switcher rail, 12-layer pipeline + tracklist, and Track & Suno Lyrics inspector:

<p align="center">
  <img src="docs/studio-elements-map.png" alt="Annotated 3-Pane Workspace Elements Map" width="100%">
</p>

---

## Views & Themes at a Glance

Zero-build plain HTML/CSS/JS workspace & classic views in [`site/`](site) with instant switching across **6 curated themes** (`Mixtape '85`, `Tokyo Night`, `Catppuccin Latte`, `Gruvbox Dark`, `Everforest`, `Kanagawa`):

| 3-Pane Workspace · Studio | Suno-Inspired Create Deck | Maren Sol Vault (12 Folders) |
| :---: | :---: | :---: |
| <img src="qa_screenshots/01_workspace_studio.png" width="260" alt="Workspace Studio"> | <img src="qa_screenshots/02_workspace_create.png" width="260" alt="Workspace Create Deck"> | <img src="qa_screenshots/03_workspace_vault.png" width="260" alt="Maren Sol 12-Folder Vault"> |
| **STUDIO**: 1-click album switch, 12-layer pipeline stepper, tracklist, and right-hand MD/LRC inspector. | **CREATE DECK**: 2-click Quick Create (`POST /api/albums/quick-create`), clickable Style Chips, and `mmx` cards. | **MAREN SOL VAULT**: Canonical 12-folder browser (`cover-art/`, `lyrics/`, `music/`, `videos/`, ...) with inline previews. |

| Cassette Wall Library | Tokyo Night Theme | Catppuccin Latte (Light) |
| :---: | :---: | :---: |
| <img src="qa_screenshots/04_library_wall.png" width="260" alt="Library Cassette Wall"> | <img src="qa_screenshots/05_theme_tokyo_night.png" width="260" alt="Tokyo Night Theme"> | <img src="qa_screenshots/06_theme_catppuccin_latte.png" width="260" alt="Catppuccin Latte Theme"> |
| **LIBRARY**: Cassette wall & album player streaming MP3s via HTTP `206` byte-range requests. | **TOKYO NIGHT**: Nocturnal deep-blue palette persisted in `localStorage` with zero-FOUC transitions. | **CATPPUCCIN LATTE**: Daytime light palette with matching browser `color-scheme` support. |

---

## MiniMax `mmx` Multimodal Pipeline

[`src/sonic_sounds/mmx.py`](src/sonic_sounds/mmx.py) wraps **`mmx-cli` (`1.0.31+`)** with portable binary discovery, Windows command escaping, `rc=6` transport retries, and the latest MiniMax models:

| Modality | Action / Command | Latest Model | Purpose in Sonic Sounds |
| :--- | :--- | :--- | :--- |
| **Text & Lyrics** | `text.chat` (`mmx text chat`) | `MiniMax-M3.1-Flash` / `MiniMax-M4` | Concept briefs, songwriting drafts, metadata copy |
| **Cover & Visuals** | `image.generate` (`mmx image generate`) | `MiniMax-H3-Image` (`image-01` fallback) | Square covers, posters, cassette stickers (1–16 refs) |
| **Video Reels** | `video.generate` (`mmx video generate`) | `MiniMax-H3` (`Hailuo-2.3` legacy) | 4–15s animated visualizers & promo teasers |
| **Voice / Narration** | `speech.synthesize` (`mmx speech synthesize`) | `speech-2.8-hd` (`speech-2.8-turbo`) | Liner-note narration, podcast promos, voice drops |
| **Lyrics Sync (ASR)** | `speech.transcribe` (`mmx speech transcribe`) | `asr-1.0` | Audio-to-text & timestamped `srt`/`vtt` lyrics |
| **Visual QA** | `vision.describe` (`mmx vision describe`) | `MiniMax-VLM` | Automated cover-art & UI screenshot inspection |
| **Artist Research** | `search.query` (`mmx search query`) | MiniMax Web Search | Reference-artist & sonic landscape discovery |
| **Music Mastering** | `music.generate` (`MiniMax-Music3`) | `music-3.0` | Full-track synthesis via `SONIC_SOUNDS_MUSIC_API_URL` or custom `mmx` shim (`music-2.6` and older blocked) |

Run `python -m cli doctor` or `GET /api/mmx/status` at any time to verify `mmx` version, authentication, quota, and active models.

---

## Header Music Player

The persistent header player ([`site/header-player.js`](site/header-player.js)) mounts automatically on every page with a `78×46` cassette visual, gradient `--vol-pct` volume slider, mute toggle, A/B loop, sleep timer (`⏱`), and **7-button transport** (`⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`):

| Key | Action | Key | Action | Key | Action |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Space` | Play / Pause | `↑ / ↓` | Volume ±5% | `+ / −` | Playback speed (`0.5×`–`2×`) |
| `← / →` | Previous / Next track | `M` | Mute / Unmute | `I` | Elapsed / Remaining time |
| `, / .` | Skip ±15 seconds | `R` | Repeat (`off → all → one`) | `L` / `T` | Lyrics / Tracklist panel |
| `[ / ]` | Set A/B loop points | `S` | Shuffle toggle | `?` / `Esc` | Shortcuts cheatsheet / Close panel |

---

## Quick Start

```powershell
# 1. Install Sonic Sounds & test tooling (requires Python 3.11+ and mmx-cli 1.0.31+)
python -m pip install -e ".[test]"

# 2. Seed the demo album ("Half-Light Hours") and verify diagnostics
python -m db.seed
python -m cli doctor

# 3. Start the local-first daemon (binds strictly to 127.0.0.1:8765)
python -m build.serve --port 8765
```

Open **`http://127.0.0.1:8765/`** (auto-redirects to the 3-pane [`workspace.html`](site/workspace.html); classic views `studio.html`, `albums.html`, `library.html`, `intake.html` remain available).

---

## Architecture & Developer Guide

<details>
<summary><strong>1. Repository Layout</strong></summary>

```text
sonic-sounds/
├── AGENTS.md                     # AI agent quick-start & non-negotiable invariants
├── CHANGELOG.md                  # Release history (Keep a Changelog)
├── SECURITY.md                   # Threat model & secret-audit guide
├── pyproject.toml                # Package config (src/ layout, console script, pytest)
├── pipeline-deps.json            # 12-layer build DAG specification
├── src/
│   ├── sonic_sounds/             # __init__.py, paths.py, storage.py (12-folder vault), mmx.py
│   ├── build/                    # Quart ASGI daemon, 6 blueprints, runner, lock, Windows singleton
│   ├── db/                       # SQLite WAL pool, schema.sql, tracked migrations/, seed.py
│   ├── sweepers/                 # 5 health threads (idle_pause, wal, quota, mirror, log_rotate)
│   └── cli.py                    # CLI surface (serve, status, list, chat, invoke, finalize, doctor)
├── site/                         # Zero-build workspace & classic UI + 6 themes + header-player
├── scripts/                      # Two-pass ffmpeg mastering, ID3v2.4 tagging, drift guard, CSS audit
├── tests/                        # Unit + Quart HTTP integration + mmx + hygiene tests
├── e2e/                          # 5-suite E2E orchestrator (API, surfaces, Playwright, lint, advanced)
├── tools/                        # render_branding.py, qa_capture.py, security_audit.py, CDP browser
├── qa_screenshots/               # Deterministic Chromium captures of core views & themes
├── docs/                         # USER_MANUAL.md, TECHNICAL.md, DESIGN.md, STRUCTURE-POLICY.md, banners
├── intake-data/                  # 26-question schema (schema.json)
└── .github/                      # CI workflow, CONTRIBUTING.md, issue/PR templates, project skills
```

</details>

<details>
<summary><strong>2. CLI Surface & Environment Variables</strong></summary>

| Command | Purpose |
| :--- | :--- |
| `python -m cli serve --port 8765` | Start the Quart + Hypercorn local daemon |
| `python -m cli doctor` | Verify Python, SQLite DB, `ffmpeg`/`ffprobe`, and `mmx 1.0.31+` |
| `python -m cli status` | Print 4-line global session/album/quota summary |
| `python -m cli list <albums\|sessions\|artists>` | Inspect database records |
| `python -m cli invoke <layer_or_action> --album <id>` | Run a pipeline layer or direct `mmx` modality (`--dry-run` supported) |
| `python -m cli finalize <album_id>` | Master tracks (`-14 LUFS`), write ID3v2.4 tags, flip status to `done` |

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `SONIC_SOUNDS_DB_PATH` | `.meta/sonic-sounds.db` | SQLite database file |
| `SONIC_SOUNDS_ALBUMS_ROOT` | `albums/` | Local root for 12-folder Maren Sol album vaults |
| `SONIC_SOUNDS_LOCK_PATH` | `.meta/daemon.lock` | Singleton daemon PID lock |
| `SONIC_SOUNDS_LOG_PATH` | `.meta/daemon.log` | Rotating daemon log |
| `SONIC_SOUNDS_MMX_CMD` | auto-resolved (`mmx`) | Override `mmx` CLI path |
| `SONIC_SOUNDS_MUSIC_API_URL` | *(unset)* | Optional open-weights `MiniMax-Music3` endpoint |
| `SONIC_SOUNDS_ALBUM_CANONICAL` | `~/OneDrive/Hermes/albums/Half-Light-Hours` | External seed media directory |

</details>

<details>
<summary><strong>3. Documentation Map</strong></summary>

- **[`AGENTS.md`](AGENTS.md)** — Non-negotiable invariants & quick command reference
- **[`docs/UX-ARCHITECTURE.md`](docs/UX-ARCHITECTURE.md)** — Suno-inspired 3-pane workspace & Maren Sol 12-folder vault standard
- **[`docs/USER_MANUAL.md`](docs/USER_MANUAL.md)** — Walkthrough of Intake → Studio → Finalize → Reopen
- **[`docs/TECHNICAL.md`](docs/TECHNICAL.md)** — SQLite schema, Quart blueprints, sweepers, and build runner internals
- **[`docs/DESIGN.md`](docs/DESIGN.md)** — Mixtape '85 palette, typography, motion, and component system
- **[`docs/STRUCTURE-POLICY.md`](docs/STRUCTURE-POLICY.md)** — Folder conventions and mirror discipline
- **[`.github/CONTRIBUTING.md`](.github/CONTRIBUTING.md)** & **[`SECURITY.md`](SECURITY.md)** — Contributor and security policies

</details>

---

## Verification

Every release is verified across the full local test pyramid:

```powershell
python -m pytest tests/ -q        # 676 passed (20 skipped unbuilt/visible-CDP guards)
python e2e/run_all.py             # 5-suite E2E PASS: 122 UX + 55 surface + 16 Playwright + JS lint + 492 advanced
python tools/qa_capture.py        # 6 Chromium QA captures + elements map (0 console errors)
python tools/security_audit.py    # 0 secrets across tracked files
python scripts/css_audit.py       # Theme token compliance audit (0 hardcoded colors in workspace.css)
python -m cli doctor              # Python 3.14, SQLite WAL, ffmpeg/ffprobe, mmx 1.0.31
```

---

## Versioning & Releases

Sonic Sounds follows [Semantic Versioning](https://semver.org/) using Git tags and [GitHub Releases](https://github.com/LegendaryLionMan/sonic-sounds/releases).

- Current release: **[`v0.4.0`](https://github.com/LegendaryLionMan/sonic-sounds/releases/tag/v0.4.0)** — see [`CHANGELOG.md`](CHANGELOG.md) for complete release notes.

## License

Licensed under the [MIT License](LICENSE).

---

## Related repos

<!-- related-repos:start -->
This project is adopted into the boilerplate family as a reference project.

| Repository | What it is |
| :--- | :--- |
| [**WebApp Boilerplate**](https://github.com/LegendaryLionMan/legendarylionman-webapp-boilerplate) | Reusable GitHub template for zero-build, offline-capable web apps (Python tooling, plain HTML/CSS/JS). |
| [Pocket Fables](https://github.com/LegendaryLionMan/pocket-fables) | Offline-capable multilingual children's storybook studio (PT-PT, EN, DE) with MiniMax illustrations, per-page narration, music and video, built into single-file HTML books. |
| [IA Leilões](https://github.com/LegendaryLionMan/ia-leiloes) | Portuguese real-estate auction dashboard with a map by municipality, search and filters, and a comparison with residential sale prices per m² (Leaflet + SQLite). |
| [Grundkenntnistest Zürich](https://github.com/LegendaryLionMan/grundkenntnistest-zurich) | Print-ready card game with all 350 questions of the Zurich naturalisation knowledge test, plus an installable offline quiz app (GitHub Pages and a single HTML file). |
<!-- related-repos:end -->
