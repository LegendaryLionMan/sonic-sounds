"""Centralized project path resolution for Sonic Sounds.

Works from both an editable install (`src/sonic_sounds/`) and direct
source execution without hardcoding user-specific directory paths.
"""
from __future__ import annotations

import os
import tempfile
from pathlib import Path


def _find_project_root() -> Path:
    """Walk up from this file until pyproject.toml or pipeline-deps.json is found."""
    here = Path(__file__).resolve()
    for parent in here.parents:
        if (parent / "pyproject.toml").is_file() or (parent / "pipeline-deps.json").is_file():
            return parent
    return here.parent.parent.parent


PROJ_ROOT: Path = _find_project_root()
SRC_DIR: Path = PROJ_ROOT / "src"
SITE_DIR: Path = PROJ_ROOT / "site"
ALBUMS_DIR: Path = PROJ_ROOT / "albums"
ARCHIVE_DIR: Path = PROJ_ROOT / "archive"
DOCS_DIR: Path = PROJ_ROOT / "docs"
META_DIR: Path = PROJ_ROOT / ".meta"
INTAKE_DIR: Path = PROJ_ROOT / "intake-data"
SCRIPTS_DIR: Path = PROJ_ROOT / "scripts"
QA_SCREENSHOTS_DIR: Path = PROJ_ROOT / "qa_screenshots"
PIPELINE_DEPS_FILE: Path = PROJ_ROOT / "pipeline-deps.json"
ASSETS_DIR: Path = (
    PROJ_ROOT / "assets"
    if (PROJ_ROOT / "assets").exists()
    else ARCHIVE_DIR / "design-assets"
)


def default_album_canonical(slug: str = "Half-Light-Hours") -> Path:
    """Resolve the user's album canonical directory (env override -> OneDrive -> local albums/)."""
    override = os.environ.get("SONIC_SOUNDS_ALBUM_CANONICAL")
    if override:
        return Path(override)
    onedrive = Path.home() / "OneDrive" / "Hermes" / "albums" / slug
    if onedrive.exists():
        return onedrive
    local = ALBUMS_DIR / slug.lower()
    if local.exists():
        return local
    return onedrive


def default_mirror_dir() -> Path:
    """Resolve the OneDrive project mirror target directory."""
    override = os.environ.get("SONIC_SOUNDS_MIRROR_DIR")
    if override:
        return Path(override)
    return Path.home() / "OneDrive" / "Hermes" / "Agents" / "planning" / "sonic-sounds"


def default_temp_dir(subdir: str = "sonic-sounds-smoke") -> Path:
    """Return a portable temporary working directory."""
    return Path(tempfile.gettempdir()) / subdir
