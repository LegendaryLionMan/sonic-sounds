"""tests/test_storage_and_workspace.py — Tests for AlbumWorkspace 12-folder Maren Sol vault,
quick-create, track lyrics persistence, path-traversal safety, and workspace routes.
"""
from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SRC_ROOT = PROJECT_ROOT / "src"
for p in (str(SRC_ROOT), str(PROJECT_ROOT)):
    if p not in sys.path:
        sys.path.insert(0, p)

from sonic_sounds.storage import MAREN_SOL_FOLDERS, AlbumWorkspace, safe_rel_path


def _isolate_env():
    tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-ws-test-"))
    tempdb = tmpdir / "test.db"
    tempalbums = tmpdir / "albums"
    tempalbums.mkdir(parents=True, exist_ok=True)
    os.environ["SONIC_SOUNDS_DB_PATH"] = str(tempdb)
    os.environ["SONIC_SOUNDS_ALBUMS_ROOT"] = str(tempalbums)
    for mod_name in list(sys.modules):
        if (
            mod_name == "db"
            or mod_name.startswith("db.")
            or mod_name.startswith("build.")
        ):
            del sys.modules[mod_name]
    return tmpdir, tempdb, tempalbums


def _cleanup_env(tmpdir: Path):
    try:
        from db.connection import close_all
        close_all()
    except Exception:
        pass
    for mod_name in list(sys.modules):
        if (
            mod_name == "db"
            or mod_name.startswith("db.")
            or mod_name.startswith("build.")
        ):
            del sys.modules[mod_name]
    os.environ.pop("SONIC_SOUNDS_DB_PATH", None)
    os.environ.pop("SONIC_SOUNDS_ALBUMS_ROOT", None)
    shutil.rmtree(tmpdir, ignore_errors=True)


class TestAlbumStorageUnit(unittest.TestCase):
    """Pure storage engine tests against an isolated SONIC_SOUNDS_ALBUMS_ROOT."""

    def setUp(self):
        self.tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-storage-unit-"))
        self.old_root = os.environ.get("SONIC_SOUNDS_ALBUMS_ROOT")
        os.environ["SONIC_SOUNDS_ALBUMS_ROOT"] = str(self.tmpdir)

    def tearDown(self):
        if self.old_root is None:
            os.environ.pop("SONIC_SOUNDS_ALBUMS_ROOT", None)
        else:
            os.environ["SONIC_SOUNDS_ALBUMS_ROOT"] = self.old_root
        shutil.rmtree(self.tmpdir, ignore_errors=True)

    def test_scaffold_creates_all_12_maren_sol_folders(self):
        ws = AlbumWorkspace("night-ferry")
        res = ws.scaffold(title="Night Ferry", artist="Maren Sol", sonic_dna="dream-pop")
        self.assertEqual(len(MAREN_SOL_FOLDERS), 12)
        for folder in MAREN_SOL_FOLDERS:
            self.assertTrue((self.tmpdir / "night-ferry" / folder).is_dir(), folder)
        self.assertTrue((self.tmpdir / "night-ferry" / "README.md").is_file())
        self.assertTrue((self.tmpdir / "night-ferry" / "music" / "tag-manifest.json").is_file())
        self.assertIn("cover-art", res["folders"])

    def test_inventory_and_resolve_file(self):
        ws = AlbumWorkspace("harbor-echo")
        ws.scaffold(title="Harbor Echo")
        sample = self.tmpdir / "harbor-echo" / "lyrics" / "01-opener.md"
        sample.write_text("# Opener\n[Verse 1]\nNeon water", encoding="utf-8")

        inv = ws.inventory()
        self.assertEqual(inv["folders"]["lyrics"]["count"], 1)
        self.assertEqual(inv["folders"]["lyrics"]["files"][0]["name"], "01-opener.md")

        resolved = ws.resolve_file("lyrics/01-opener.md")
        self.assertIsNotNone(resolved)
        self.assertEqual(resolved.resolve(), sample.resolve())

    def test_safe_rel_path_rejects_traversal(self):
        for bad in ("../secret.txt", "..\\..\\Windows\\win.ini", "/etc/passwd", "C:/Windows/win.ini", ""):
            with self.assertRaises(ValueError):
                safe_rel_path(bad)


