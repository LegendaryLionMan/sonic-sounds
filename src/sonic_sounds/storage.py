"""Canonical Maren Sol (`Half-Light-Hours`) album storage engine.

Models every album workspace after the canonical 12-folder Maren Sol layout:
    cover-art/   lyrics/      lyrics-lrc/   merch/
    music/       posters/     press/        prompts/
    scripts/     social/      spotify/      videos/

Supports dual-root resolution (local repo ``albums/<slug>/`` plus canonical
OneDrive vault ``~/OneDrive/Hermes/albums/<Slug>/`` with case-insensitive matching),
strict path-traversal defense, workspace scaffolding, and per-track Markdown + LRC
lyrics reading/writing.
"""
from __future__ import annotations

import json
import os
import re
from pathlib import Path
from typing import Iterable, Optional, Union

from sonic_sounds.paths import ALBUMS_DIR

# Canonical 12-folder layout derived from Maren Sol's Half-Light-Hours vault.
MAREN_SOL_FOLDERS: tuple[str, ...] = (
    "cover-art",
    "lyrics",
    "lyrics-lrc",
    "merch",
    "music",
    "posters",
    "press",
    "prompts",
    "scripts",
    "social",
    "spotify",
    "videos",
)

# Maps 12-layer pipeline stages (see pipeline-deps.json) to canonical folders.
LAYER_STORAGE_MAP: dict[str, tuple[str, ...]] = {
    "01_brief": ("scripts", "prompts"),
    "02_lyrics": ("lyrics", "prompts"),
    "03_music": ("music",),
    "04_mastering": ("music",),
    "05_lrc": ("lyrics-lrc",),
    "06_cover_art": ("cover-art",),
    "07_cassette": ("merch",),
    "08_posters": ("posters",),
    "09_social": ("social",),
    "10_spotify": ("spotify",),
    "11_press": ("press",),
    "12_finalize": ("music", "press", "spotify"),
}

_SLUG_RE = re.compile(r"[^a-z0-9]+")


def slugify_segment(value: str) -> str:
    """Turn a track or album title into a safe lowercase hyphenated slug."""
    s = _SLUG_RE.sub("-", (value or "").strip().lower()).strip("-")
    return s or "untitled"


def albums_root() -> Path:
    """Return the local albums root directory (overrideable via SONIC_SOUNDS_ALBUMS_ROOT)."""
    override = os.environ.get("SONIC_SOUNDS_ALBUMS_ROOT", "").strip()
    if override:
        return Path(override)
    return ALBUMS_DIR


def safe_rel_path(rel_path: str) -> Path:
    """Validate a workspace-relative path against traversal or absolute escapes.

    Raises ValueError on any ``..``, drive prefix, leading slash escape, or empty path.
    """
    if not isinstance(rel_path, str):
        raise ValueError("path must be a string")
    raw = rel_path.strip().replace("\\", "/")
    if not raw:
        raise ValueError("empty relative path")
    # Reject drive letters (e.g. C:/...) or UNC / leading root paths.
    if raw.startswith("/") or (len(raw) >= 2 and raw[1] == ":"):
        raise ValueError(f"absolute path not allowed: {rel_path}")
    parts = [p for p in raw.split("/") if p not in ("", ".")]
    if not parts or any(p == ".." for p in parts):
        raise ValueError(f"path traversal denied: {rel_path}")
    return Path(*parts)


def _dedupe_paths(paths: Iterable[Path]) -> list[Path]:
    """Preserve order while deduplicating paths case-insensitively on Windows."""
    seen: set[str] = set()
    out: list[Path] = []
    for p in paths:
        key = str(p).lower() if os.name == "nt" else str(p)
        if key not in seen:
            seen.add(key)
            out.append(p)
    return out


