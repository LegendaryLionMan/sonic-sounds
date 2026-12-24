---
name: security-and-deps
description: >-
  Run the blocking release Security Gate (credentials, .gitignore, static checks,
  workflows and CycloneDX SBOM),
  manage time-boxed .security-ignore.json waivers, inspect dependency health & licenses,
  and toggle opt-in dependency PRs.
---

# Security Gate, Credentials/.gitignore Audit & Opt-In Dependencies

## 1. Security gate

This command makes the checks that need no network. Run it before a commit:

```bash
cargo run -p sonic-tools -- security --offline --fail-on high
```

This one also uses `cargo-audit`, `gitleaks` and `zizmor`, and writes the report and the list of parts (CycloneDX):

```bash
cargo run -p sonic-tools -- security --fail-on high --out .tmp/SECURITY-REPORT.md --sbom-out .tmp/sbom.cdx.json
```

`security-scan.yml` runs the full gate each week, and `release.yml` runs it before it publishes. These findings stop a release:

1. **Secrets**: key files, `.env` files, private keys, addresses with a password, tokens in the code and `gitleaks` findings.
2. **Ignored files**: a missing pattern in `.gitignore`, or a file under version control that `.gitignore` excludes.
3. **Code and workflows**: known vulnerabilities, listening on `0.0.0.0`, script injection and missing `permissions:` in workflows.

### Exceptions

Never silence a real secret or vulnerability. For a reviewed exception, add an entry with a date to `.security-ignore.json`:

```json
[
  {
    "id": "workflows.missing_permissions:.github/workflows/example.yml",
    "reason": "Reviewed upstream workflow syntax",
    "expires_at": "2027-03-01"
  }
]
```

After the date, the entry itself stops the release.

## 2. Dependencies

This command reports versions, licences and age. Add `--offline` to skip the network:

```bash
cargo run -p sonic-tools -- deps --markdown
```

Automatic pull requests are **off** (`"auto_pr": false` in `tools/deps-policy.json`). To turn them on, do one of these:

- Set `"auto_pr": true` in `tools/deps-policy.json`.
- Set the repository variable `DEPS_AUTO_PR` to `true`.
- Run the *Dependency Check* workflow with `open_pr`.
