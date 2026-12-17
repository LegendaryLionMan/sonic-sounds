"""Unit tests for tools/security_gate.py (credentials check, .gitignore audit, waivers, SBOM)."""
from __future__ import annotations

import datetime as dt
import json
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools import security_gate as sg  # noqa: E402


def _seed_clean_repo(root: Path, *, profile: str = "webapp") -> None:
    patterns = [pat for pat, _ in sg.COMMON_REQUIRED_IGNORES + sg.COMMON_RUNTIME_GITIGNORE]
    if profile == "webapp":
        patterns += [pat for pat, _ in sg.WEBAPP_RUNTIME_GITIGNORE]
    else:
        patterns += [pat for pat, _ in sg.STOPWATCH_REQUIRED_IGNORES + sg.STOPWATCH_RUNTIME_GITIGNORE]
    (root / ".gitignore").write_text("\n".join(patterns) + "\n", encoding="utf-8")
    (root / "project-status.json").write_text('{"name":"Demo","slug":"demo","version":"0.1.0"}', encoding="utf-8")


def test_security_gate_passes_on_real_repo():
    res = sg.run_security_gate(REPO_ROOT, profile="webapp", offline=True, fail_on="high")
    assert res["passed"] is True, res["findings"]
    assert res["counts"]["critical"] == 0 and res["counts"]["high"] == 0


def test_credentials_check_catches_secret_files_and_literal_assignments(tmp_path: Path):
    _seed_clean_repo(tmp_path)
    (tmp_path / ".env.production").write_text("PORT=8000\n", encoding="utf-8")
    (tmp_path / "src").mkdir()
    secret_val = "ghp_" + ("AbCd1234" * 4)
    (tmp_path / "src" / "cfg.py").write_text(f'API_KEY = "{secret_val}"\n', encoding="utf-8")

    res = sg.run_security_gate(tmp_path, profile="webapp", offline=True)
    rules = {f["rule"] for f in res["findings"]}
    assert "credentials.forbidden_file" in rules
    assert "credentials.hardcoded_assignment" in rules
    assert not res["passed"]


def test_gitignore_check_flags_missing_secret_rules_and_tracked_ignored_file(tmp_path: Path):
    subprocess.run(["git", "-C", str(tmp_path), "init", "-q"], check=True)
    (tmp_path / ".gitignore").write_text("__pycache__/\n*.log\n", encoding="utf-8")
    (tmp_path / "app.log").write_text("tracked despite gitignore\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(tmp_path), "add", "-f", ".gitignore", "app.log"], check=True)

    res = sg.run_security_gate(tmp_path, profile="webapp", offline=True)
    rules = {f["rule"] for f in res["findings"]}
    assert "gitignore.missing_secret_pattern" in rules
    assert "gitignore.tracked_ignored_file" in rules
    assert not res["passed"]


def test_security_waivers_respect_expiration_dates(tmp_path: Path):
    _seed_clean_repo(tmp_path)
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "bad.py").write_text("x = eval('1')\n", encoding="utf-8")

    (tmp_path / ".security-ignore.json").write_text(
        json.dumps([{"rule": "static.python.eval", "path": "src/bad.py", "reason": "test", "expires_at": "2026-12-31"}]),
        encoding="utf-8",
    )
    active = sg.run_security_gate(tmp_path, profile="webapp", offline=True, today=dt.date(2026, 12, 1))
    assert active["passed"] is True
    assert active["waived_count"] == 1

    expired = sg.run_security_gate(tmp_path, profile="webapp", offline=True, today=dt.date(2027, 1, 5))
    assert expired["passed"] is False
    assert any(f["rule"] == "expired_security_waiver" for f in expired["findings"])


def test_sbom_exports_cyclonedx_components_and_validates_version():
    sbom = sg.generate_sbom(REPO_ROOT, "webapp", commit_sha="abc1234def")
    assert sbom["bomFormat"] == "CycloneDX"
    assert sbom["specVersion"] == "1.5"
    comp = sbom["metadata"]["component"]
    assert comp["version"] != "0.0.0"
    assert any(p["name"] == "webapp:commit_sha" and p["value"] == "abc1234def" for p in comp["properties"])
    assert sg.validate_cyclonedx_sbom(sbom) == []
    names = {c["name"]: c for c in sbom["components"]}
    assert "pytest" in names and names["pytest"]["scope"] == "excluded"
    assert "actions/checkout" in names

    tagged = sg.generate_sbom(REPO_ROOT, "webapp", release_version="v9.8.7", commit_sha="deadbeef")
    assert tagged["metadata"]["component"]["version"] == "9.8.7"
    assert sg.validate_cyclonedx_sbom(tagged, expected_version="v9.8.7") == []
    assert sg.validate_cyclonedx_sbom(tagged, expected_version="v9.8.8")

    rc = sg.main(["--profile", "webapp", "--offline", "--validate-sbom", "--release-version", "v1.1.7"])
    assert rc == 0


def test_external_cdn_check_ignores_anchor_links_but_flags_scripts_and_stylesheets(tmp_path: Path):
    _seed_clean_repo(tmp_path)
    dist = tmp_path / "dist"
    dist.mkdir()
    (dist / "links.html").write_text('<a href="https://example.com">Docs</a>\n', encoding="utf-8")
    clean = sg.run_security_gate(tmp_path, profile="webapp", offline=True)
    assert not any(f["rule"] == "static.bundle.external_asset" for f in clean["findings"])

    (dist / "cdn.html").write_text('<script src="https://cdn.example.com/lib.js"></script>\n', encoding="utf-8")
    flagged = sg.run_security_gate(tmp_path, profile="webapp", offline=True)
    assert any(f["rule"] == "static.bundle.external_asset" for f in flagged["findings"])
