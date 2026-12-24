# Changelog

All notable changes to **Sonic Sounds** are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> Pre-1.0 versions (`0.x.y`) may introduce structural or API improvements between minor versions.

---

## [Unreleased]

## [0.5.6] — 2026-12-24

### Fixed
- The buttons of the studio bar no longer move when the list of sessions arrives or another session is chosen.

### Pull requests
- fix: keep the studio buttons in place when the sessions arrive (#24)

## [0.5.5] — 2026-12-24

Sonic Sounds is now one Rust program with a WebAssembly interface. Python is no longer needed. The address, the database, the album folders and the settings stay the same. [`docs/MIGRATION.md`](docs/MIGRATION.md) has the equivalent commands, the comparison with 0.5.4 and the way back.

### Added
- Archives for Windows and Linux with the program and the ready interface, attached to each release with their SHA-256.
- `sonic-sounds backup` and `sonic-sounds restore`. The program also copies the database before it changes its structure.
- `sonic-tools`, with the build, the browser tests, the audits, the package and the release checks.

### Changed
- The server, the command line, the builds and the tools are in Rust. The interface logic is in Rust, compiled to WebAssembly.
- `python -m cli …` is now `sonic-sounds …`.

### Fixed
- Mastering reaches the target loudness. It missed it by about 9 dB.
- Two requests at once no longer run, or pay for, the same layer twice.
- Builds use `SONIC_SOUNDS_ALBUMS_ROOT`, and finalizing finds the MP3 files of the album.
- Shuffle, repeat all, mute, the A/B loop and resume work as described.
- Running a layer from the workspace, the buttons of the ⌘K menu and Start New Session work.
- Lyrics you have not saved are no longer replaced when the track changes.
- Pages no longer scroll sideways on small screens, and text has enough contrast in the six themes.
- The studio and the list of albums show the new status right after Pause, Resume or Complete. A late answer could bring the old one back for some seconds.
- The theme menu stays inside the window when the page changes while it is open.
- The buttons of the top bar no longer move when the number of albums or the status arrives, and the bar leaves the title of the page in sight.
- The other corrected defects are in [`docs/MIGRATION.md`](docs/MIGRATION.md#4-defects-of-version-054).

### Security
- Other websites open in the same browser can no longer send orders to the studio.

### Removed
- The Python code, its tests and its dependencies.

### Pull requests
- feat: move Sonic Sounds to Rust and WebAssembly (#20)
- fix: keep the top bar and the theme menu in place and ignore late answers (#22)

## [0.5.4] — 2026-12-17

### Added
- **Documentation quality gate & writing guides**: added `docs/WRITING-GUIDE.md`, `docs/VISUAL-GUIDE.md`, `docs/GLOSSARY.md`, `tools/check_documentation.py` (with local-server path support for `site/`), and `tests/test_documentation.py`, wired into `.github/workflows/tests.yml`.
- Added written flow summary for `studio.js` Mermaid sequence diagram in `docs/TECHNICAL.md` and fixed the stale `AGENTS.md` link in `.github/PULL_REQUEST_TEMPLATE.md`.

### Security
- Synced updated `tools/auto_release.py`, `tools/security_gate.py`, `tools/deps_check.py`, and `.github/workflows/{auto-release,deps-check,security-scan}.yml` from WebApp boilerplate `v1.1.10`.

### Pull requests
- chore: adopt documentation quality gate and release security hardening (#16)

## [0.5.3] — 2026-12-16

### Fixed
- Consolidated the duplicate `### Fixed` headings in the `0.5.0` section of `CHANGELOG.md` (closes #10).

### Pull requests
- docs: consolidate duplicate ### Fixed heading in v0.5.0 changelog (#14)

## [0.5.2] — 2026-12-16

### Added
- **Blocking Security Gate, Credentials Check & `.gitignore` Verification** (`tools/security_gate.py`, `.github/workflows/security-scan.yml`): enforces credential safety, mandatory `.gitignore` patterns, zero hardcoded personal paths across `scripts/`/`tools/`/`tests/`/`docs/`, and CycloneDX SBOM generation.
- **Opt-In Dependency Check** (`tools/deps_check.py`, `tools/deps-policy.json`, `.github/workflows/deps-check.yml`, `.github/workflows/dependency-review.yml`, `.github/dependabot.yml`): report-only weekly summary by default (`"auto_pr": false`, Dependabot `open-pull-requests-limit: 0`), plus hardened `.gitignore`.

### Pull requests
- chore: add blocking security gate, opt-in deps check & clean paths (#12)

## [0.5.1] — 2026-12-14

### Fixed
- **CI `e2e advanced`**: the job could never pass on Linux. It looked for Chrome at hardcoded per-user paths, so every browser suite failed with `ECONNREFUSED` on port 9333. Chromium is now discovered portably (`SONIC_SOUNDS_CHROME`, Playwright cache, system Chrome), launched headless with a temp profile on Linux, and the visible window is unchanged on Windows.
- **CI `e2e advanced`**: the seed records audio paths and assets only for media it finds on disk, and the real album only exists on the author machine, so CI had no audio (404) and zero assets (empty gallery). `e2e/make_fixture_album.py` now builds a small fixture album with ffmpeg (silent MP3s, images, short videos), the workflow installs ffmpeg and points `SONIC_SOUNDS_ALBUM_CANONICAL` at it for both the seed and the daemon.
- **CI `e2e advanced`**: the intake autosave check read `Object.keys(localStorage)[0]`, whose order is unspecified, so it could pick an entry left by another suite in the shared browser profile. It now reads the most recently saved intake entry.
- **Static handlers**: `/site/<path>` and `/assets/<path>` returned HTTP 500 for a path containing an encoded NUL (`%00`); they now return 400.

### Pull requests
- fix(ci): make e2e advanced runnable on Linux, return 400 for NUL paths (#9)

## [0.5.0] — 2026-12-12

### Added
- **Release on merge**: every pull request merged into `master` publishes a release (1–4 pull requests → patch, 5 or more → minor, major only with the owner's approval) through `.github/workflows/auto-release.yml`. Release pull requests are opened with the repository secret `RELEASE_TOKEN` (the owner's fine-grained token), so their checks run without a manual approval; the CI version check lets through only the release workflow's own pull request (`release/vX.Y.Z`, titled `release: vX.Y.Z`, with a higher version).

### Fixed
- `tests/test_project_hygiene.py` pinned the version to `0.4.0`, so the first automatic release failed its checks; it now checks that `pyproject.toml`, `__version__` and the workspace badge agree. `tools/qa_capture.py` reads the version for the elements-map title instead of hardcoding it.
- **Linux CI**: `tests/test_singleton.py::TestPidAliveCtypesFallback` is now skipped on non-Windows platforms, since it passes the Windows-only `creationflags` to `subprocess.Popen` and exercises the Windows `OpenProcess` path. Windows behavior is unchanged.
- **Linux CI**: `tests/test_studio_guide.py` now locates `node` with `shutil.which` instead of the Windows-only `where` command, so it runs (or skips cleanly) on Linux/macOS.
- **Linux CI**: `tests/test_sweepers.py::TestLogRotateSweeper::test_no_rotation_when_under_threshold` writes its fixture as bytes, so the expected size no longer depends on Windows `\r\n` newline translation.

### Pull requests
- fix(ci): skip Windows-only ctypes PID test on non-Windows (#1)
- docs: Related repos section linking the WebApp Boilerplate (#2)
- Release on every merged PR (1–4 PRs patch, 5+ minor) (#3)
- fix(release): open release PRs with RELEASE_TOKEN so their checks run (#5)
- fix(tests): stop pinning the version so release PRs pass (#7)

## [0.4.0] — 2026-12-08

### Added
- **Suno-Inspired 3-Pane Unified Workspace (`site/workspace.html`, `site/workspace.css`, `site/workspace.js`)**:
  - Consolidated workflow into Left Rail (`+ Quick Create Album`, 4 view tabs `1`–`4`, instant Album Switcher, live `mmx` badge, `[data-theme-mount]`), Center Stage (`Studio`, `Create Deck` with clickable style chips & MiniMax `mmx` cards, `Library`, and `Maren Sol Vault`), and Right Inspector (waveform, Suno metatags `[Intro]`/`[Verse 1]`/`[Chorus]`/`[Bridge]`/`[Outro]`, Markdown/LRC lyrics editor, live activity feed).
  - Updated root redirect (`GET /` -> `302 /site/workspace.html`) while preserving all classic pages with quick `⚡ Workspace` topbar links.
  - Added public `window.HeaderPlayer` bridge (`loadAlbum`, `playTrack`, `playTrackById`, `togglePlay`, `getState`, `refreshLyrics`), `'header-player:state'` custom events, and `/api/tracks/<id>/lyrics` syncing in `site/header-player.js`.
- **Canonical Maren Sol (`Half-Light-Hours`) Album Storage Engine (`src/sonic_sounds/storage.py`)**:
  - Added `MAREN_SOL_FOLDERS` (12 canonical folders), `LAYER_STORAGE_MAP`, `AlbumWorkspace` with dual-root local + case-insensitive OneDrive resolution (`SONIC_SOUNDS_ALBUMS_ROOT` override for isolated tests), and `safe_rel_path()` traversal defense.
  - Added HTTP endpoints in `src/build/handlers_albums.py`: `POST /api/albums/quick-create`, `GET /api/albums/<id>/storage`, `POST /api/albums/<id>/scaffold`, `GET /api/albums/<id>/storage/file` (`403` on path traversal), and `GET/PUT /api/tracks/<id>/lyrics`.
  - Refactored `/api/albums/<id>/cover`, `/api/assets/<id>`, and `/api/audio/<id>` in `src/build/serve.py` to use `AlbumWorkspace.resolve_file()`.
- **Documentation, Skills & Tests**:
  - Added `docs/UX-ARCHITECTURE.md` and `.github/skills/sonic-sounds-storage/SKILL.md`.
  - Updated `.github/skills/sonic-sounds-{pipeline,mmx,qa}/SKILL.md` and `.agents/skills/album-studio-day-ship-pattern/SKILL.md`.
  - Added `tests/test_storage_and_workspace.py` covering storage scaffolding, traversal blocks, quick-create, lyrics editing, and workspace routes.

### Removed
- **Legacy Prototype & Doc Clutter Purge**:
  - Removed obsolete prototype/exploration folders (`site/penpot-pages/`, `site/mixtape85/`, `site/templates/`, `site/premium-cassette-animations.html`, `docs/assets/screenshots/`, `docs/research/`, `tests/screenshots/`).
  - Migrated legacy track prompts out of `scripts/prompts/` into `albums/twenty-two/prompts/`.

---

## [0.3.0] — 2026-12-08

### Added
- **Casio-Inspired Repository Structure**:
  - Moved Python backend (`build/`, `db/`, `sweepers/`, `cli.py`) under `src/` with a centralized `src/sonic_sounds/paths.py` resolver and `src/sonic_sounds/__main__.py`.
  - Consolidated restored album media and historical planning/design archives cleanly under `albums/` and `archive/` (gitignored heavy binaries so local media stays intact while keeping git lightweight).
  - Added `AGENTS.md` and `.github/skills/` (`sonic-sounds-pipeline`, `sonic-sounds-mmx`, `sonic-sounds-qa`) + `.github/CONTRIBUTING.md`.
- **MiniMax `mmx` (`1.0.31`) Multimodal Integration (`src/sonic_sounds/mmx.py`)**:
  - Upgraded `mmx-cli` to `1.0.31` and unified dispatch across `text.chat` (`MiniMax-M3.1-Flash` / `MiniMax-M4`), `image.generate` (`MiniMax-H3-Image` with `--aspect-ratio`, `--size`, `--area`, 1–16 ref images), `video.generate` (`MiniMax-H3`), `speech.synthesize` (`speech-2.8-hd`), `speech.transcribe` (`asr-1.0`), `vision.describe`, `search.query`, and `music.generate` (`music-3.0` policy guard).
  - Added `GET /api/mmx/status` endpoint, `"mmx"` health subsystem, and `python -m cli doctor` diagnostics.
- **Branding & Deterministic Visual QA**:
  - Generated `docs/header-banner.png` (`1120×360`), `docs/studio-elements-map.png`, and 6 reproducible `qa_screenshots/` via `tools/render_branding.py` and `tools/qa_capture.py`.
  - Added `tools/security_audit.py` secret scanner, `tests/test_mmx_multimodal.py`, and `tests/test_project_hygiene.py`.

### Fixed
- **Windows `is_pid_alive` Crash**: Replaced `os.kill(pid, 0)` in `src/build/singleton.py` with `ctypes.windll.kernel32.OpenProcess` / `GetExitCodeProcess`, fixing `tests/test_singleton_signals.py` on Windows.
- **Quota Sweeper (`src/sweepers/quota.py`)**: Now invokes `mmx quota show --output json --quiet` and parses `mmx 1.0.31` `model_remains[]` payloads into `quota_snapshots`.
- **Standalone `tests/test_library_player.py`**: Refactored to run against an isolated seeded in-process Quart app with an MP3 fixture (including `Range: bytes=0-1` → `206`).
- **Async DB Isolation & Thread Hygiene**: Added `close_db()` lifecycle cleanup in `src/build/handlers_intake.py`, offloaded `get_album()` in `src/build/handlers_build.py`, and tracked `src/db/migrations/001_initial_schema.sql` cleanly in git.
- **Portable Paths & Seed Resilience**: Eliminated hardcoded user paths in `src/db/seed.py`, `scripts/`, `tools/`, and `e2e/`; `db.seed` now seeds cleanly even without external OneDrive media.
- **UTF-8 `CHANGELOG.md` & CI**: Removed binary NUL bytes from `CHANGELOG.md` and fixed the background seed race in `.github/workflows/tests.yml`.

---

## [0.2.0] — 2026-09-04

### Added
- 15 keyboard shortcuts (`Space`, `←/→`, `,/.`, `↑/↓`, `M`, `R`, `S`, `[/]`, `+/−`, `I`, `L`, `T`, `?`, `Esc`).
- A/B loop, playback speed (`0.5×`–`2×`), elapsed/remaining toggle, keyboard shortcut cheatsheet, and cassette reel animations.
- 6-theme design system (`mixtape85`, `tokyo-night`, `catppuccin-latte`, `gruvbox-dark`, `everforest`, `kanagawa`).

### Changed
- Renamed repository from `album-studio` / `sonic-studio` to `Sonic Sounds` (`SONIC_SOUNDS_*` environment variables).
- Reordered header player transport (`⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`) and widened cassette slot to `78×46`.

---

## [0.1.2] — 2026-09-04

### Added
- Colorful ASCII hero banner and updated documentation.

## [0.1.1] — 2026-09-04

### Changed
- Documentation cleanup and open-source release metadata (`LICENSE`, `SECURITY.md`, issue/PR templates).

## [0.1.0] — 2026-09-04

### Added
- Initial public release of the 12-layer pipeline, Quart daemon, SQLite WAL schema, and persistent header music player.