class TestWorkspaceAndStorageHTTP(unittest.IsolatedAsyncioTestCase):
    """HTTP tests for workspace routes, quick-create, storage vault, and track lyrics."""

    @classmethod
    def setUpClass(cls):
        cls.tmpdir, cls.tempdb, cls.tempalbums = _isolate_env()
        from db import migrations
        from db.connection import close_all
        migrations.bootstrap_initial_migration(cls.tempdb)
        migrations.run_migrations(cls.tempdb)
        close_all()
        from build.serve import create_app
        cls.app = create_app()

    @classmethod
    def tearDownClass(cls):
        _cleanup_env(cls.tmpdir)

    async def test_root_redirects_to_workspace_and_page_loads(self):
        client = self.app.test_client()
        r = await client.get("/")
        self.assertEqual(r.status_code, 302)
        self.assertEqual(r.headers.get("Location"), "/site/workspace.html")

        page = await client.get("/site/workspace.html")
        self.assertEqual(page.status_code, 200)
        html = (await page.get_data()).decode("utf-8")
        self.assertIn("SONIC SOUNDS", html)
        self.assertIn("Maren Sol Vault", html)

    async def test_quick_create_scaffolds_vault_and_seeds_tracks(self):
        client = self.app.test_client()
        bad = await client.post("/api/albums/quick-create", json={"artist": "Maren Sol"})
        self.assertEqual(bad.status_code, 400)

        payload = {
            "title": "Saltwater Signals",
            "artist": "Maren Sol",
            "sonic_dna": "dream-pop, tape-warmth",
            "prompt": "Late night harbor trams and shimmer guitar",
            "tracks": ["Harbor Lights", "Tidepool"],
        }
        r = await client.post("/api/albums/quick-create", json=payload)
        self.assertEqual(r.status_code, 201)
        data = await r.get_json()
        album_id = data["album"]["id"]
        self.assertEqual(album_id, "saltwater-signals")
        self.assertEqual(len(data["tracks"]), 2)
        for folder in MAREN_SOL_FOLDERS:
            self.assertTrue((self.tempalbums / album_id / folder).is_dir(), folder)

        # Duplicate title auto-dedupes cleanly to saltwater-signals-2
        r2 = await client.post("/api/albums/quick-create", json={"title": "Saltwater Signals"})
        self.assertEqual(r2.status_code, 201)
        data2 = await r2.get_json()
        self.assertEqual(data2["album"]["id"], "saltwater-signals-2")

    async def test_storage_inventory_file_stream_and_traversal_block(self):
        client = self.app.test_client()
        r = await client.post(
            "/api/albums/quick-create",
            json={"title": "Vault Probe", "tracks": ["Glass Pier"]},
        )
        self.assertEqual(r.status_code, 201)
        album_id = (await r.get_json())["album"]["id"]

        inv_resp = await client.get(f"/api/albums/{album_id}/storage")
        self.assertEqual(inv_resp.status_code, 200)
        inv = await inv_resp.get_json()
        self.assertEqual(inv["album_id"], album_id)
        self.assertIn("music", inv["folders"])

        # README.md was created by scaffold()
        readme_resp = await client.get(f"/api/albums/{album_id}/storage/file?path=README.md")
        self.assertEqual(readme_resp.status_code, 200)
        readme_txt = (await readme_resp.get_data()).decode("utf-8")
        self.assertIn("Vault Probe", readme_txt)

        # Traversal attempts must be 403
        trav_resp = await client.get(f"/api/albums/{album_id}/storage/file?path=../test.db")
        self.assertEqual(trav_resp.status_code, 403)

        # Missing file must be 404
        miss_resp = await client.get(f"/api/albums/{album_id}/storage/file?path=lyrics/nope.md")
        self.assertEqual(miss_resp.status_code, 404)

    async def test_track_lyrics_roundtrip_md_and_lrc(self):
        client = self.app.test_client()
        create = await client.post(
            "/api/albums/quick-create",
            json={"title": "Lyric Vault", "tracks": ["Sodium Lamp"]},
        )
        self.assertEqual(create.status_code, 201)
        track_id = (await create.get_json())["tracks"][0]["id"]

        put_resp = await client.put(
            f"/api/tracks/{track_id}/lyrics",
            json={
                "markdown": "[Verse 1]\nWarm sodium glow on wet asphalt",
                "lrc": "[00:05.00]Warm sodium glow on wet asphalt",
            },
        )
        self.assertEqual(put_resp.status_code, 200)
        put_data = await put_resp.get_json()
        self.assertTrue(put_data["has_markdown"])
        self.assertTrue(put_data["has_lrc"])

        get_resp = await client.get(f"/api/tracks/{track_id}/lyrics")
        self.assertEqual(get_resp.status_code, 200)
        got = await get_resp.get_json()
        self.assertIn("Warm sodium glow", got["markdown"])
        self.assertIn("[00:05.00]", got["lrc"])
        self.assertTrue((self.tempalbums / "lyric-vault" / "lyrics" / "01-sodium-lamp.md").is_file())
        self.assertTrue((self.tempalbums / "lyric-vault" / "lyrics-lrc" / "01-sodium-lamp.lrc").is_file())


if __name__ == "__main__":
    unittest.main()
