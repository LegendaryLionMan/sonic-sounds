# Sonic Sounds: technical reference

This document describes the program for people who change it. To use it, read the [User Manual](USER_MANUAL.md). To see what changed from the Python version, read [MIGRATION.md](MIGRATION.md).

---

## 1. Overview

One program, `sonic-sounds`, serves the interface, keeps the data and runs the builds. It listens on `127.0.0.1:8765`.

```text
browser                              sonic-sounds (one process)
┌──────────────────────┐   HTTP    ┌─────────────────────────────────────┐
│ site/*.html, *.css   │ ────────► │ crates/studio  routes, files, CLI   │
│ site/boot.js         │           │ crates/core    data, builds, tasks  │
│ sonic_web_bg.wasm    │ ◄──────── │                                     │
└──────────────────────┘   JSON    └──────┬───────────┬───────────┬──────┘
                                       SQLite      album       mmx, ffmpeg
                                       (WAL)       folders     (processes)
```

| Crate | Contents |
|---|---|
| `crates/core` | Database, albums, builds, MiniMax, mastering, tags and maintenance. No HTTP and no browser, so every part has unit tests. |
| `crates/studio` | The `sonic-sounds` program: HTTP routes, served files, start and stop, command line. |
| `crates/web` | The interface, compiled to WebAssembly. Pure logic is separate from browser calls and has native tests. |
| `crates/tools` | Development commands. They are not in the package. |

---

## 2. Data

### 2.1 Tables

| Table | Contents |
|---|---|
| `artists`, `albums`, `tracks`, `assets` | The catalogue. A track ID is `<album>:<number>`. |
| `album_sessions` | Work sessions. At most three are open at once. |
| `events` | Chat, build, quota and system messages. `session_id` is empty for builds without a session. |
| `decisions`, `album_briefs` | Answers of the 26-question intake and the locked sonic DNA. |
| `build_jobs` | One row per album and layer, with state, attempts, output and exit code. |
| `lyrics`, `generation_manifests`, `quota_snapshots`, `audit_log` | Lyrics, provenance of the tracks, MiniMax quota and changes. |

### 2.2 Connections

Each request opens its own connection and drops it at the end (`crates/core/src/db/mod.rs`). The database uses WAL mode, foreign keys and a wait of 5 seconds for locks. Writes that read first take the write lock at once with `db::transaction`, so two requests cannot both see a free place.

### 2.3 Migrations

`crates/core/migrations/` holds numbered SQL files, and `MIGRATIONS` in `db/migrations.rs` lists them. The daemon applies the pending ones when it starts.

- Each migration runs in one transaction. A failure leaves the tables and the version as they were.
- The program copies a database that already has data before it changes it. The copy has `before-migration` in its name.
- A second run changes nothing.

### 2.4 Backup and restore

`sonic-sounds backup` copies the database through SQLite, so the copy includes what is still in the WAL file and is consistent while the daemon works. `sonic-sounds restore FILE` checks the copy, keeps the current database next to it and then replaces it. Do not copy the `.db` file by hand while the daemon runs.

---

## 3. HTTP

| Module | Routes |
|---|---|
| `api/albums.rs` | `/api/albums*`, `/api/tracks/{id}/lyrics`, vault inventory and files, `quick-create`, `finalize`, `reopen`, `archive` |
| `api/sessions.rs` | `/api/sessions*`: open, pause, resume, complete, touch, idle hours |
| `api/events.rs` | `/api/events*`, `/api/sessions/{id}/events*` |
| `api/decisions.rs` | `/api/decisions*` and the lists of a session and an album |
| `api/build.rs` | `/api/build/invoke`, `/api/build/jobs*` |
| `api/intake.rs` | `/api/intake/submit`, `/api/intake/brief*` |
| `api/files.rs` | `/`, `/site/*`, `/assets/*`, `/api/audio/{id}`, `/api/assets/{id}`, covers, `/api/health`, `/api/mmx/status` |

The responses are the same as in version 0.5.4. `crates/studio/tests/parity.rs` replays 199 requests recorded from the Python daemon and lists every accepted difference with its reason.

### 3.1 Files

- `/site/` and `/assets/` serve only files inside those folders. The path is decoded, checked and resolved, so `..`, drive letters, links and null bytes cannot leave them.
- Audio, covers and other files are read in parts. `Range` answers `206` with `Content-Range`, and an impossible range answers `416` with the size.
- A track is found in this order: album folder of `SONIC_SOUNDS_ALBUMS_ROOT`, `SONIC_SOUNDS_ALBUM_CANONICAL`, then `~/OneDrive/Hermes/albums/`.

