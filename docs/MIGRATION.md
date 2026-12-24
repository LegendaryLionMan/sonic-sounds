# From Python to Rust and WebAssembly

Version 0.5.4 was the last one in Python. This document records what moved where, how it was compared, what changed and how to go back. The work is described in [issue 19](https://github.com/LegendaryLionMan/sonic-sounds/issues/19).

---

## 1. What stays the same

- The address `http://127.0.0.1:8765`, the pages and their addresses
- The database file, the album folders and the `SONIC_SOUNDS_*` settings
- The HTTP answers. A test replays 199 requests recorded from version 0.5.4 and compares every answer
- The 12 layers, the 12 folders of an album, the 26-question schema and the five maintenance tasks
- The six themes, the cassette player, its seven controls and its shortcuts
- FFmpeg and `mmx` as external programs

You no longer need Python, Quart, Hypercorn or mutagen.

---

## 2. Commands

`sonic-sounds` is the program. `sonic-tools` is for development: run it as `cargo run -p sonic-tools -- <command>`.

### 2.1 Program

| Before | Now |
|---|---|
| `python -m build.serve`, `python -m cli serve` | `sonic-sounds serve` |
| `python -m cli status`, `list`, `chat`, `pause`, `resume`, `complete`, `invoke`, `finalize`, `doctor` | `sonic-sounds` with the same command |
| `python -m db.seed [--force]` | `sonic-sounds seed [--force]` |
| `python -m cli migrate` | `sonic-sounds migrate` |
| `scripts/finalize_album.py` | `sonic-sounds finalize` |
| `scripts/tag-album.py` | `sonic-sounds tag` |
| `scripts/lyrics-to-lrc.py` | `sonic-sounds lrc` |
| `scripts/generation-manifest.py` | `sonic-sounds manifest` |
| `scripts/lock-brief.py` | `sonic-sounds lock-brief` |
| `scripts/check-sonic-drift.py` | `sonic-sounds drift` |
| `scripts/verify_mirror.py` | `sonic-sounds verify-mirror` |
| *(none)* | `sonic-sounds backup`, `sonic-sounds restore` |

### 2.2 Development

| Before | Now |
|---|---|
| `pytest tests/` | `cargo test --locked --workspace` |
| `python e2e/run_all.py`, `scripts/e2e.py`, `tools/ui_smoke.py`, `axe_audit`, `html_validate`, `visual_inspect` | `sonic-tools e2e` |
| `tools/qa_capture.py`, `doc_snapshot` | `sonic-tools screenshots` |
| `screenshot_diff`, `backstop` | `sonic-tools compare` |
| `tools/render_branding.py` | `sonic-tools branding` |
| `perf_trace`, `profile` | `sonic-tools bench` |
| `scripts/css_audit.py`, `stylelint_run` | `sonic-tools css` |
| `tools/check_documentation.py`, `asset_finder` | `sonic-tools docs` |
| `tools/security_audit.py`, `tools/security_gate.py` | `sonic-tools security` |
| `tools/deps_check.py` | `sonic-tools deps` |
| `tools/auto_release.py` | `sonic-tools release` |
| `db_shell` | `sonic-tools sql` |
| `tools/visible_browser.py`, `launch-visible-browser.bat` | `sonic-tools window`; `SONIC_SOUNDS_HEADED=1` shows the browser of `e2e` |
| `dev.py`, `daemon_spawn` | `sonic-sounds serve` |
| `log_tail` | Read `.meta/daemon.log` |
| `csp_builder` | The program sends the policy itself |
| *(none)* | `sonic-tools web`, `sonic-tools package` |

---

## 3. Parity

| Feature | Was in | Is in | Checked by |
|---|---|---|---|
| Albums, tracks, artists, assets | `src/db/`, `handlers_albums.py` | `core/src/db/`, `studio/src/api/albums.rs` | HTTP comparison, `core` tests, `daemon` suite |
| Quick create | `handlers_albums.py` | `api/albums.rs` | HTTP comparison, `quick create` suite |
| Sessions, limit of three, idle hours | `handlers_sessions.py` | `api/sessions.rs`, `db/sessions.rs` | HTTP comparison, `core` tests, two requests at once |
| Events and decisions | `handlers_events.py`, `handlers_decisions.py` | `api/events.rs`, `api/decisions.rs` | HTTP comparison, studio suite |
| Intake and briefs | `handlers_intake.py`, `intake.html` | `api/intake.rs`, `web/src/pages/intake.rs` | HTTP comparison, web tests, intake suite |
| 12 layers and jobs | `db/pipeline.py`, `build/runner.py` | `core/src/runner.rs`, `db/jobs.rs` | HTTP comparison, `core` tests, daemon tests |
| MiniMax: text, image, video, voice, transcription, vision, search, music | `sonic_sounds/mmx.py`, `build/invoke.py` | `core/src/mmx.rs`, `core/src/invoke.rs` | Same command lines as recorded, `fake-mmx`, time limits, stop, quota |
| 12-folder album, lyrics, inventory | `sonic_sounds/storage.py` | `core/src/storage.rs` | HTTP comparison, `core` tests, workspace suite |
| Mastering, tags, report | `scripts/finalize_album.py` | `core/src/finalize.rs`, `tags.rs` | Real FFmpeg on generated sound, tags read back |
| Lyrics timing, manifests, drift, locked brief | `scripts/*.py` | `core/src/production.rs` | `core` tests |
| Audio, covers, files, ranges | `build/serve.py` | `studio/src/http.rs`, `api/files.rs` | HTTP comparison, hashes, seeking suite |
| Migrations, seed, backup | `src/db/` | `core/src/db/` | Database made by 0.5.4, backup during writes |
| Five maintenance tasks | `src/sweepers/` | `core/src/sweepers.rs` | `core` tests, daemon tests |
| One daemon, stale lock, clean stop | `build/singleton.py`, `lock.py` | `core/src/singleton.rs`, `studio/src/daemon.rs` | Daemon tests on Linux and Windows |
| Command line | `src/cli.py` | `studio/src/main.rs` | Daemon tests |
| Player | `header-player.js` | `web/src/player/` | Web tests, six player suites |
| Themes | `themes.js`, `theme-picker.js` | `web/src/themes.rs`, `boot.js` | Web tests, contrast and theme suites |
| Workspace | `workspace.js` | `web/src/pages/workspace.rs` | Workspace suites |
| Studio and guide | `studio.js`, `guide.js` | `pages/studio.rs`, `pages/guide.rs` | Studio and guide suites |
| Albums, album, library, dashboard | Scripts of each page | `pages/*.rs` | One suite per page |
| Release, security, dependencies, documents | `tools/*.py` | `tools/src/` | `tools` tests |

`crates/studio/tests/parity.rs` holds the accepted differences and the reason of each one.

---

## 4. Defects of version 0.5.4

These existed before the migration. They are not regressions.

### 4.1 Fixed in the program

- Mastering missed the target loudness by about 9 dB.
- Builds ignored `SONIC_SOUNDS_ALBUMS_ROOT`.
- Finalizing from the interface did not find the MP3 files of the vault.
- Two requests at once could run, and pay for, the same layer twice.
- A layer that succeeded after being blocked stayed blocked.
- Builds interrupted by a crash stayed as running for ever.
- The daemon ignored `SONIC_SOUNDS_MUSIC_API_URL`.
- `since_id` was applied after the limit, so new events could be missing.
- A `416` answer had no size, and the first answer did not say that jumps are possible.
- Synced lyrics repeated sections and mixed `[Pre-Chorus]` with `[Chorus]`.
- A failed quick create left half an album.
- Another website open in the same browser could archive or finalize an album.
- An intake with three open sessions failed.

### 4.2 Fixed in the interface

- Run Selected Layer sent the wrong fields, and the buttons of the ⌘K menu did nothing.
- Start New Session on the album page did not start one, and the page showed sessions of other albums.
- Some buttons opened pages that do not exist.
- Shuffle had no effect, and repeat all went to the wrong track.
- The volume moved in silence while muted, and mute lost the level.
- Speed and the A/B loop behaved wrongly when the track changed.
- Resume chose the first album. The workspace lost the place of the track.
- Unsaved lyrics were overwritten when the track changed.
- Shortcuts reacted to `Ctrl+R` and `Ctrl+S`, and to `Space` on a focused button.
- The studio showed 9 layers instead of 12, and the activity list showed the oldest entries.
- Several themes had text below a contrast of 4.5:1.
- The studio, library and albums pages scrolled sideways on small screens.
- The player covered the close button of dialogs, and the theme menu left the screen on phones.
- The page footers showed invented quota values and old version numbers.

### 4.3 Kept as they were

- The artist tag of a finalized MP3 has the artist ID, such as `maren-sol`, and not the name.
- The intake page asks 22 of the 26 questions of the schema.
- Album IDs made from the intake lose letters with accents.
- The playback speed goes back to 1× when you change pages.

---

## 5. Measurements

Both versions ran on the same Linux machine with the same example data. Values are medians, with the 95th percentile in brackets.

| Measure | 0.5.4, Python | Rust |
|---|---|---|
| Start to first answer | 248 ms | 7 ms |
| Memory at rest | 43.2 MB | 11.0 MB |
| Memory after the requests of this test | 45.5 MB | 12.0 MB |
| First byte of a track | 3.04 ms (4.19) | 1.23 ms (1.62) |
| Jump of 64 KB in a track | 3.14 ms (4.03) | 1.16 ms (1.57) |
| Health check | 2.07 ms (2.81) | 1.02 ms (1.29) |
| Workspace page | 2.26 ms (4.42) | 0.63 ms (0.88) |
| Program | 0.3 MB of source, 6 MB of packages and an installed Python | 12.8 MB, one file |
| Scripts of the interface | 128 KB | 552 KB (WebAssembly 495 KB, JavaScript 57 KB) |

The scripts of the interface are the one measure that got worse. They come from the same computer, so the effect on opening a page is small. The Rust module covers all pages, and the browser keeps it after the first one.

Repeat the measurement with `cargo run --release -p sonic-tools -- bench`.

---

## 6. Going back to version 0.5.4

The database has the same structure, so both versions open it. This was tested in both directions with example data.

1. Stop the daemon with `Ctrl+C`.
2. Run `sonic-sounds backup before-going-back.db`.
3. Run `git checkout v0.5.4` in the repository.
4. Install that version with `python -m pip install -e .`.
5. Start it with `python -m build.serve --port 8765`.

Your database and albums stay where they are. The new version added no tables and changed no existing file.

To undo the change in the repository, revert the merge commit of the pull request. The release workflow then publishes a new version with the old code.

---

## 7. Boilerplate modules

The project took selected modules from [WebApp Boilerplate v2.0.0](https://github.com/LegendaryLionMan/legendarylionman-webapp-boilerplate/releases/tag/v2.0.0), commit `c8952012a6b888d02f28276f7af75995f1f89bc2`. It was not generated from the boilerplate and did not run its upgrade command. `project-status.json` records this as a partial adoption. Its `verified` field is `false`, because the whole set of files was never synchronised.

| Module | State here |
|---|---|
| Release rules and `auto-release.yml` | Adapted: Cargo versions, `sonic-tools release` |
| `release.yml` | Adapted: archives of the program instead of an HTML file |
| Security checks, `security-scan.yml` | Adapted: no check of standalone HTML |
| Dependency report, `deps-check.yml`, `dependency-review.yml` | Adapted: Cargo and GitHub Actions |
| Documentation check, writing and visual guides | Adapted to these paths |
| Inventory of parts (SBOM) | Adapted |
| Server, pages, themes, service worker, standalone HTML | Not used. The studio has its own |
| Generator, `upgrade`, `fleet` | Not used |
| Numbered folders 00–05 | Not used. [STRUCTURE-POLICY.md](STRUCTURE-POLICY.md#11-phases) maps the phases |
| `codeql.yml` | Not used. The repository has the CodeQL default setup |

No conflict is pending.

---

## 8. Limits of the checks

- Small screens were tested as Chromium windows of that size, not on real phones or tablets.
- Firefox and Safari were not tested.
- Real MiniMax calls were not made. `fake-mmx` answers in the tests.
- The tests use generated albums. No personal album was opened.
