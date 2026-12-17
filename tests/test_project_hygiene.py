"""tests/test_project_hygiene.py — Repository structure, security, docs, and hygiene guards."""
from __future__ import annotations

import json
import re
import sys
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools import security_audit


class TestProjectHygiene(unittest.TestCase):
    def test_required_top_level_files_and_dirs_exist(self):
        required_files = [
            "AGENTS.md",
            "CHANGELOG.md",
            "LICENSE",
            "README.md",
            "SECURITY.md",
            "pyproject.toml",
            "pipeline-deps.json",
            ".github/CONTRIBUTING.md",
            "docs/header-banner.png",
            "docs/studio-elements-map.png",
            "docs/USER_MANUAL.md",
            "docs/TECHNICAL.md",
            "docs/DESIGN.md",
            "docs/WRITING-GUIDE.md",
            "docs/VISUAL-GUIDE.md",
            "docs/GLOSSARY.md",
            "docs/STRUCTURE-POLICY.md",
            "tools/check_documentation.py",
            "src/sonic_sounds/__init__.py",
            "src/sonic_sounds/paths.py",
            "src/sonic_sounds/mmx.py",
            "src/db/migrations/001_initial_schema.sql",
        ]
        for rel in required_files:
            self.assertTrue((ROOT / rel).is_file(), f"Missing required file: {rel}")

    def test_qa_screenshots_present(self):
        expected = [
            "01_workspace_studio.png",
            "02_workspace_create.png",
            "03_workspace_vault.png",
            "04_library_wall.png",
            "05_theme_tokyo_night.png",
            "06_theme_catppuccin_latte.png",
        ]
        for name in expected:
            p = ROOT / "qa_screenshots" / name
            self.assertTrue(p.is_file(), f"Missing QA screenshot: {name}")
            self.assertGreater(p.stat().st_size, 5000, f"QA screenshot unexpectedly small: {name}")

    def test_markdown_files_valid_utf8_without_nul_bytes(self):
        for md in (ROOT / "CHANGELOG.md", ROOT / "README.md", ROOT / "AGENTS.md", ROOT / "SECURITY.md"):
            raw = md.read_bytes()
            self.assertNotIn(b"\x00", raw, f"NUL byte found in {md.name}")
            raw.decode("utf-8")

    def test_no_hardcoded_user_home_in_src(self):
        for py in (ROOT / "src").rglob("*.py"):
            text = py.read_text(encoding="utf-8", errors="ignore")
            user_marker = "Users"
            self.assertNotIn(f"C:\\{user_marker}\\lion_", text, f"Hardcoded user path in {py}")
            self.assertNotIn(f"C:/{user_marker}/lion_", text, f"Hardcoded user path in {py}")

    def test_security_audit_clean(self):
        findings = security_audit.scan_repo(ROOT)
        self.assertEqual(findings, [], f"Secret scan findings: {findings}")

    def test_pyproject_and_pipeline_deps_valid(self):
        pyproject = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertEqual(pyproject["project"]["name"], "sonic-sounds")
        # The release workflow bumps the version on every merge: compare the fields, never a fixed number.
        init = (ROOT / "src" / "sonic_sounds" / "__init__.py").read_text(encoding="utf-8")
        version = re.search(r'__version__ = "([0-9]+\.[0-9]+\.[0-9]+)"', init).group(1)
        self.assertEqual(pyproject["project"]["version"], version)
        self.assertIn(f'<span class="ws-badge">v{version}</span>', (ROOT / "site" / "workspace.html").read_text(encoding="utf-8"))

        deps = json.loads((ROOT / "pipeline-deps.json").read_text(encoding="utf-8"))
        self.assertEqual(len(deps["days"]), 12)


if __name__ == "__main__":
    unittest.main()