### 3.2 Headers

The program answers `403` to a request with a `Host` that is not this computer, and to a change with the `Origin` of another website. A page open in another tab cannot use the studio or start paid work.

Every response has `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy` and a content security policy. The policy accepts scripts from this server only. It also accepts the fonts of `fonts.googleapis.com` and `fonts.gstatic.com`. Without a network, the pages use the fonts of the system.

---

## 4. Builds

`pipeline-deps.json` defines the 12 layers. A layer runs after the layers it depends on, and a layer with approval waits for it.

| Layer | Action | Approval |
|---|---|---|
| `01_brief` | manual | no |
| `02_lyrics_drafts` | `music.generate` | yes |
| `03_lyrics_finalize` | `music.generate` | yes |
| `04_vocal_recordings` | `music.generate` | no |
| `05_instrumental` | `music.generate` | no |
| `06_cover_art` | `image.generate` | yes |
| `07_cassette_sticker` | `image.generate` | no |
| `08_audio_mastering` | manual | no |
| `09_metadata_isrc` | manual | yes |
| `10_distribution` | manual | no |
| `11_press_kit` | manual | yes |
| `12_finalize` | manual | yes |

A manual layer writes a `MANUAL.md` with what a person has to do.

### 4.1 One job, one payment

1. `POST /api/build/invoke` creates or reuses the job of that album and layer.
2. The program claims the job in one transaction. A second request for a running job gets `409` and starts nothing.
3. The program records `build_started`, runs the action, then records `build_succeeded` or `build_failed`.
4. A failed generation is not repeated. The one exception is exit code 6 of `mmx`, a transport error, which gets a second try after 30 seconds, as in version 0.5.4.
5. Jobs that were running when the program stopped become `failed` at the next start, and can be run again.

### 4.2 MiniMax

All calls go through `crates/core/src/mmx.rs`. It finds `mmx` in `SONIC_SOUNDS_MMX_CMD`, in `PATH`, then in the npm folder. Each call has a time limit, and the program stops the whole process tree when the limit passes or the daemon ends. A queued job can be cancelled. Music goes to `SONIC_SOUNDS_MUSIC_API_URL` if it is set. Models older than `music-3.0` are refused. The studio, the library and the player work without `mmx` and without keys.

### 4.3 Finalizing

`crates/core/src/finalize.rs` measures each track with FFmpeg, normalises it in a second pass (−14 LUFS and −1 dBTP by default) and writes ID3v2.4 tags with the cover. It then writes `loudness-report.json` and marks the album as `done`. FFmpeg and FFprobe are external programs.

---

## 5. Maintenance tasks

`crates/core/src/sweepers.rs` starts one thread per task.

| Task | Every | What it does |
|---|---|---|
| `idle_pause` | 5 min | Pauses sessions without activity for 12 hours |
| `wal_checkpoint` | 15 min | Moves the WAL file into the database |
| `quota` | 5 min | Stores the MiniMax quota |
| `mirror` | 60 min | Copies new and changed album files to the mirror. Never deletes |
| `log_rotate` | 5 min | Starts a new log above 10 MB |

### 5.1 Start and stop

- `.meta/daemon.lock` holds the process ID. A second daemon with the same lock refuses to start. A lock left by a process that no longer exists is replaced.
- On Windows the program checks the process with `OpenProcess`. It never sends a signal to find out.
- `Ctrl+C` and `SIGTERM` end the requests, the running build and the tasks, then remove the lock.

---

## 6. Interface

The pages are plain HTML and CSS. `site/boot.js` applies the saved theme and loads the WebAssembly module, which starts the page named in `data-page`.

| Module | Contents |
|---|---|
| `player/state.rs` | Rules of the player: order, repeat, shuffle, A/B, volume, speed, sleep timer, saved record |
| `player/view.rs`, `player/mod.rs` | Markup, `<audio>` element, keyboard and panels |
| `pages/*.rs` | One module per page |
| `themes.rs` | The six themes and the picker |
| `dom.rs`, `text.rs` | Browser calls, and text without browser calls |

A page has one `<audio>` element, in the header player. Every play button of every page drives it, so two tracks cannot sound at once. The player keeps the track, place, volume, repeat and shuffle in `localStorage`. Changing pages reloads the player at the same place.

### 6.1 JavaScript

