# AI Agent Quick-Start Guide — Sonic Sounds

Sonic Sounds is a **local-first music-album studio** written in Rust. One program serves the interface, keeps the data in SQLite and runs the builds. The interface is WebAssembly on plain HTML and CSS. [docs/TECHNICAL.md](docs/TECHNICAL.md) explains how it works.

---

## 1. Rules That Must Hold

1. **Local only**
   - The daemon listens on `127.0.0.1:8765`, never on `0.0.0.0`. No telemetry and no analytics.
   - The database is `.meta/sonic-sounds.db` (`SONIC_SOUNDS_DB_PATH` changes it). Never commit secrets, databases or personal albums.
   - The library and the player work without a network and without keys.
2. **Protect the data**
   - Tests use a temporary database and temporary albums. Never open the personal collection in a test.
   - A structure change is a new numbered file in `crates/core/migrations/`. Never edit an applied one.
   - Writes that read first use `db::transaction`.
3. **Interface**
   - Interactive logic is Rust in `crates/web`. `site/boot.js` is the only handwritten JavaScript. [TECHNICAL.md](docs/TECHNICAL.md#61-javascript) explains the exceptions.
   - Colours come from the tokens in `site/themes.css`, in `:root[data-theme="..."]` blocks. The six themes are `mixtape85`, `tokyo-night`, `catppuccin-latte`, `gruvbox-dark`, `everforest` and `kanagawa`.
   - After a change in `crates/web`, run `cargo run -p sonic-tools -- web`.
4. **Header player** (`crates/web/src/player/`, `site/header-player.css`)
   - **Cassette**: `78×46`, near-black background, clean artwork. Never put marks or glows on the sticker.
   - **Controls**: `⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`. Shuffle stays last.
   - **15-second jumps**: always `⟲` and `⟳`, never text.
   - **Sleep timer**: the icon stays `⏱`. The `.is-active` class shows the state.
   - **Volume**: `--vol-pct` fills the bar. The speaker button mutes and keeps the slider where it is.
   - Each page has one `<audio>` element.
5. **Paid work**
   - Every MiniMax call goes through `crates/core/src/mmx.rs`. Never call `mmx` directly.
   - A running job is never started a second time. Tests use `fake-mmx`.
6. **Windows and paths**
   - Check a process with `OpenProcess` (`crates/core/src/singleton.rs`). Never send it a signal to find out.
   - Get folders from `crates/core/src/paths.rs`. Never write a personal path.

---

## 2. MiniMax `mmx` (`1.0.31+`)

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
├── crates/core/           # Data, albums, builds, MiniMax, mastering, tags, maintenance
├── crates/studio/         # The sonic-sounds program: HTTP, files, command line
├── crates/web/            # The interface, compiled to WebAssembly
├── crates/tools/          # sonic-tools: build, browser tests, audits, package, releases
├── site/                  # Pages, styles, six themes, boot.js (wasm/ is generated)
├── intake-data/           # 26-question schema
├── pipeline-deps.json     # The 12 layers and their order
├── docs/                  # Manuals and pictures
├── qa_screenshots/        # Pictures of the pages
├── tools/                 # Settings: release.json, deps-policy.json, branding/
└── .agents/skills/        # Instructions for agents. .github/skills/ must be identical
```

---

## 4. Commands

| Command | Purpose |
|---|---|
| `cargo fmt --all -- --check` | Format |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | Lints |
| `cargo test --locked --workspace` | Unit, HTTP and daemon tests |
| `cargo run -p sonic-tools -- web` | Build the interface |
| `cargo run -p sonic-tools -- e2e` | Real daemon and real browser on `127.0.0.1:8793` |
| `cargo run -p sonic-tools -- docs` | Links, pictures, pages and skills |
| `cargo run -p sonic-tools -- css` | Colours outside the tokens |
| `cargo run -p sonic-tools -- security --offline --fail-on high` | Secrets and unsafe patterns |
| `cargo run -p sonic-tools -- screenshots` | Take the pictures of the documentation again |
| `cargo run -p sonic-tools -- package` | Archive for this system in `dist/` |
| `cargo run -p sonic-sounds -- doctor` | Database, FFmpeg and `mmx` |

[TECHNICAL.md](docs/TECHNICAL.md#8-settings) lists the `SONIC_SOUNDS_*` settings.

Follow [`docs/WRITING-GUIDE.md`](docs/WRITING-GUIDE.md), [`docs/VISUAL-GUIDE.md`](docs/VISUAL-GUIDE.md), and [`docs/GLOSSARY.md`](docs/GLOSSARY.md) when you change documentation or pages.

## Versioning and releases (any harness)

Every pull request merged into `master` publishes a release: fewer than 5 pull requests in the release → patch (`v0.4.0` → `v0.4.1`), 5 or more → minor (`v0.4.4` → `v0.5.0`); the major number changes only with the owner's approval (Actions → *Release on merge* → Run workflow → `bump: major`).

`.github/workflows/auto-release.yml` and `sonic-tools release` (adapted from the WebApp Boilerplate), configured by `tools/release.json`, bump `Cargo.toml`, `Cargo.lock`, the workspace badge in `site/workspace.html` and the README badge and links, move `## [Unreleased]` in `CHANGELOG.md` into `## [X.Y.Z] — date` with the list of pull requests, open and merge the pull request `release: vX.Y.Z` once the required checks pass, tag it and publish the GitHub Release with that CHANGELOG section as notes. `release.yml` then builds the Windows and Linux archives on the tag, tests them and attaches them with their SHA-256.

The rule holds for every harness and LLM because GitHub enforces it: `master` is protected (pull request + required checks), and the CI step *Versions are bumped only by the release workflow* fails any pull request that changes the version. In a pull request never edit the version, push tags or run `gh release create`; describe the change under `## [Unreleased]` in `CHANGELOG.md` (the release moves it into the new version section; the pull request titles are listed there too). The release pull request is opened with the repository secret `RELEASE_TOKEN` (the owner's fine-grained personal access token: Contents, Pull requests and Workflows read and write), so its checks run like those of any pull request; without it GitHub holds them on every release until the owner clicks *Approve and run workflows*.

