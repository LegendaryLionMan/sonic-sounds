"""Release on merge (managed by the WebApp Boilerplate; identical in every repository).

1–4 merged PRs -> patch, 5+ -> minor, major only by the owner; plus a check of this
repository's own ``tools/release.json`` so a renamed version field is caught in CI.
"""
from __future__ import annotations

import datetime as dt
import importlib.util
import shutil
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("auto_release", REPO_ROOT / "tools" / "auto_release.py")
ar = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ar)

DAY = dt.date(2026, 12, 13)


@pytest.mark.parametrize(
    ("count", "requested", "expected"),
    [(0, "auto", None), (1, "auto", "patch"), (4, "auto", "patch"), (5, "auto", "minor"), (9, "auto", "minor"),
     (1, "major", "major"), (0, "patch", "patch")],
)
def test_decide_bump(count, requested, expected):
    assert ar.decide_bump(count, requested) == expected


def test_auto_never_picks_major():
    assert all(ar.decide_bump(n) != "major" for n in range(50))


@pytest.mark.parametrize(
    ("current", "part", "expected"),
    [("1.1.1", "patch", "1.1.2"), ("1.1.9", "patch", "1.1.10"), ("1.1.4", "minor", "1.2.0"), ("1.2.3", "major", "2.0.0")],
)
def test_next_version(current, part, expected):
    assert ar.next_version(current, part) == expected


def test_release_prs_end_the_range_and_never_count():
    commits = [
        [{"number": 7, "title": "fix: later"}],
        [{"number": 6, "title": "release: v1.1.2"}],
        [{"number": 3, "title": "docs: earlier"}],
    ]
    assert ar.prs_until_release(commits) == [{"number": 7, "title": "fix: later"}]
    assert ar.release_version_of([{"number": 6, "title": "release: v1.1.2"}]) == "1.1.2"
    assert not ar.is_release_pr({"title": "release notes for v2"})


CL_BRACKETS = {"unreleased": "## [Unreleased]", "heading": "## [v{version}] - {date}",
               "changes_heading": "### Changed", "pr_heading": "### Pull requests"}


def test_roll_changelog_moves_unreleased_and_lists_prs():
    text = "# Changelog\n\n## [Unreleased]\n\n### Fixed\n- A bug.\n\n## [v1.1.1] - 2026-12-12\n\n### Added\n- Old.\n"
    out = ar.roll_changelog(text, CL_BRACKETS, "1.1.2", DAY, [{"number": 3, "title": "fix: a bug"}])
    assert ("## [Unreleased]\n\n## [v1.1.2] - 2026-12-13\n\n### Fixed\n- A bug.\n\n### Pull requests\n"
            "- fix: a bug (#3)\n\n## [v1.1.1] - 2026-12-12") in out
    assert out.count("- Old.") == 1


def test_roll_changelog_without_unreleased_section_and_other_formats():
    cl = {**CL_BRACKETS, "unreleased": "", "heading": "## [{version}] — {date}"}
    text = "# Changelog\n\nIntro.\n\n## [0.4.0] — 2026-12-08\n\n- Old.\n"
    out = ar.roll_changelog(text, cl, "0.4.1", DAY, [{"number": 2, "title": "docs: x"}])
    assert "Intro.\n\n## [0.4.1] — 2026-12-13\n\n### Changed\n- docs: x (#2)\n\n## [0.4.0] — 2026-12-08" in out

    pt = {**CL_BRACKETS, "unreleased": "", "heading": "## {version} · {date_pt}"}
    text = "# Histórico\n\n## 0.1.0 · 12 de dezembro de 2026\n\n## Atlas interativo\n- Old.\n"
    out = ar.roll_changelog(text, pt, "0.1.1", DAY, [{"number": 4, "title": "fix: y"}])
    assert out.startswith("# Histórico\n\n## 0.1.1 · 13 de dezembro de 2026\n\n### Changed\n- fix: y (#4)\n\n## 0.1.0 ·")
    assert ar.changelog_section(out, pt, "0.1.1").strip() == "### Changed\n- fix: y (#4)"


def test_date_fields():
    assert ar.date_fields(DAY) == {"date": "2026-12-13", "date_de": "13.12.2026", "date_pt": "13 de dezembro de 2026"}


