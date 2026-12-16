---
name: security-and-deps
description: >-
  Run the blocking release Security Gate (credentials check, .gitignore completeness &
  tracked-ignored verification, static checks, workflow hardening, and CycloneDX SBOM),
  manage time-boxed .security-ignore.json waivers, inspect dependency health & licenses,
  and toggle opt-in dependency PRs.
---

# Security Gate, Credentials/.gitignore Audit & Opt-In Dependencies

## 1. Local & Release Security Gate (`tools/security_gate.py`)

Run before every commit and automatically as a **blocking job** in `.github/workflows/release.yml` (via `security-scan.yml`) before every GitHub Release:

```powershell
# Offline PR/pre-commit check (credentials + .gitignore + static + workflows)
python tools/security_gate.py --profile webapp --offline --fail-on high

# Full report + CycloneDX 1.5 SBOM export (clean .tmp/ before commit)
python tools/security_gate.py --profile webapp --fail-on high --out .tmp/SECURITY-REPORT.md --sbom-out .tmp/sbom.cdx.json
```

What blocks at `high` / `critical` on every release:
1. **Credentials Check**: forbids `.env`, `.env.*` (except `.env.example`/`.sample`/`.template`), `*.pem`, `*.key`, `*.p12`, `*.pfx`, `credentials*.json`, `*service-account*.json`, `secrets.*`, `.pypirc`, `.npmrc`, `id_rsa*`, `id_ed25519*`, private-key blocks, credentialed URIs, hardcoded secret/token literals, and `gitleaks` hits.
2. **`.gitignore` Completeness & Tracked-Ignored Verification**: checks that `.gitignore` ignores all mandatory secret/credential patterns (`high`) and build/runtime patterns (`medium`), and checks `git ls-files -i -c --exclude-standard` for tracked files matching `.gitignore`.
3. **Vulnerability & Static Checks**: `pip-audit`, `npm audit`, `bandit`, zero-`0.0.0.0` bind / `eval` / `exec` / `shell=True`, external assets in offline `dist/*.html`, and GitHub Actions script-injection / missing `permissions:` / `zizmor`.

### Time-Boxed Waivers (`.security-ignore.json`)

Never silence a real credential or vulnerability. For rare reviewed exceptions (non-credential):
```json
[
  {
    "id": "workflows.missing_permissions:.github/workflows/example.yml",
    "reason": "Reviewed upstream workflow syntax",
    "expires_at": "2027-03-01"
  }
]
```
Expired waivers automatically raise a blocking `high` (`expired_security_waiver`) failure.

## 2. Opt-In Dependency Checks (`tools/deps_check.py`)

Automated dependency PRs are **OFF by default** (`"auto_pr": false` in `tools/deps-policy.json` and `open-pull-requests-limit: 0` in `.github/dependabot.yml`) so dormant projects stay noise-free.

- Inspect offline: `python tools/deps_check.py --profile webapp --offline --markdown`
- Inspect live PyPI / license / cooldown status: `python tools/deps_check.py --profile webapp --markdown`
- Enable automated safe non-major PRs per project (any one of):
  1. Set `"auto_pr": true` in `tools/deps-policy.json`
  2. Set repo variable `DEPS_AUTO_PR=true` (`gh variable set DEPS_AUTO_PR --body true`)
  3. Trigger **Actions -> Dependency Check -> Run workflow -> `open_pr: true`**

## 3. GitHub Security Features Sync

```powershell
python tools/boilerplate_upgrade.py security-sync --repo OWNER/NAME
python tools/boilerplate_upgrade.py security-sync --all-fleet
```
Enables Dependabot vulnerability alerts, automated security fixes, secret scanning, push protection, and CodeQL default setup.
