"""tests/test_library_player.py — In-process Quart tests for library.html + player APIs."""
from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
for p in (str(SRC), str(ROOT)):
    if p not in sys.path:
        sys.path.insert(0, p)


def _isolate_tempdb():
    tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-test-lib-player-"))
    tempdb = tmpdir / "test.db"
    os.environ["SONIC_SOUNDS_DB_PATH"] = str(tempdb)
    for mod_name in list(sys.modules):
        if mod_name == "db" or mod_name.startswith("db.") or mod_name.startswith("build."):
            del sys.modules[mod_name]
    return tmpdir, tempdb


def _drop_isolation():
    try:
        from db.connection import close_all
        close_all()
    except Exception:
        pass
    for mod_name in list(sys.modules):
        if mod_name == "db" or mod_name.startswith("db.") or mod_name.startswith("build."):
            del sys.modules[mod_name]
    os.environ.pop("SONIC_SOUNDS_DB_PATH", None)


class _IsolatedLibraryAppTestCase(unittest.IsolatedAsyncioTestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmpdir, cls.tempdb = _isolate_tempdb()
        from db import migrations, albums as db_albums
        from db.connection import open_db, close_db

        migrations.bootstrap_initial_migration(cls.tempdb)
        migrations.run_migrations(cls.tempdb)
        db_albums.create_artist("maren-sol", "Maren Sol", db_path=cls.tempdb)
        db_albums.create_album(
            "half-light-hours",
            "Half-Light Hours",
            "maren-sol",
            runtime_min=40,
            db_path=cls.tempdb,
        )

        # Create a real minimal MP3 fixture relative to PROJ_ROOT so Range 206 works offline/CI
        cls.fixture_dir = ROOT / "albums" / "_test_fixture"
        cls.fixture_dir.mkdir(parents=True, exist_ok=True)
        cls.fixture_mp3 = cls.fixture_dir / "01-dusk-index.mp3"
        # Valid MPEG-1 Layer III frame header + padding bytes
        cls.fixture_mp3.write_bytes(b"\xff\xfb\x90\x00" + b"\x00" * 512)

        conn = open_db(cls.tempdb)
        try:
            conn.execute(
                """INSERT INTO tracks (id, album_id, track_num, title, duration_sec, mp3_path, status)
                   VALUES (?, ?, ?, ?, ?, ?, ?)""",
                (
                    "half-light-hours:01",
                    "half-light-hours",
                    1,
                    "Dusk Index",
                    204,
                    "albums/_test_fixture/01-dusk-index.mp3",
                    "tagged",
                ),
            )
            conn.commit()
        finally:
            close_db()

    @classmethod
    def tearDownClass(cls):
        _drop_isolation()
        shutil.rmtree(cls.fixture_dir, ignore_errors=True)
        shutil.rmtree(cls.tmpdir, ignore_errors=True)

    async def asyncSetUp(self):
        from build.serve import create_app
        self.app = create_app()
        self.client = self.app.test_client()


class TestLibraryPlayerMarkup(_IsolatedLibraryAppTestCase):
    async def test_library_html_has_mount_slot(self):
        resp = await self.client.get("/site/library.html")
        self.assertEqual(resp.status_code, 200)
        html = (await resp.get_data()).decode("utf-8")
        self.assertIn('id="library-player-mount"', html)

    async def test_library_html_links_player_js(self):
        resp = await self.client.get("/site/library.html")
        html = (await resp.get_data()).decode("utf-8")
        self.assertIn("/site/library-player.js", html)

    async def test_library_html_links_player_css(self):
        resp = await self.client.get("/site/library.html")
        html = (await resp.get_data()).decode("utf-8")
        self.assertIn("/site/library-player.css", html)

    async def test_mount_slot_in_main_between_hero_and_grid(self):
        resp = await self.client.get("/site/library.html")
        html = (await resp.get_data()).decode("utf-8")
        i_mount = html.find("library-player-mount")
        i_grid = html.find("shell-grid")
        self.assertGreater(i_mount, 0)
        self.assertGreater(i_grid, 0)
        self.assertLess(i_mount, i_grid)


class TestLibraryPlayerAssets(_IsolatedLibraryAppTestCase):
    async def test_player_js_served(self):
        resp = await self.client.get("/site/library-player.js")
        self.assertEqual(resp.status_code, 200)
        js = (await resp.get_data()).decode("utf-8")
        self.assertIn("lib-player", js)
        self.assertIn("/api/albums", js)
        self.assertIn("/api/audio/", js)
        self.assertIn("audio", js.lower())
        for ctrl in ["playpause", "prev", "next", "seek", "vol"]:
            self.assertIn(ctrl, js)

    async def test_player_css_served(self):
        resp = await self.client.get("/site/library-player.css")
        self.assertEqual(resp.status_code, 200)
        css = (await resp.get_data()).decode("utf-8")
        for sel in (".lib-player", ".lib-tracklist", ".lib-progress", ".lib-playpause"):
            self.assertIn(sel, css)

    async def test_player_js_uses_existing_audio_paths(self):
        resp = await self.client.get("/site/library-player.js")
        js = (await resp.get_data()).decode("utf-8")
        self.assertIn("/api/audio/${", js)


class TestApiRequiredByPlayer(_IsolatedLibraryAppTestCase):
    async def test_albums_returns_at_least_one(self):
        resp = await self.client.get("/api/albums")
        self.assertEqual(resp.status_code, 200)
        parsed = await resp.get_json()
        albums = parsed if isinstance(parsed, list) else parsed.get("items", [])
        self.assertGreater(len(albums), 0)

    async def test_tracks_endpoint_serves_tracks_for_at_least_one_album(self):
        resp = await self.client.get("/api/albums/half-light-hours/tracks")
        self.assertEqual(resp.status_code, 200)
        tracks = await resp.get_json()
        self.assertGreater(len(tracks), 0)

    async def test_audio_endpoint_supports_range_request(self):
        resp = await self.client.get(
            "/api/audio/half-light-hours:01",
            headers={"Range": "bytes=0-1"},
        )
        self.assertEqual(resp.status_code, 206)


if __name__ == "__main__":
    unittest.main()
