# Security Policy

## Reporting a Vulnerability

If you discover a security issue in Sonic Sounds, please contact **the maintainer directly** rather than filing a public GitHub issue. Use the maintainer contact details in `git log` for the latest committer.

We aim to acknowledge security reports within 48 hours and provide a remediation plan within 7 days.

## Threat Model

Sonic Sounds is a **local-first, single-user desktop application**. The threat model is correspondingly narrow:

| In scope | Out of scope |
|---|---|
| Local SQLite database corruption (handled by WAL mode + sweepers) | Cloud account compromise (local-first, no hosted backend) |
| Daemon binding strictly to `127.0.0.1` (never `0.0.0.0`) | Multi-user authentication (single local user per install) |
| Paths that try to leave the served folders (`/site/*`, `/assets/*`, album files) | Multi-tenant session hijacking |
| Requests from other websites open in the same browser (`Host` and `Origin` checks) | Programs already running under your user |
| API key / secret leakage via git history or `/api/mmx/status` | Production internet-facing server deployment |

## Secret-Handling Rules

1. **Never commit secrets.** API keys, tokens, passwords, and private keys must never appear in commits, tests, or documentation.
2. **Use environment variables or user-local CLI config.** Credentials for `mmx` live in user-local `~/.mmx/config.json` (outside the repository), and `/api/mmx/status` masks key previews.
3. **Sensitive defaults are explicit.** Never silently fall back to hardcoded credentials.
4. **`.gitignore` exclusions:** `.env`, `.env.local`, `*.key`, `*.pem`, `.meta/*.db*`, and `.meta/daemon.*` are excluded from version control.

## Automated Verification

This command looks for secrets, ignored files under version control and unsafe patterns:

```bash
cargo run -p sonic-tools -- security --offline --fail-on high
```

Without `--offline` it also uses `cargo-audit`, `gitleaks` and `zizmor`. The *security scan* workflow runs all of them each week and before each release.

## Dependencies

`Cargo.lock` fixes every version. This command reports versions, licences and age:

```bash
cargo run -p sonic-tools -- deps
```

## Database Encryption

The SQLite database at `.meta/sonic-sounds.db` is **not encrypted at rest** by default because Sonic Sounds is a single-user local workspace. If you require disk encryption, place `.meta/` on an encrypted volume (BitLocker, FileVault, or LUKS).
