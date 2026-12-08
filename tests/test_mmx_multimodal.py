"""tests/test_mmx_multimodal.py — Unit & HTTP integration tests for MiniMax mmx 1.0.31+."""
from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
for p in (str(SRC), str(ROOT)):
    if p not in sys.path:
        sys.path.insert(0, p)

from sonic_sounds import mmx
from build import invoke as build_invoke


class TestMmxModelsAndResolution(unittest.TestCase):
    def test_latest_models_pin_current_generation(self):
        self.assertEqual(mmx.LATEST_MODELS["text"], "MiniMax-M3.1-Flash")
        self.assertEqual(mmx.LATEST_MODELS["text_reasoning"], "MiniMax-M4")
        self.assertEqual(mmx.LATEST_MODELS["image"], "MiniMax-H3-Image")
        self.assertEqual(mmx.LATEST_MODELS["video"], "MiniMax-H3")
        self.assertEqual(mmx.LATEST_MODELS["speech"], "speech-2.8-hd")
        self.assertEqual(mmx.LATEST_MODELS["asr"], "asr-1.0")
        self.assertEqual(mmx.LATEST_MODELS["music"], "music-3.0")

    def test_resolve_mmx_cmd_honours_env_override(self):
        with patch.dict(os.environ, {"SONIC_SOUNDS_MMX_CMD": "/custom/bin/mmx"}):
            self.assertEqual(mmx.resolve_mmx_cmd(), "/custom/bin/mmx")

    def test_escape_for_cmd_escapes_newlines_and_quotes(self):
        escaped = mmx.escape_for_cmd('line1\n"line2"\\end')
        self.assertNotIn("\n", escaped)
        self.assertIn(r"\n", escaped)
        self.assertIn(r"\"", escaped)
        self.assertIn(r"\\", escaped)


class TestMmxModalityDispatchers(unittest.TestCase):
    def setUp(self):
        self.tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-mmx-test-"))
        self.captured: list[list[str]] = []

    def tearDown(self):
        shutil.rmtree(self.tmpdir, ignore_errors=True)

    def _fake_runner(self, stdout: str = "ok", rc: int = 0):
        def _run(args):
            self.captured.append(list(args))
            return mmx.InvokeResult(
                action=" ".join(args[1:3]),
                args=list(args),
                exit_code=rc,
                stdout=stdout,
            )
        return _run

    def test_text_chat_never_combines_quiet_and_output_json(self):
        res = mmx.text_chat("Write a chorus", runner=self._fake_runner('{"content":[]}'))
        self.assertTrue(res.ok)
        cmd = self.captured[0]
        self.assertEqual(cmd[1:3], ["text", "chat"])
        self.assertIn("--output", cmd)
        self.assertNotIn("--quiet", cmd)
        self.assertIn("MiniMax-M3.1-Flash", cmd)

    def test_image_generate_uses_h3_image_and_out_dir(self):
        res = mmx.image_generate(
            output_dir=self.tmpdir,
            prompt="mixtape cassette",
            aspect_ratio="1:1",
            area="2K",
            output_format="png",
            ref_images=["ref1.png"],
            runner=self._fake_runner("Saved: cover.png"),
        )
        self.assertTrue(res.ok)
        cmd = self.captured[0]
        self.assertEqual(cmd[1:3], ["image", "generate"])
        self.assertIn("MiniMax-H3-Image", cmd)
        self.assertIn("--out-dir", cmd)
        self.assertIn("--aspect-ratio", cmd)
        self.assertIn("--area", cmd)
        self.assertIn("--output-format", cmd)
        self.assertIn("--image", cmd)

    def test_video_generate_uses_minimax_h3(self):
        out = self.tmpdir / "reel.mp4"
        res = mmx.video_generate(
            prompt="neon tape reels spinning",
            output_path=out,
            duration=6,
            ratio="9:16",
            runner=self._fake_runner(str(out)),
        )
        self.assertTrue(res.ok)
        cmd = self.captured[0]
        self.assertEqual(cmd[1:3], ["video", "generate"])
        self.assertIn("MiniMax-H3", cmd)
        self.assertIn("--duration", cmd)
        self.assertIn("--ratio", cmd)
        self.assertIn("--download", cmd)

    def test_speech_synthesize_and_transcribe(self):
        mp3 = self.tmpdir / "liner.mp3"
        r1 = mmx.speech_synthesize(
            text="Welcome to Half-Light Hours.",
            output_path=mp3,
            emotion="calm",
            runner=self._fake_runner(),
        )
        self.assertTrue(r1.ok)
        self.assertEqual(self.captured[0][1:3], ["speech", "synthesize"])
        self.assertIn("speech-2.8-hd", self.captured[0])

        srt = self.tmpdir / "liner.srt"
        r2 = mmx.speech_transcribe(
            audio_file=mp3,
            response_format="srt",
            timestamp_level="word",
            output_path=srt,
            runner=self._fake_runner(),
        )
        self.assertTrue(r2.ok)
        self.assertEqual(self.captured[1][1:3], ["speech", "transcribe"])
        self.assertIn("asr-1.0", self.captured[1])
        self.assertIn("--timestamp-level", self.captured[1])

    def test_vision_and_search(self):
        r1 = mmx.vision_describe(
            image_path=self.tmpdir / "cover.png",
            prompt="Check text contrast",
            runner=self._fake_runner("{}"),
        )
        self.assertTrue(r1.ok)
        self.assertEqual(self.captured[0][1:3], ["vision", "describe"])

        r2 = mmx.search_query(query="dream folk production", runner=self._fake_runner("{}"))
        self.assertTrue(r2.ok)
        self.assertEqual(self.captured[1][1:3], ["search", "query"])
        self.assertIn("--q", self.captured[1])

    def test_music_generate_blocks_legacy_models(self):
        for old_model in ("music-2.6", "music-2.5", "music-2.0"):
            with self.assertRaises(ValueError):
                mmx.music_generate(
                    output_dir=self.tmpdir,
                    prompt="test",
                    model=old_model,
                    runner=self._fake_runner(),
                )

    def test_build_invoke_dispatches_all_modalities(self):
        mock_proc = type("M", (), {"returncode": 0, "stdout": "ok\n", "stderr": ""})()
        with patch("build.invoke.subprocess.run", return_value=mock_proc):
            for action, extra in (
                ("text.chat", {"prompt": "hi"}),
                ("image.generate", {"prompt": "cover"}),
                ("video.generate", {"prompt": "loop"}),
                ("speech.synthesize", {"prompt": "hello"}),
                ("speech.transcribe", {"audio_file": str(self.tmpdir / "a.mp3")}),
                ("vision.describe", {"image_path": str(self.tmpdir / "c.png")}),
                ("search.query", {"query": "ambient"}),
            ):
                res = build_invoke.invoke(
                    action=action,
                    album_id="half-light-hours",
                    layer_id="01_brief",
                    output_base=self.tmpdir,
                    **extra,
                )
                self.assertTrue(res.ok, f"{action} failed")

    def test_retry_on_rc6_transport_error(self):
        calls = {"n": 0}

        def flaky_run(args):
            calls["n"] += 1
            if calls["n"] == 1:
                return mmx.InvokeResult("image generate", list(args), exit_code=6, stderr="network")
            return mmx.InvokeResult("image generate", list(args), exit_code=0, stdout="Saved: ok.png")

        with patch("sonic_sounds.mmx.time.sleep"):
            res = mmx.image_generate(
                output_dir=self.tmpdir,
                prompt="cover",
                retry_on_transport_error=True,
                runner=flaky_run,
            )
        self.assertTrue(res.ok)
        self.assertTrue(res.retried)
        self.assertEqual(calls["n"], 2)


