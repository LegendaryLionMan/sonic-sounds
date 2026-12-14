"""e2e/make_fixture_album.py — fixture "canonical" Half-Light-Hours album for CI.

The seed (``db/seed.py``) only records ``mp3_path`` and assets for media it
finds on disk, and the real album lives on the author's machine. On CI the
seed therefore stored NULL audio paths and zero assets, so the audio-range
and asset-gallery E2E suites had nothing to test.

This builds a tiny stand-in album with ffmpeg (silent MP3s, flat-colour
images, 1-second videos) using the exact file names the seed expects. Point
``SONIC_SOUNDS_ALBUM_CANONICAL`` at the output directory for BOTH the seed
and the daemon.

Usage (CI):
  python e2e/make_fixture_album.py "$RUNNER_TEMP/Half-Light-Hours"
"""
from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

PROJ_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(PROJ_ROOT / "src"))

from db.seed import TRACKS, slugify  # noqa: E402

COVER_FRONT = "album-cover-front-square.png"
ARTWORK = [f"artwork-{i:02d}.png" for i in range(1, 6)]
POSTERS = [f"poster-{i:02d}.png" for i in range(1, 5)]
MERCH = ["cassette-sticker.png", "tote-bag.png"]
VIDEOS = [f"visualizer-{i:02d}.mp4" for i in range(1, 5)]


def _ffmpeg(ffmpeg: str, *args: str) -> None:
    subprocess.run([ffmpeg, "-y", "-loglevel", "error", *args], check=True)


def _image(ffmpeg: str, target: Path, colour: str) -> None:
    _ffmpeg(ffmpeg, "-f", "lavfi", "-i", f"color=c={colour}:s=320x320", "-frames:v", "1", str(target))


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        print("ffmpeg not found; cannot build the fixture album", file=sys.stderr)
        return 1
    root = Path(argv[1])
    for sub in ("music", "cover-art", "posters", "merch", "videos"):
        (root / sub).mkdir(parents=True, exist_ok=True)

    for tid, title, _duration, _mood in TRACKS:
        _ffmpeg(ffmpeg, "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo",
                "-t", "4", "-b:a", "128k", str(root / "music" / f"{tid}-{slugify(title)}.mp3"))

    colours = ["0x3b4252", "0x5e81ac", "0x88c0d0", "0xa3be8c", "0xebcb8b", "0xd08770", "0xb48ead"]
    n = 0
    for sub, names in (("cover-art", [COVER_FRONT, *ARTWORK]), ("posters", POSTERS), ("merch", MERCH)):
        for name in names:
            _image(ffmpeg, root / sub / name, colours[n % len(colours)])
            n += 1
    for name in VIDEOS:
        _ffmpeg(ffmpeg, "-f", "lavfi", "-i", f"color=c={colours[n % len(colours)]}:s=320x240:d=1:r=10",
                "-pix_fmt", "yuv420p", str(root / "videos" / name))
        n += 1
    print(f"fixture album: {len(TRACKS)} tracks, {n} images/videos under {root}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
