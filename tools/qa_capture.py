"""tools/qa_capture.py — Capture deterministic QA screenshots & Studio Elements Map.

Spins up an isolated, freshly seeded Sonic Sounds daemon on an ephemeral port,
renders core pages and themes in headless Chromium, verifies zero console/page
errors, saves screenshots to qa_screenshots/, and creates docs/studio-elements-map.png.
"""
from __future__ import annotations

import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from playwright.sync_api import sync_playwright


def _version() -> str:
    """Current version from src/sonic_sounds/__init__.py (bumped by the release workflow)."""
    init = (Path(__file__).resolve().parent.parent / "src" / "sonic_sounds" / "__init__.py").read_text(encoding="utf-8")
    for line in init.splitlines():
        if line.startswith("__version__"):
            return line.split('"')[1]
    return "0.0.0"

ROOT = Path(__file__).resolve().parent.parent
QA_DIR = ROOT / "qa_screenshots"
MAP_PATH = ROOT / "docs" / "studio-elements-map.png"


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _wait_health(base_url: str, timeout: float = 15.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with urllib.request.urlopen(f"{base_url}/api/health", timeout=1) as resp:
                if resp.status == 200:
                    return True
        except Exception:
            time.sleep(0.25)
    return False


def _ensure_studio_session(base_url: str) -> str:
    import json

    with urllib.request.urlopen(f"{base_url}/api/sessions", timeout=5) as resp:
        sessions = json.loads(resp.read())
    for s in sessions:
        if s.get("status") == "active":
            return s["id"]
    req = urllib.request.Request(
        f"{base_url}/api/sessions",
        data=json.dumps({"album_id": "half-light-hours"}).encode("utf-8"),
        method="POST",
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=5) as resp:
        created = json.loads(resp.read())
    return created["id"]


def _generate_elements_map(studio_png: Path, out_path: Path) -> None:
    """Create an annotated Studio Elements Map inspired by Casio's screen-elements-map."""
    with Image.open(studio_png) as src:
        base = src.convert("RGBA")

    w, h = base.size
    header_h = 84
    footer_h = 96
    canvas = Image.new("RGBA", (w, h + header_h + footer_h), (10, 12, 18, 255))
    canvas.paste(base, (0, header_h))

    draw = ImageDraw.Draw(canvas)
    try:
        font_title = ImageFont.truetype("arialbd.ttf", 22)
        font_sub = ImageFont.truetype("arial.ttf", 14)
        font_tag = ImageFont.truetype("arialbd.ttf", 13)
    except OSError:
        font_title = ImageFont.load_default()
        font_sub = font_title
        font_tag = font_title

    # Title strip
    draw.text((28, 18), f"SONIC SOUNDS v{_version()} · 3-PANE WORKSPACE ELEMENTS MAP", fill=(240, 197, 60, 255), font=font_title)
    draw.text(
        (28, 48),
        "Header Cassette Deck · Left Album & View Rail · Center Studio/Create/Vault Stage · Right Track & Suno Lyrics Inspector",
        fill=(148, 163, 184, 255),
        font=font_sub,
    )

    callouts = [
        ("1. HEADER CASSETTE PLAYER (78x46 cassette, 7-btn transport)", (10, header_h + 2, w - 10, header_h + 74), (45, 216, 240, 255), (20, header_h + 78)),
        ("2. LEFT RAIL (Quick Create, Views 1-4, Album Switcher, Themes)", (6, header_h + 84, 268, h + header_h - 8), (242, 92, 176, 255), (16, h + header_h + 8)),
        ("3. CENTER STAGE (12-Layer Pipeline, Tracklist, Suno Deck, 12-Folder Vault)", (278, header_h + 84, w - 368, h + header_h - 8), (240, 197, 60, 255), (278, h + header_h + 38)),
        ("4. RIGHT INSPECTOR (Waveform, Metatags, MD/LRC Lyrics, Activity)", (w - 358, header_h + 84, w - 6, h + header_h - 8), (76, 175, 80, 255), (w - 490, h + header_h + 8)),
    ]

    for label, box, color, label_pos in callouts:
        draw.rectangle(box, outline=color, width=2)
        lx, ly = label_pos
        tw = draw.textlength(label, font=font_tag) + 16
        draw.rounded_rectangle((lx, ly, lx + tw, ly + 24), radius=6, fill=(13, 17, 28, 240), outline=color, width=1)
        draw.text((lx + 8, ly + 4), label, fill=color, font=font_tag)

    draw.text(
        (28, h + header_h + 70),
        "Captured deterministically in headless Chromium via tools/qa_capture.py",
        fill=(100, 116, 139, 255),
        font=font_sub,
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    canvas.convert("RGB").save(out_path, optimize=True)


def main() -> int:
    QA_DIR.mkdir(parents=True, exist_ok=True)
    port = _free_port()
    base_url = f"http://127.0.0.1:{port}"
    tmpdir = Path(tempfile.mkdtemp(prefix="sonic-sounds-qa-"))
    db_path = tmpdir / "qa.db"
    lock_path = tmpdir / "qa.lock"
    log_path = tmpdir / "qa.log"

    env = os.environ.copy()
    env["SONIC_SOUNDS_DB_PATH"] = str(db_path)
    env["SONIC_SOUNDS_LOCK_PATH"] = str(lock_path)
    env["SONIC_SOUNDS_LOG_PATH"] = str(log_path)
    env["PYTHONPATH"] = str(ROOT / "src")

    seed_proc = subprocess.run(
        [sys.executable, "-m", "db.seed", "--db", str(db_path), "--force"],
        env=env,
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        timeout=30,
    )
    if seed_proc.returncode != 0:
        print(f"Seed failed: {seed_proc.stderr}", file=sys.stderr)
        return 1

    daemon = subprocess.Popen(
        [
            sys.executable,
            "-m",
            "build.serve",
            "--host",
            "127.0.0.1",
            "--port",
            str(port),
            "--lock",
            str(lock_path),
            "--log",
            str(log_path),
        ],
        env=env,
        cwd=str(ROOT),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    try:
        if not _wait_health(base_url):
            print("Daemon failed to start for QA capture", file=sys.stderr)
            return 1

        session_id = _ensure_studio_session(base_url)
        shots = [
            ("01_workspace_studio.png", f"{base_url}/site/workspace.html", "mixtape85", None),
            ("02_workspace_create.png", f"{base_url}/site/workspace.html", "mixtape85", "create"),
            ("03_workspace_vault.png", f"{base_url}/site/workspace.html", "mixtape85", "vault"),
            ("04_library_wall.png", f"{base_url}/site/library.html", "mixtape85", None),
            ("05_theme_tokyo_night.png", f"{base_url}/site/workspace.html", "tokyo-night", None),
            ("06_theme_catppuccin_latte.png", f"{base_url}/site/workspace.html", "catppuccin-latte", None),
        ]

        console_errors: list[str] = []
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True)
            context = browser.new_context(viewport={"width": 1280, "height": 800})
            for filename, url, theme, click_view in shots:
                page = context.new_page()
                page.on("pageerror", lambda err, fn=filename: console_errors.append(f"{fn} pageerror: {err}"))
                page.on(
                    "console",
                    lambda msg, fn=filename: (
                        console_errors.append(f"{fn} console.error: {msg.text}")
                        if msg.type == "error"
                        else None
                    ),
                )
                page.add_init_script(
                    f"localStorage.setItem('sonic-sounds:theme:v1', JSON.stringify({{v:1, theme:'{theme}', appliedAt:Date.now()}}));"
                )
                page.goto(url, wait_until="networkidle", timeout=20000)
                page.evaluate("(t) => { if (window.Themes) window.Themes.set(t); }", theme)
                page.wait_for_timeout(450)
                if click_view:
                    nav = page.locator(f'.ws-nav-btn[data-view="{click_view}"]')
                    if nav.count() > 0:
                        nav.first.click()
                        page.wait_for_timeout(350)
                    if click_view == "create":
                        custom_btn = page.locator('[data-create-mode="custom"]')
                        if custom_btn.count() > 0:
                            custom_btn.first.click()
                            page.wait_for_timeout(200)
                skip_btn = page.locator("button:has-text('Skip tutorial')")
                if skip_btn.count() > 0 and skip_btn.first.is_visible():
                    skip_btn.first.click()
                    page.wait_for_timeout(200)
                page.screenshot(path=str(QA_DIR / filename))
                page.close()
                print(f"Captured qa_screenshots/{filename}")
            browser.close()

        _generate_elements_map(QA_DIR / "01_workspace_studio.png", MAP_PATH)
        print(f"Generated {MAP_PATH.relative_to(ROOT)}")

        if console_errors:
            print("QA console/page errors detected:", file=sys.stderr)
            for err in console_errors:
                print(f"  - {err}", file=sys.stderr)
            return 1
        return 0
    finally:
        daemon.terminate()
        try:
            daemon.wait(timeout=5)
        except subprocess.TimeoutExpired:
            daemon.kill()
        shutil.rmtree(tmpdir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
