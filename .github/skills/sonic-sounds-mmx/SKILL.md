---
name: sonic-sounds-mmx
description: Invoke MiniMax mmx 1.0.31+ across text, image, video, speech, ASR, vision, and search modalities in Sonic Sounds.
---

# MiniMax `mmx` Integration Guide (`1.0.31+`)

1. **Always go through `src/sonic_sounds/mmx.py` (or `src/build/invoke.py`) and surface in `site/workspace.html` Create Deck**:
   - `LATEST_MODELS` pins `MiniMax-M3.1-Flash` / `MiniMax-M4` (text), `MiniMax-H3-Image` (image), `MiniMax-H3` (video), `speech-2.8-hd` (TTS), `asr-1.0` (ASR), and `music-3.0` (music).
   - In the Create Deck (`site/workspace.html`), quick-invoke cards map each modality cleanly to its layer (`02_lyrics`, `05_lrc`, `06_cover_art`, `10_spotify`, `11_press`) and save artifacts into the Maren Sol 12-folder vault.
2. **CLI Flag Rules**:
   - `mmx text chat`: NEVER pass `--quiet` together with `--output json` (thinking-only responses print empty stdout when combined).
   - `mmx image generate`: Use `--out-dir <dir>` (or `--out <file>`) and `--aspect-ratio` / `--size <WxH>`; `--image` accepts 1–16 reference images on `MiniMax-H3-Image`.
   - `mmx quota show`: Always pass `--output json --quiet` and parse `model_remains[]` (checking both top-level and `data.model_remains`).
   - `mmx music`: Upstream `mmx-cli` retired `music` commands; `music-3.0` (`MiniMaxAI/MiniMax-Music3`) integrates via `SONIC_SOUNDS_MUSIC_API_URL` or a custom `SONIC_SOUNDS_MMX_CMD` shim. Never allow `music-2.6` or older.
3. **Windows**:
   - Resolve `mmx.cmd` via `resolve_mmx_cmd()` (`SONIC_SOUNDS_MMX_CMD` → `shutil.which` → npm global path).
   - Run `python -m cli doctor` to verify auth and version before media generation.