class TestMmxQuotaAndHealthEndpoint(unittest.IsolatedAsyncioTestCase):
    def test_parse_quota_payload_model_remains_format(self):
        payload = {
            "model_remains": [
                {"model_name": "general", "current_interval_remaining_percent": 12, "remains_time": 5445740},
                {"model_name": "video", "current_interval_remaining_percent": 100, "remains_time": 5445740},
            ]
        }
        parsed = mmx.parse_quota_payload(payload)
        self.assertEqual(parsed["general_pct"], 12)
        self.assertEqual(parsed["video_pct"], 100)
        self.assertEqual(parsed["interval_remains_ms"], 5445740)

    def test_parse_quota_payload_nested_data_format(self):
        payload = {
            "data": {
                "model_remains": [
                    {"model_name": "general", "current_interval_remaining_percent": 77, "remains_time": 1000},
                    {"model_name": "speech", "current_interval_remaining_percent": 88, "remains_time": 1000},
                ]
            }
        }
        parsed = mmx.parse_quota_payload(payload)
        self.assertEqual(parsed["general_pct"], 77)
        self.assertEqual(parsed["audio_pct"], 88)

    async def test_api_mmx_status_masks_keys(self):
        tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-mmx-http-"))
        tempdb = tmpdir / "test.db"
        os.environ["SONIC_SOUNDS_DB_PATH"] = str(tempdb)
        for mod_name in list(sys.modules):
            if mod_name == "db" or mod_name.startswith("db.") or mod_name.startswith("build."):
                del sys.modules[mod_name]
        try:
            from db import migrations
            from build.serve import create_app

            migrations.bootstrap_initial_migration(tempdb)
            migrations.run_migrations(tempdb)

            fake_doc = {
                "installed": True,
                "cmd": "mmx",
                "version": "mmx 1.0.31",
                "auth_ok": True,
                "auth_method": "api-key",
                "auth_source": "config.json",
                "key_preview": "sk-c...z0kg",
                "latest_models": dict(mmx.LATEST_MODELS),
                "modalities": list(mmx.SUPPORTED_MODALITIES),
                "quota": {"general_pct": 12, "video_pct": 100, "interval_remains_ms": 5000},
            }
            app = create_app()
            client = app.test_client()
            with patch("sonic_sounds.mmx.mmx_doctor", return_value=fake_doc):
                resp = await client.get("/api/mmx/status")
            self.assertEqual(resp.status_code, 200)
            body = await resp.get_json()
            self.assertEqual(body["version"], "mmx 1.0.31")
            self.assertEqual(body["key_preview"], "sk-c...z0kg")
            self.assertIn("MiniMax-H3-Image", json.dumps(body))
        finally:
            try:
                from db.connection import close_all
                close_all()
            except Exception:
                pass
            for mod_name in list(sys.modules):
                if mod_name == "db" or mod_name.startswith("db.") or mod_name.startswith("build."):
                    del sys.modules[mod_name]
            os.environ.pop("SONIC_SOUNDS_DB_PATH", None)
            shutil.rmtree(tmpdir, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
