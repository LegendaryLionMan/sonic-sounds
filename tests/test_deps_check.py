"""Unit tests for tools/deps_check.py (offline specs, cooldown, licenses & opt-in policy)."""
from __future__ import annotations

import datetime as dt
import json
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools import deps_check as dc  # noqa: E402


def test_deps_check_offline_runs_cleanly_on_repo():
    rep = dc.evaluate_dependencies(REPO_ROOT, profile="webapp", offline=True)
    assert rep["offline"] is True
    assert rep["policy"]["auto_pr"] is False
    assert rep["auto_pr_enabled"] is False
    assert any(d["name"] == "pytest" for d in rep["dependencies"])


def test_should_open_pr_defaults_off_and_honors_opt_in_sources():
    assert dc.should_open_pr({"auto_pr": False}, env={}) is False
    assert dc.should_open_pr({"auto_pr": True}, env={}) is True
    assert dc.should_open_pr({"auto_pr": False}, env={"VARS_DEPS_AUTO_PR": "true"}) is True
    assert dc.should_open_pr({"auto_pr": False}, input_open_pr=True, env={}) is True


def test_evaluate_dependencies_respects_cooldown_and_disallowed_licenses(tmp_path: Path):
    (tmp_path / "tools").mkdir()
    (tmp_path / "tools" / "deps-policy.json").write_text(
        json.dumps({"auto_pr": False, "cooldown_days": 5, "disallowed_licenses": ["GPL-3.0-only"], "ignore_packages": []}),
        encoding="utf-8",
    )
    (tmp_path / "pyproject.toml").write_text(
        '[project]\nname = "x"\nversion = "0.1.0"\ndependencies = ["safe==1.0.0", "range>=1.0.0", "fresh==1.0.0", "unknown-age==1.0.0", "beta==1.0.0", "copyleft==1.0.0"]\n',
        encoding="utf-8",
    )

    def fake_lookup(dep, _today):
        if dep["name"] == "safe":
            return {"latest": "1.1.0", "age_days": 10, "license": "MIT"}
        if dep["name"] == "range":
            return {"latest": "1.2.0", "age_days": 10, "license": "MIT"}
        if dep["name"] == "fresh":
            return {"latest": "1.0.1", "age_days": 1, "license": "MIT"}
        if dep["name"] == "unknown-age":
            return {"latest": "1.0.2", "age_days": None, "license": ""}
        if dep["name"] == "beta":
            return {"latest": "1.1.0b1", "age_days": 20, "license": "MIT"}
        return {"latest": "2.0.0", "age_days": 30, "license": "GPL-3.0-only"}

    rep = dc.evaluate_dependencies(tmp_path, profile="webapp", offline=False, today=dt.date(2026, 12, 16), lookup_fn=fake_lookup)
    assert [c["name"] for c in rep["safe_candidates"]] == ["safe"]
    assert [v["name"] for v in rep["license_violations"]] == ["copyleft"]
    changed = dc.apply_safe_updates(tmp_path, rep)
    assert changed == ["pyproject.toml"]
    assert '"safe==1.1.0"' in (tmp_path / "pyproject.toml").read_text(encoding="utf-8")
    assert '"range>=1.0.0"' in (tmp_path / "pyproject.toml").read_text(encoding="utf-8")


def test_deps_check_workflow_uses_force_with_lease():
    wf = (REPO_ROOT / ".github" / "workflows" / "deps-check.yml").read_text(encoding="utf-8")
    assert "--force-with-lease=" in wf and "git push --force origin" not in wf
    assert "41898282+github-actions[bot]@users.noreply.github.com" in wf
