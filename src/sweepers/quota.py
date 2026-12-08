"""sweepers/quota.py — periodic quota snapshot (Day 8).

Calls ``mmx quota show --output json --quiet`` (or MCP if present), normalizes
both modern ``model_remains`` payloads (mmx 1.0.31+) and legacy flat dicts,
and persists snapshots to ``quota_snapshots``.
"""
from __future__ import annotations

import json
import logging
import subprocess
from typing import Optional

from sonic_sounds.mmx import mmx_env, parse_quota_payload, resolve_mmx_cmd

_log = logging.getLogger("sonic_sounds.sweepers.quota")


def _read_quota_via_mcp() -> Optional[dict]:
    """Try MCP mmx_quota_show first if available in the runtime."""
    try:
        from mmx_cli import quota_show  # type: ignore
        return quota_show()
    except Exception as exc:
        _log.debug("MCP mmx_quota_show unavailable: %s", exc)
        return None


def _read_quota_via_cli() -> Optional[dict]:
    """Fallback: run ``mmx quota show --output json --quiet`` and parse stdout."""
    mmx = resolve_mmx_cmd()
    try:
        result = subprocess.run(
            [mmx, "quota", "show", "--output", "json", "--quiet"],
            capture_output=True,
            text=True,
            timeout=15,
            env=mmx_env(),
        )
        if result.returncode != 0:
            _log.warning("mmx quota show rc=%s: %s", result.returncode, result.stderr[:200])
            return None
        return json.loads(result.stdout)
    except Exception as exc:
        _log.debug("mmx quota show via CLI unavailable: %s", exc)
        return None


def read_quota() -> Optional[dict]:
    """Read current quota. Try MCP first, fall back to CLI."""
    return _read_quota_via_mcp() or _read_quota_via_cli()


def _open_db():
    from db.connection import open_db
    return open_db()


def _close_db():
    from db.connection import close_db
    close_db()


def run_sweep() -> dict:
    """Snapshot current quota and persist to quota_snapshots."""
    raw_quota = read_quota()
    if raw_quota is None:
        return {"ok": False, "error": "quota source unavailable (MCP + CLI both failed)"}

    quota = parse_quota_payload(raw_quota)
    general_pct = quota.get("general_pct")
    video_pct = quota.get("video_pct")
    audio_pct = quota.get("audio_pct")
    interval_remains_ms = quota.get("interval_remains_ms") or 0

    try:
        from db import connection as db_conn

        conn = db_conn.open_db()
        try:
            rows = [
                ("general", general_pct),
                ("video", video_pct),
                ("speech", audio_pct),
            ]
            for model_kind, interval_pct in rows:
                if interval_pct is None:
                    continue
                conn.execute(
                    """INSERT INTO quota_snapshots
                           (model_kind, interval_pct, interval_remaining_ms)
                       VALUES (?, ?, ?)""",
                    (model_kind, float(interval_pct), interval_remains_ms),
                )
            conn.commit()
        finally:
            db_conn.close_db()
        _log.info(
            "quota snapshot: general=%s video=%s audio=%s interval_ms=%s",
            general_pct, video_pct, audio_pct, interval_remains_ms,
        )
        return {
            "ok": True,
            "general_pct": general_pct,
            "video_pct": video_pct,
            "audio_pct": audio_pct,
            "interval_remains_ms": interval_remains_ms,
        }
    except Exception as exc:
        _log.exception("quota snapshot insert failed")
        return {"ok": False, "error": f"{type(exc).__name__}: {exc}"}
