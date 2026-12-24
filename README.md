<p align="center">
  <img src="docs/header-banner.png" alt="Sonic Sounds — Local-First Music-Album Design & Production Studio" width="100%">
</p>

<h1 align="center">Sonic Sounds</h1>

<p align="center">
  A local-first <strong>music-album design &amp; production studio</strong> in one Rust program. It keeps your albums on your computer, plays them in a cassette player with six themes, and can use <strong>MiniMax <code>mmx</code> (1.0.31+)</strong> to generate lyrics, covers, voice, video and music.
</p>

<p align="center">
  <a href="https://github.com/LegendaryLionMan/sonic-sounds/releases/tag/v0.5.4"><img src="https://img.shields.io/badge/release-v0.5.4-f0c53c?style=for-the-badge" alt="Release v0.5.4"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2dd8f0?style=for-the-badge" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/rust-webassembly-dea584?style=for-the-badge" alt="Written in Rust and WebAssembly">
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

The workspace has the cassette player on top and three panes: albums and views on the left, layers and tracks in the middle, and track details with lyrics on the right.

<p align="center">
  <img src="docs/studio-elements-map.png" alt="Annotated 3-Pane Workspace Elements Map" width="100%">
</p>

---

## Views & Themes at a Glance

Workspace and classic views in [`site/`](site), with **6 themes** (`Mixtape '85`, `Tokyo Night`, `Catppuccin Latte`, `Gruvbox Dark`, `Everforest`, `Kanagawa`):

| 3-Pane Workspace · Studio | Suno-Inspired Create Deck | Maren Sol Vault (12 Folders) |
| :---: | :---: | :---: |
| <img src="qa_screenshots/01_workspace_studio.png" width="260" alt="Workspace with the layers, the tracks and the lyrics panel"> | <img src="qa_screenshots/02_workspace_create.png" width="260" alt="Workspace Create Deck"> | <img src="qa_screenshots/03_workspace_vault.png" width="260" alt="Maren Sol 12-Folder Vault"> |
| **STUDIO**: 1-click album switch, 12-layer pipeline stepper, tracklist, and right-hand MD/LRC inspector. | **CREATE DECK**: 2-click Quick Create (`POST /api/albums/quick-create`), clickable Style Chips, and `mmx` cards. | **MAREN SOL VAULT**: Canonical 12-folder browser (`cover-art/`, `lyrics/`, `music/`, `videos/`, ...) with inline previews. |

| Cassette Wall Library | Tokyo Night Theme | Catppuccin Latte (Light) |
| :---: | :---: | :---: |
| <img src="qa_screenshots/04_library_wall.png" width="260" alt="Library Cassette Wall"> | <img src="qa_screenshots/05_theme_tokyo_night.png" width="260" alt="Tokyo Night Theme"> | <img src="qa_screenshots/06_theme_catppuccin_latte.png" width="260" alt="Catppuccin Latte Theme"> |
| **LIBRARY**: Cassette wall & album player streaming MP3s via HTTP `206` byte-range requests. | **TOKYO NIGHT**: Nocturnal deep-blue palette persisted in `localStorage` with no flash when a page opens. | **CATPPUCCIN LATTE**: Daytime light palette with matching browser `color-scheme` support. |

---

## MiniMax `mmx` Multimodal Pipeline

[`crates/core/src/mmx.rs`](crates/core/src/mmx.rs) makes every call to **`mmx-cli` (`1.0.31+`)**. MiniMax is optional: the library, the player and the editor work without it and without keys.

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

> [!WARNING]
> Generation spends MiniMax credits. Add `--dry-run` to `sonic-sounds invoke` to see the command without running it.

Run `sonic-sounds doctor` or open `/api/mmx/status` to check `mmx` version, authentication, quota, and active models.

---

## Header Music Player

The persistent header player ([`crates/web/src/player/`](crates/web/src/player/)) is on every page with a `78×46` cassette visual, gradient `--vol-pct` volume slider, mute toggle, A/B loop, sleep timer (`⏱`), and **7-button transport** (`⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`):

| Key | Action | Key | Action | Key | Action |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Space` | Play / Pause | `↑ / ↓` | Volume ±5% | `+ / −` | Playback speed (`0.5×`–`2×`) |
| `← / →` | Previous / Next track | `M` | Mute / Unmute | `I` | Elapsed / Remaining time |
| `, / .` | Skip ±15 seconds | `R` | Repeat (`off → all → one`) | `L` / `T` | Lyrics / Tracklist panel |
| `[ / ]` | Set A/B loop points | `S` | Shuffle toggle | `?` / `Esc` | Shortcuts cheatsheet / Close panel |

---

## Quick Start

You need a browser. [FFmpeg](https://ffmpeg.org/download.html) is needed only to master albums.

1. Download the archive for Windows or Linux from the [latest release](https://github.com/LegendaryLionMan/sonic-sounds/releases/latest).
2. Unpack it in any folder.
3. Open a terminal in that folder.
4. Create the example album. Skip this step if you already have a database:

   ```bash
   ./sonic-sounds seed
   ```

5. Start the program:

   ```bash
   ./sonic-sounds serve
   ```

6. Open **`http://127.0.0.1:8765/`**.

