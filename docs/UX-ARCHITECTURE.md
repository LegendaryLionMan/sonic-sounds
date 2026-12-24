# Sonic Sounds UX & Album Storage Architecture (`v0.4.0`)

`v0.4.0` reorganizes Sonic Sounds around a **Suno-inspired 3-Pane Unified Command Deck** ([`site/workspace.html`](../site/workspace.html)) backed by the **Canonical Maren Sol (`Half-Light-Hours`) 12-Folder Album Storage Engine** ([`crates/core/src/storage.rs`](../crates/core/src/storage.rs)).

All classic pages (`studio.html`, `albums.html`, `library.html`, `intake.html`, `album.html`, `dashboard.html`) remain intact with a quick `⚡ Workspace` link back to the unified deck.

---

## 1. Suno-Inspired 3-Pane Workspace (`site/workspace.html`)

Instead of hopping between 6 separate pages, every daily studio task sits inside one responsive 3-pane layout anchored below the persistent `76px` cassette header player ([`crates/web/src/player/`](../crates/web/src/player/)):

| Pane | Purpose | Key Controls |
|---|---|---|
| **Left Rail** (`268px`) | Navigation & Context Switcher | `+ Quick Create Album`, 4 view tabs (`1`–`4`), one-click Album Switcher (syncs player + tracks + vault), live `mmx` badge, `[data-theme-mount]` 6-theme selector |
| **Center Stage** (`1fr`) | Production Views | **Studio** (12-layer stepper + tracklist), **Create Deck** (Simple / Custom Suno prompt, clickable Style Chips -> Sonic DNA, MiniMax `mmx` cards), **Library** (filterable discography + instant Play), **Maren Sol Vault** (12-folder browser + inline media/text preview) |
| **Right Inspector** (`360px`) | Track & Live Activity | Track waveform + `Play in Header Deck`, Suno metatag insertion (`[Intro]`, `[Verse 1]`, `[Chorus]`, `[Bridge]`, `[Outro]`), **Markdown / LRC Lyrics Editor** (`PUT /api/tracks/<id>/lyrics`), Locked Decisions & Build Event feed |

### Click-Reduction Gains

| User Task | Legacy Multi-Page Flow | `v0.4.0` Unified Workspace |
|---|---|---|
| **Start a new album + vault** | Intake (26 fields) -> Submit -> Navigate to Studio -> Open Session (~10–25 steps) | Click **+ Quick Create** -> Enter Title/Concept/Style Chips -> **Create Album + Open Vault** (`POST /api/albums/quick-create`) **(2 clicks)** |
| **Switch active album & play** | Studio -> Back to Albums -> Open Album / Library **(3–4 clicks)** | Click album in Left Rail or click **▷ Play** in Library card -> switches the header player, tracks, and inspector live **(1 click)** |
| **Edit & sync track lyrics** | Open disk folder outside app -> find `.md` / `.lrc` -> edit externally | Click track row -> edit Markdown or LRC tab with Suno tags -> **Save Lyrics** **(1–2 clicks)** |
| **Inspect generated album files** | Open Explorer -> navigate to OneDrive `Half-Light-Hours/<folder>` | Switch to **Maren Sol Vault (`4`)** -> pick any of the 12 folders -> inline preview images, audio, video, or text **(2 clicks)** |

---

## 2. Canonical Maren Sol 12-Folder Storage Standard

Derived directly from Maren Sol's flagship release `Half-Light-Hours`, [`Workspace`](../crates/core/src/storage.rs) scaffolds and indexes every album into 12 deterministic subfolders:

```text
albums/<album-slug>/
├── cover-art/       # Layer 06: front square covers, visual explorations
├── lyrics/          # Layer 02: Markdown track lyrics
├── lyrics-lrc/      # Layer 05: timestamped .lrc / .srt synced lyrics
├── merch/           # Layer 07: 78x46 cassette stickers, physical inserts
├── music/           # Layers 03, 04, 12: MP3s, -14 LUFS masters, tag-manifest.json
├── posters/         # Layer 08: tour and launch posters
├── press/           # Layers 11, 12: EPK, DistroKid metadata, podcast assets
├── prompts/         # Layers 01, 02: track prompt sheets & Sonic DNA notes
├── scripts/         # Layer 01: per-album helper scripts & prompts/ compat
├── social/          # Layer 09: square & story launch social graphics
├── spotify/         # Layers 10, 12: Canvas videos & Spotify assets
└── videos/          # Video concepts, storyboards, rendered MiniMax-H3 clips
```

### Dual-Root Resolution & Safety
- `Workspace::roots()` checks `<SONIC_SOUNDS_ALBUMS_ROOT or albums/>/<album_id>/` first, then falls back cleanly to `~/OneDrive/Hermes/albums/` using **case-insensitive directory matching** (so DB ID `half-light-hours` automatically mounts OneDrive's `Half-Light-Hours/`).
- Every relative query passes through `safe_rel_path()` and must stay inside the real path of the album folder, returning HTTP `403` on any `..`, drive-letter, or absolute path traversal attempt.