def test_pattern_does_not_touch_longer_versions(tmp_path: Path):
    (tmp_path / "v.txt").write_text('__version__ = "1.1.1"\nsee v1.1.10\n', encoding="utf-8")
    cfg = {"version_file": {"path": "v.txt", "pattern": '__version__ = "{version}"'},
           "files": [{"path": "v.txt", "pattern": "see v{version}"}]}
    with pytest.raises(SystemExit):  # "see v1.1.1" must not match "see v1.1.10"
        ar.apply_version(cfg, tmp_path, "1.1.1", "1.1.2", DAY)


# ---------------------------------------------------------------- this repository's config
def test_this_repository_config_bumps_every_field(tmp_path: Path):
    cfg = ar.load_config(REPO_ROOT)
    paths = {cfg["version_file"]["path"], *(f["path"] for f in cfg["files"]), cfg["changelog"]["path"]}
    for rel in paths:
        (tmp_path / rel).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO_ROOT / rel, tmp_path / rel)
    old = ar.read_version(cfg, REPO_ROOT)
    new = ar.next_version(old, "patch")
    ar.apply_version(cfg, tmp_path, old, new, DAY)  # raises if any configured pattern is missing
    assert ar.read_version(cfg, tmp_path) == new
    cl = cfg["changelog"]
    text = (tmp_path / cl["path"]).read_text(encoding="utf-8")
    rolled = ar.roll_changelog(text, cl, new, DAY, [{"number": 1, "title": "x"}])
    assert ar.changelog_section(rolled, cl, new)


def test_this_repository_workflows_support_the_release():
    cfg = ar.load_config(REPO_ROOT)
    workflows = REPO_ROOT / ".github" / "workflows"
    assert (workflows / "auto-release.yml").is_file()
    names = [p["workflow"] for p in cfg["publish"]]
    assert cfg["check_workflows"], "check_workflows must list the workflows that report the required checks"
    for name in names:
        assert "workflow_dispatch:" in (workflows / name).read_text(encoding="utf-8"), f"{name} needs workflow_dispatch"
    guarded = [p.name for p in workflows.glob("*.yml") if "auto_release.py guard" in p.read_text(encoding="utf-8")]
    assert guarded, "a required CI job must run `python tools/auto_release.py guard`"
    assert set(guarded) <= set(cfg["check_workflows"]), "the guard must run in a required check workflow"


def test_release_workflow_opens_with_release_token_and_merges_with_github_token():
    text = (REPO_ROOT / ".github" / "workflows" / "auto-release.yml").read_text(encoding="utf-8")
    # Opened with the owner's token so GitHub runs the release pull request's checks.
    assert text.count("GH_TOKEN: ${{ secrets.RELEASE_TOKEN || github.token }}") == 2
    # Merged with GITHUB_TOKEN so the merge starts no second release run; Publish starts the rest.
    assert 'GH_TOKEN="$MERGE_TOKEN" gh pr merge' in text and "MERGE_TOKEN: ${{ github.token }}" in text
    assert "gh workflow run \"$wf\" --ref \"$TAG\"" in text


def _event(ref="release/v1.2.4", title="release: v1.2.4", fork=False):
    repo = {"full_name": "owner/repo"}
    head_repo = {"full_name": "someone/repo"} if fork else repo
    return {"pull_request": {"title": title, "head": {"ref": ref, "repo": head_repo}, "base": {"repo": repo}}}


@pytest.mark.parametrize(
    ("event", "base", "head", "allowed"),
    [
        (_event(), "1.2.3", "1.2.4", True),
        (_event(ref="release/v1.3.0", title="release: v1.3.0"), "1.2.9", "1.3.0", True),
        (_event(ref="feature/x"), "1.2.3", "1.2.4", False),
        (_event(title="feat: bump"), "1.2.3", "1.2.4", False),
        (_event(ref="release/v1.2.5", title="release: v1.2.5"), "1.2.3", "1.2.4", False),
        (_event(ref="release/v1.2.2", title="release: v1.2.2"), "1.2.3", "1.2.2", False),
        (_event(fork=True), "1.2.3", "1.2.4", False),
        ({}, "1.2.3", "1.2.4", False),
    ],
)
def test_guard_lets_only_the_release_pull_request_through(event, base, head, allowed):
    assert ar.release_pr_of(event, {"tag_prefix": "v"}, base, head) is allowed
