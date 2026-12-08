---
name: sonic-sounds-storage
description: Enforce the canonical 12-folder Maren Sol (Half-Light-Hours) album storage standard, dual-root resolution, and path safety across Sonic Sounds.
---

# Sonic Sounds Album Storage Standard (Maren Sol Vault)

Every produced album follows the canonical 12-folder layout established by Maren Sol's *Half-Light Hours* (`~/OneDrive/Hermes/albums/Half-Light-Hours`), enforced by `src/sonic_sounds/storage.py`:

## 1. Canonical 12-Folder Layout (`MAREN_SOL_FOLDERS`)

- `cover-art/` — Front square cover, hi-res artwork, variant explorations (`06_cover_art`)
- `lyrics/` — Markdown track lyrics & structure drafts (`02_lyrics`)
- `lyrics-lrc/` — Synced `.lrc` / `.srt` lyric timings (`05_lrc`)
- `merch/` — Cassette stickers (`78×46`), physical inserts, packaging (`07_cassette`)
- `music/` — Mastered MP3s, `-14 LUFS` renders, `tag-manifest.json` (`03_music`, `04_mastering`, `12_finalize`)
- `posters/` — Tour, launch, and promo posters (`08_posters`)
- `press/` — EPK, DistroKid metadata, podcast scripts & voiceovers (`11_press`, `12_finalize`)
- `prompts/` — Per-track creative prompts and Sonic DNA sheets (`01_brief`, `02_lyrics`, mirrored under `scripts/prompts/`)
- `scripts/` — Album-specific build/tagging helpers (`01_brief`)
- `social/` — Launch cards and square/story social cuts (`09_social`)
- `spotify/` — Canvas loops, Canvas artwork, release kit (`10_spotify`, `12_finalize`)
- `videos/` — Music video concepts, storyboards, rendered clips (`MiniMax-H3`)

## 2. Dual-Root Resolution & Isolation

- **Local Workspace Root:** `albums/<album_id>/` (overrideable via `SONIC_SOUNDS_ALBUMS_ROOT` in tests so unit tests never touch `albums/`).
- **Canonical OneDrive Vault:** `~/OneDrive/Hermes/albums/` checked with case-insensitive folder matching (so `half-light-hours` resolves `Half-Light-Hours` seamlessly), plus `SONIC_SOUNDS_ALBUM_CANONICAL`.
- **Never write album artifacts to `~/Music/`** — always write via `AlbumWorkspace(album_id)` into `<albums_root>/<album_id>/` and mirror cleanly to the canonical OneDrive vault.

## 3. Path-Traversal Safety

- Every relative file query (`AlbumWorkspace.resolve_file()` / `GET /api/albums/<id>/storage/file?path=...`) validates via `safe_rel_path()` and `resolved.relative_to(root.resolve())`. Any `..`, drive prefix, or escape MUST raise `ValueError` and return HTTP `403`.
