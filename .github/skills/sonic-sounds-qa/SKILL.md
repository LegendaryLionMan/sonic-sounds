---
name: sonic-sounds-qa
description: Run unit tests, Playwright E2E suites, QA screenshot capture, CSS audits, and secret scans before releasing Sonic Sounds.
---

# Sonic Sounds QA & Release Checklist

1. **Unit & HTTP Integration**: `python -m pytest tests/ -q` (includes `tests/test_storage_and_workspace.py`; must pass with 0 failures).
2. **Full 5-Suite E2E + Playwright**: `python e2e/run_all.py` (must print `OVERALL: PASS`).
3. **Deterministic Visual QA**: `python tools/qa_capture.py` (captures `workspace.html` Studio/Create/Vault + Library + Themes into `qa_screenshots/*.png` and regenerates `docs/studio-elements-map.png` with zero console/page errors).
4. **Hygiene & Security**:
   - `python tools/security_audit.py` (0 secrets, exit 0)
   - `python scripts/css_audit.py`
   - Verify `CHANGELOG.md` is valid UTF-8 with 0 NUL bytes and `git status` has no stray `.meta/*.db*` or heavy media staged.