class AlbumWorkspace:
    """Manages on-disk storage, inventory, scaffolding, and track lyrics for one album."""

    def __init__(self, album_id: str) -> None:
        clean = (album_id or "").strip()
        if not clean or "/" in clean or "\\" in clean or ".." in clean:
            raise ValueError(f"invalid album_id: {album_id!r}")
        self.album_id = clean

    def writable_root(self) -> Path:
        """Return the local writable workspace directory ``<albums_root>/<album_id>``."""
        return albums_root() / self.album_id

    def candidate_roots(self) -> list[Path]:
        """Return ordered candidate storage roots (local workspace + OneDrive vault)."""
        candidates: list[Path] = []
        local_base = albums_root()
        candidates.append(local_base / self.album_id)
        if local_base.is_dir():
            target_l = self.album_id.lower()
            try:
                for child in local_base.iterdir():
                    if child.is_dir() and child.name.lower() == target_l:
                        candidates.append(child)
            except OSError:
                pass

        env_canon = os.environ.get("SONIC_SOUNDS_ALBUM_CANONICAL", "").strip()
        if env_canon:
            canon_p = Path(env_canon)
            if canon_p.name.lower() == self.album_id.lower() or self.album_id.lower() == "half-light-hours":
                candidates.append(canon_p)

        onedrive_albums = Path.home() / "OneDrive" / "Hermes" / "albums"
        if onedrive_albums.is_dir():
            target_l = self.album_id.lower()
            try:
                for child in onedrive_albums.iterdir():
                    if child.is_dir() and child.name.lower() == target_l:
                        candidates.append(child)
            except OSError:
                pass
        candidates.append(onedrive_albums / self.album_id)
        return _dedupe_paths(candidates)

    def existing_roots(self) -> list[Path]:
        """Return only candidate roots that currently exist on disk."""
        return [r for r in self.candidate_roots() if r.is_dir()]

    def primary_root(self) -> Path:
        """Return the first existing root, or the local writable root if unscaffolded."""
        existing = self.existing_roots()
        return existing[0] if existing else self.writable_root()

    def scaffold(
        self,
        *,
        title: Optional[str] = None,
        artist: Optional[str] = None,
        sonic_dna: Optional[str] = None,
    ) -> dict:
        """Ensure the canonical 12-folder Maren Sol structure exists in writable_root()."""
        root = self.writable_root()
        root.mkdir(parents=True, exist_ok=True)
        created: list[str] = []

        for folder in MAREN_SOL_FOLDERS:
            d = root / folder
            if not d.exists():
                d.mkdir(parents=True, exist_ok=True)
                created.append(folder)

        # Compatibility mirror directory used by scripts/generation-manifest.py
        scripts_prompts = root / "scripts" / "prompts"
        if not scripts_prompts.exists():
            scripts_prompts.mkdir(parents=True, exist_ok=True)
            created.append("scripts/prompts")

        readme = root / "README.md"
        if not readme.exists():
            heading = title or self.album_id
            lines = [
                f"# {heading}",
                "",
                f"- **Album ID:** `{self.album_id}`",
                f"- **Artist:** {artist or 'TBD'}",
            ]
            if sonic_dna:
                lines.append(f"- **Sonic DNA (M09):** {sonic_dna}")
            lines.extend(
                [
                    "",
                    "## Canonical Vault Structure",
                    "Generated using the Maren Sol (`Half-Light-Hours`) 12-folder standard:",
                    "",
                    *[f"- `{folder}/`" for folder in MAREN_SOL_FOLDERS],
                    "",
                ]
            )
            readme.write_text("\n".join(lines), encoding="utf-8")
            created.append("README.md")

        manifest = root / "music" / "tag-manifest.json"
        if not manifest.exists():
            manifest.write_text(
                json.dumps({"album_id": self.album_id, "tracks": []}, indent=2),
                encoding="utf-8",
            )
            created.append("music/tag-manifest.json")

        return {
            "album_id": self.album_id,
            "root": str(root),
            "folders": list(MAREN_SOL_FOLDERS),
            "created": created,
        }

    def inventory(self) -> dict:
        """Scan all existing roots and return per-folder file metadata."""
        folders: dict[str, dict] = {
            name: {"count": 0, "bytes": 0, "files": []}
            for name in MAREN_SOL_FOLDERS
        }
        folders["root"] = {"count": 0, "bytes": 0, "files": []}

        seen_rel: set[str] = set()
        total_files = 0
        total_bytes = 0
        existing = self.existing_roots()

        for root in existing:
            root_resolved = root.resolve()
            for dirpath, _dirnames, filenames in os.walk(root_resolved):
                cur = Path(dirpath)
                rel_dir = cur.relative_to(root_resolved)
                for fname in sorted(filenames):
                    fpath = cur / fname
                    rel_path = (rel_dir / fname).as_posix()
                    rel_key = rel_path.lower() if os.name == "nt" else rel_path
                    if rel_key in seen_rel:
                        continue
                    seen_rel.add(rel_key)
                    try:
                        st = fpath.stat()
                    except OSError:
                        continue
                    top_bucket = rel_path.split("/", 1)[0] if "/" in rel_path else "root"
                    if top_bucket not in folders:
                        top_bucket = "root"
                    entry = {
                        "name": fname,
                        "rel_path": rel_path,
                        "folder": top_bucket,
                        "size": st.st_size,
                        "mtime": round(st.st_mtime, 2),
                        "ext": fpath.suffix.lower().lstrip("."),
                        "source_root": str(root),
                    }
                    folders[top_bucket]["files"].append(entry)
                    folders[top_bucket]["count"] += 1
                    folders[top_bucket]["bytes"] += st.st_size
                    total_files += 1
                    total_bytes += st.st_size

        return {
            "album_id": self.album_id,
            "root": str(self.primary_root()),
            "writable_root": str(self.writable_root()),
            "roots": [str(r) for r in existing],
            "total_files": total_files,
            "total_bytes": total_bytes,
            "folders": folders,
        }

    def resolve_file(
        self,
        rel_or_name: str,
        preferred_folders: Optional[tuple[str, ...]] = None,
    ) -> Optional[Path]:
        """Resolve a workspace file safely across local and canonical roots.

        Raises ValueError if ``rel_or_name`` attempts traversal or uses an absolute path.
        """
        rel = safe_rel_path(rel_or_name)
        folder_order = preferred_folders or MAREN_SOL_FOLDERS
        basename = rel.name

        for root in self.existing_roots():
            root_res = root.resolve()
            probes = [root_res / rel]
            # Also probe inside canonical subfolders by basename when given a flat ref
            for folder in folder_order:
                probes.append(root_res / folder / basename)
            for candidate in probes:
                try:
                    resolved = candidate.resolve()
                    resolved.relative_to(root_res)
                except (OSError, ValueError):
                    continue
                if resolved.is_file():
                    return resolved
        return None

    def _track_filenames(self, track: dict) -> tuple[str, str]:
        num = int(track.get("track_num") or 1)
        slug = slugify_segment(str(track.get("title") or f"track-{num:02d}"))
        default_md = f"{num:02d}-{slug}.md"
        default_lrc = f"{num:02d}-{slug}.lrc"

        lyrics_rel = (track.get("lyrics_path") or "").strip()
        md_name = Path(lyrics_rel).name if lyrics_rel else default_md
        lrc_rel = (track.get("lrc_path") or "").strip()
        lrc_name = Path(lrc_rel).name if lrc_rel else default_lrc
        return md_name, lrc_name

    def read_track_lyrics(self, track: dict) -> dict:
        """Read Markdown lyrics and LRC synced lyrics for a track if present on disk."""
        md_name, lrc_name = self._track_filenames(track)
        lyrics_rel = track.get("lyrics_path") or f"lyrics/{md_name}"
        lrc_rel = track.get("lrc_path") or f"lyrics-lrc/{lrc_name}"

        md_file = self.resolve_file(lyrics_rel, preferred_folders=("lyrics",))
        lrc_file = self.resolve_file(lrc_rel, preferred_folders=("lyrics-lrc",))

        return {
            "track_id": track["id"],
            "album_id": self.album_id,
            "track_num": track.get("track_num"),
            "title": track.get("title"),
            "lyrics_path": f"lyrics/{md_name}",
            "lrc_path": f"lyrics-lrc/{lrc_name}",
            "markdown": md_file.read_text(encoding="utf-8", errors="replace") if md_file else "",
            "lrc": lrc_file.read_text(encoding="utf-8", errors="replace") if lrc_file else "",
            "has_markdown": md_file is not None,
            "has_lrc": lrc_file is not None,
        }

    def write_track_lyrics(
        self,
        track: dict,
        *,
        markdown: Optional[str] = None,
        lrc: Optional[str] = None,
        db_path: Optional[Union[str, Path]] = None,
    ) -> dict:
        """Persist track Markdown lyrics and/or LRC timings into writable_root()."""
        from db import albums as db_albums

        root = self.writable_root()
        (root / "lyrics").mkdir(parents=True, exist_ok=True)
        (root / "lyrics-lrc").mkdir(parents=True, exist_ok=True)

        md_name, lrc_name = self._track_filenames(track)
        lyrics_rel = f"lyrics/{md_name}"
        lrc_rel = f"lyrics-lrc/{lrc_name}"

        if markdown is not None:
            (root / "lyrics" / md_name).write_text(markdown, encoding="utf-8")
        if lrc is not None:
            (root / "lyrics-lrc" / lrc_name).write_text(lrc, encoding="utf-8")

        updates: dict = {}
        if markdown is not None and track.get("lyrics_path") != lyrics_rel:
            updates["lyrics_path"] = lyrics_rel
        if lrc is not None and track.get("lrc_path") != lrc_rel:
            updates["lrc_path"] = lrc_rel
        if updates:
            updated = db_albums.update_track(track["id"], db_path=db_path, **updates)
            if updated:
                track = updated

        return self.read_track_lyrics(track)
