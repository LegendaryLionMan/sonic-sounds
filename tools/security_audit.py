"""tools/security_audit.py — Portable secret & credential scanner for Sonic Sounds."""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

SECRET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("API/Token prefix", re.compile(
        r"(?:sk-[A-Za-z0-9_-]{20,}|gho_[A-Za-z0-9_-]{20,}|ghp_[A-Za-z0-9_-]{20,}|"
        r"github_pat_[A-Za-z0-9_-]{20,}|sk-or-[A-Za-z0-9_-]{20,}|"
        r"sk-proj-[A-Za-z0-9_-]{20,}|AIzaSy[A-Za-z0-9_-]{20,}|"
        r"xai-[A-Za-z0-9_-]{20,}|AKIA[A-Z0-9]{16}|ASIA[A-Z0-9]{16})"
    )),
    ("Private Key Header", re.compile(
        r"-----BEGIN (?:RSA|EC|OPENSSH|DSA|PGP) PRIVATE KEY-----"
    )),
    ("Credentialed DB URI", re.compile(
        r"(?:postgres|postgresql|mongodb|redis|mysql)://[^\"'\s]+:[^@\s]+@"
    )),
]

SKIP_EXTENSIONS = {
    ".png", ".jpg", ".jpeg", ".webp", ".gif", ".ico", ".bmp",
    ".mp3", ".wav", ".flac", ".mp4", ".mov", ".webm",
    ".db", ".db-wal", ".db-shm", ".pyc", ".woff", ".woff2",
}


def tracked_files(root: Path) -> list[Path]:
    """Return all git-tracked files, falling back to non-hidden walk."""
    try:
        proc = subprocess.run(
            ["git", "-C", str(root), "ls-files"],
            capture_output=True, text=True, timeout=15, check=True,
        )
        return [root / line for line in proc.stdout.splitlines() if line.strip()]
    except Exception:
        return [
            p for p in root.rglob("*")
            if p.is_file() and ".git" not in p.parts
        ]


def scan_repo(root: Path = ROOT) -> list[dict[str, object]]:
    """Scan repository files for accidental secrets or private keys."""
    findings: list[dict[str, object]] = []
    for path in tracked_files(root):
        if not path.is_file() or path.suffix.lower() in SKIP_EXTENSIONS:
            continue
        # Exclude the scanner's own regex definitions
        if path.resolve() == Path(__file__).resolve():
            continue
        try:
            text = path.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        for lineno, line in enumerate(text.splitlines(), start=1):
            for label, pat in SECRET_PATTERNS:
                if pat.search(line):
                    findings.append({
                        "file": str(path.relative_to(root)),
                        "line": lineno,
                        "kind": label,
                    })
    return findings


def main() -> int:
    parser = argparse.ArgumentParser(description="Sonic Sounds secret & credential audit")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    findings = scan_repo(args.root)
    if findings:
        print(f"FAIL: found {len(findings)} potential secret(s):")
        for f in findings:
            print(f"  {f['file']}:{f['line']} [{f['kind']}]")
        return 1

    print("OK: 0 secrets or private keys found across tracked files.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
