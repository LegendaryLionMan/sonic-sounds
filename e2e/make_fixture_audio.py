"""e2e/make_fixture_audio.py — silent MP3 fixtures for CI.

The seeded tracks point at media that only exists on the author's machine
(the canonical OneDrive album folder). CI has no such media, so the audio
Range suite would hit 404. This writes a short silent MP3 for every seeded
track under ``$SONIC_SOUNDS_ALBUMS_ROOT/<album>/<mp3_path>`` using ffmpeg.

Usage (CI):
  SONIC_SOUNDS_DB_PATH=.meta/e2e.db SONIC_SOUNDS_ALBUMS_ROOT=$RUNNER_TEMP/albums \\
      python e2e/make_fixture_audio.py
"""
from __future__ import annotations

import os
import shutil
import sqlite3
import subprocess
import sys
from pathlib import Path

PROJ_ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        print("ffmpeg not found; cannot build fixture audio", file=sys.stderr)
        return 1
    db_path = Path(os.environ.get("SONIC_SOUNDS_DB_PATH") or PROJ_ROOT / ".meta" / "sonic-sounds.db")
    root_env = os.environ.get("SONIC_SOUNDS_ALBUMS_ROOT", "").strip()
    if not root_env:
        print("SONIC_SOUNDS_ALBUMS_ROOT must be set (keeps the repo tree clean)", file=sys.stderr)
        return 1
    root = Path(root_env)
    conn = sqlite3.connect(str(db_path))
    try:
        rows = conn.execute(
            "SELECT album_id, mp3_path FROM tracks WHERE mp3_path IS NOT NULL AND mp3_path != ''"
        ).fetchall()
    finally:
        conn.close()
    made = 0
    for album_id, rel in rows:
        target = root / album_id / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if target.exists():
            continue
        subprocess.run(
            [ffmpeg, "-y", "-loglevel", "error", "-f", "lavfi", "-i",
             "anullsrc=r=44100:cl=stereo", "-t", "4", "-b:a", "128k", str(target)],
            check=True,
        )
        made += 1
    print(f"fixture audio: {made} file(s) created under {root}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