To stop it, press `Ctrl+C`. On another system, or to change the code, [build it from source](.github/CONTRIBUTING.md#development-setup).

**If you come from version 0.5.4 or older**, first make a copy of `.meta/`. Then start the new program with the same settings, or point `SONIC_SOUNDS_DB_PATH` and `SONIC_SOUNDS_ALBUMS_ROOT` to your data. [MIGRATION.md](docs/MIGRATION.md) has the equivalent commands and the way back.

---

## Architecture & Developer Guide

<details>
<summary><strong>1. Repository Layout</strong></summary>

```text
sonic-sounds/
├── crates/
│   ├── core/              # Data, albums, builds, MiniMax, mastering, maintenance
│   ├── studio/            # The sonic-sounds program: HTTP, files, command line
│   ├── web/               # The interface, compiled to WebAssembly
│   └── tools/             # sonic-tools: build, browser tests, audits, package, releases
├── site/                  # Pages, styles and six themes
├── intake-data/           # 26-question schema
├── docs/                  # Manuals and pictures
├── qa_screenshots/        # Pictures of the pages
├── tools/                 # Settings of the tools
├── .agents/skills/        # Instructions for agents (.github/skills/ is identical)
└── pipeline-deps.json     # The 12 layers and their order
```

</details>

<details>
<summary><strong>2. Commands & Settings</strong></summary>

| Command | Purpose |
| :--- | :--- |
| `sonic-sounds serve` | Start the daemon on `127.0.0.1:8765` |
| `sonic-sounds doctor` | Check the database, FFmpeg and `mmx` |
| `sonic-sounds status` | Sessions, albums and quota in four lines |
| `sonic-sounds list <albums\|sessions\|artists>` | Show records |
| `sonic-sounds invoke <layer or action> --album <id>` | Run a layer or a MiniMax action (`--dry-run` only shows it) |
| `sonic-sounds finalize <album>` | Master to −14 LUFS, write the tags and close the album |
| `sonic-sounds backup`, `restore <file>` | Copy the database, or go back to a copy |

`sonic-sounds help` lists the other commands.

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `SONIC_SOUNDS_DB_PATH` | `.meta/sonic-sounds.db` | Database |
| `SONIC_SOUNDS_ALBUMS_ROOT` | `albums/` | Album folders |
| `SONIC_SOUNDS_LOCK_PATH` | `.meta/daemon.lock` | Lock of the daemon |
| `SONIC_SOUNDS_LOG_PATH` | `.meta/daemon.log` | Log |
| `SONIC_SOUNDS_MMX_CMD` | found in `PATH` | MiniMax program |
| `SONIC_SOUNDS_MUSIC_API_URL` | none | Server for `MiniMax-Music3` |
| `SONIC_SOUNDS_ALBUM_CANONICAL` | `~/OneDrive/Hermes/albums/Half-Light-Hours` | Media of the example album |

</details>

<details>
<summary><strong>3. Documentation Map</strong></summary>

- **[`docs/USER_MANUAL.md`](docs/USER_MANUAL.md)** — how to use the studio, copies and recovery
- **[`docs/TECHNICAL.md`](docs/TECHNICAL.md)** — how the program works, tests and settings
- **[`docs/MIGRATION.md`](docs/MIGRATION.md)** — from Python to Rust: commands, parity, measurements, way back
- **[`docs/UX-ARCHITECTURE.md`](docs/UX-ARCHITECTURE.md)** — workspace and the 12 folders of an album
- **[`docs/DESIGN.md`](docs/DESIGN.md)** — colours, type, motion and components
- **[`docs/STRUCTURE-POLICY.md`](docs/STRUCTURE-POLICY.md)** — where things go
- **[`AGENTS.md`](AGENTS.md)**, **[`.github/CONTRIBUTING.md`](.github/CONTRIBUTING.md)** and **[`SECURITY.md`](SECURITY.md)** — rules for changes and security

</details>

---

## Verification

```bash
cargo test --locked --workspace
```

```bash
cargo run -p sonic-tools -- e2e
```

The second command starts the real program with test data and checks it in Chromium. Every pull request runs both on Windows and Linux, and also runs the package on a system without Python or Rust. [TECHNICAL.md](docs/TECHNICAL.md#7-tests) lists what they cover.

---

## Versioning & Releases

Sonic Sounds follows [Semantic Versioning](https://semver.org/) using Git tags and [GitHub Releases](https://github.com/LegendaryLionMan/sonic-sounds/releases).

- Current release: **[`v0.5.4`](https://github.com/LegendaryLionMan/sonic-sounds/releases/tag/v0.5.4)** — see [`CHANGELOG.md`](CHANGELOG.md).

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