| File | Why it is not Rust |
|---|---|
| `site/boot.js` (23 lines) | A page cannot load WebAssembly without JavaScript. The theme must be there before the first paint, to avoid a flash. |
| `site/wasm/sonic_web.js` | Written by `wasm-bindgen` in each build. It connects the module to the browser and is not in the repository. |

The browser tests in `crates/tools` also send short expressions to Chromium to read the page. They are not part of the product.

### 6.2 Studio data

The studio page asks for everything when it opens and every 15 seconds, and for new events every 2 seconds while a session is open.

```mermaid
sequenceDiagram
    participant Page
    participant Daemon
    Page->>Daemon: GET session, album, tracks, assets, events, decisions, jobs
    Daemon-->>Page: JSON
    loop Every 2 s with an open session
        Page->>Daemon: GET /api/sessions/{id}/events?since_id=N
        Daemon-->>Page: new events
    end
    Page->>Daemon: POST /api/build/invoke
    Daemon-->>Page: job with its final state
```

1. The page loads the session in `?session=`, or the most recent one.
2. It asks for events after the last one it has, and adds them to the list.
3. When you run a layer, the page shows it as queued at once. The answer then gives its final state.

---

## 7. Tests

| Command | What it checks |
|---|---|
| `cargo test --locked --workspace` | Rules, database, builds, tags, HTTP parity, daemon life cycle, page logic and tools |
| `cargo run -p sonic-tools -- e2e` | 30 suites with the real daemon and Chromium on `127.0.0.1:8793` |
| `cargo run -p sonic-tools -- e2e --package dist` | The same with the unpacked archive, outside the repository |
| `cargo run -p sonic-tools -- screenshots --sweep DIR` | Every page at six sizes, to look at or to compare |
| `cargo run -p sonic-tools -- bench` | Start, memory, first audio byte and seek |

The tests make their own database, albums and sounds in a temporary folder whose name has spaces and accents. `fake-mmx`, a small program in `crates/studio/src/bin/`, stands in for MiniMax. The tests never read personal albums, use keys or call paid services.

The browser suites cover these areas:

| Area | Checks |
|---|---|
| Daemon | Served files, API contract, sessions limit, security headers, paths outside the site, audio ranges, response times |
| Layout | Six sizes from 360 to 1440 px and landscape, no sideways scroll, targets of 44 px, one player |
| Access | Contrast in six themes, names and headings, keyboard, visible focus, reduced motion, print |
| Player | Seven controls, shortcuts, jumps, seeking in a 90-second MP3, loop, speed, sleep timer, place kept between pages |
| Pages | Quick create, studio, guide, album and gallery, workspace, library, intake, dashboard, daemon gone, module missing |

These are Chromium windows with the size of a phone or tablet. They are not physical devices.

---

## 8. Settings

| Variable | Default | Purpose |
|---|---|---|
| `SONIC_SOUNDS_ROOT` | found from the program | Folder with `site/` and `pipeline-deps.json` |
| `SONIC_SOUNDS_DB_PATH` | `.meta/sonic-sounds.db` | Database |
| `SONIC_SOUNDS_ALBUMS_ROOT` | `albums/` | Album folders |
| `SONIC_SOUNDS_LOCK_PATH` | `.meta/daemon.lock` | Lock of the daemon |
| `SONIC_SOUNDS_LOG_PATH` | `.meta/daemon.log` | Log |
| `SONIC_SOUNDS_MIRROR_DIR` | `~/OneDrive/Hermes/Agents/planning/sonic-sounds` | Target of the mirror task |
| `SONIC_SOUNDS_ALBUM_CANONICAL` | `~/OneDrive/Hermes/albums/Half-Light-Hours` | Media of the example album |
| `SONIC_SOUNDS_MMX_CMD` | found in `PATH` | MiniMax program |
| `SONIC_SOUNDS_MUSIC_API_URL` | none | Server for `music-3.0` |
| `SONIC_SOUNDS_E2E_PORT` | `8793` | Port of the browser tests |
| `CHROME_BIN` | found on the system | Browser for the tests |

---

## 9. Package

`cargo run -p sonic-tools -- package` writes `dist/sonic-sounds-<version>-<system>-<processor>` (`.zip` on Windows, `.tar.gz` elsewhere) and its SHA-256. The archive has the program, the built interface, the manual and the licences of the crates in use. It takes files only from version control, so databases, albums, logs and keys cannot get in.

[AGENTS.md](../AGENTS.md#versioning-and-releases-any-harness) describes the releases.
