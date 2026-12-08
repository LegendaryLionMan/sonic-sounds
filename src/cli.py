"""cli.py — Sonic Sounds CLI verb surface.

Usage:
  python -m cli serve --port=8765
  python -m cli status
  python -m cli list albums|sessions|artists
  python -m cli chat --session=<uuid> --message="..."
  python -m cli pause <session-uuid>
  python -m cli resume <session-uuid>
  python -m cli complete <session-uuid>
  python -m cli invoke <action_or_layer> [--album=...] [--prompt=...] [--dry-run]
  python -m cli finalize <album-slug> [--skip-mastering]
  python -m cli doctor
"""
from __future__ import annotations

import argparse
import json
import shutil
import sys
from pathlib import Path

from db import DEFAULT_DB_PATH
from db.albums import list_artists, list_albums
from db.events import create_event
from db.queries import global_status, format_status_4line
from db.sessions import (
    list_sessions,
    pause_session,
    resume_session,
    complete_session,
)


def cmd_serve(args) -> int:
    """Start the Quart ASGI daemon."""
    from build.serve import main as serve_main
    sys.argv = ["build.serve", f"--port={args.port}", f"--host={args.host}"]
    return serve_main()


def cmd_status(args) -> int:
    """Print the 4-line status summary."""
    status = global_status(args.db)
    print(format_status_4line(status))
    return 0


def cmd_list(args) -> int:
    """List albums, sessions, or artists."""
    if args.what == "albums":
        rows = list_albums(db_path=args.db)
        if not rows:
            print("(no albums)")
            return 0
        print(f"{'ID':<30} {'TITLE':<40} {'STATUS':<10} {'CREATED'}")
        for r in rows:
            print(f"{r['id']:<30} {r['title']:<40} {r['status']:<10} {r['created_at']}")
    elif args.what == "sessions":
        rows = list_sessions(album_id=args.album, db_path=args.db)
        if not rows:
            print("(no sessions)")
            return 0
        print(f"{'ID':<40} {'ALBUM':<30} {'STATUS':<10} {'LAST ACTIVITY'}")
        for r in rows:
            print(f"{r['id']:<40} {r['album_id']:<30} {r['status']:<10} {r['last_activity_at']}")
    elif args.what == "artists":
        rows = list_artists(db_path=args.db)
        if not rows:
            print("(no artists)")
            return 0
        print(f"{'ID':<30} {'NAME':<40}")
        for r in rows:
            print(f"{r['id']:<30} {r['name']:<40}")
    return 0


def cmd_chat(args) -> int:
    """Append a user message to events."""
    if not args.session or not args.message:
        print("chat requires --session=<uuid> and --message=...", file=sys.stderr)
        return 1
    e = create_event(args.session, "user", "chat", args.message, db_path=args.db)
    print(f"event_id: {e['id']}")
    return 0


def cmd_pause(args) -> int:
    """Pause a session."""
    if not args.target:
        print("pause requires a session uuid", file=sys.stderr)
        return 1
    s = pause_session(args.target, db_path=args.db)
    if s is None:
        print(f"pause failed: session {args.target} not found or invalid state", file=sys.stderr)
        return 1
    print(f"paused: {s['id']} status={s['status']}")
    return 0


def cmd_resume(args) -> int:
    """Resume a session."""
    if not args.target:
        print("resume requires a session uuid", file=sys.stderr)
        return 1
    s = resume_session(args.target, db_path=args.db)
    if s is None:
        print(f"resume failed: session {args.target} not found, paused, or max-3 active exceeded", file=sys.stderr)
        return 1
    print(f"resumed: {s['id']} status={s['status']}")
    return 0


def cmd_complete(args) -> int:
    """Complete a session."""
    if not args.target:
        print("complete requires a session uuid", file=sys.stderr)
        return 1
    s = complete_session(args.target, db_path=args.db)
    if s is None:
        print(f"complete failed: session {args.target} not found or already done", file=sys.stderr)
        return 1
    print(f"completed: {s['id']} status={s['status']}")
    return 0


def cmd_invoke(args) -> int:
    """Invoke a pipeline layer or direct mmx multimodal action."""
    if not args.action:
        print("invoke requires <action>", file=sys.stderr)
        return 1

    from build import invoke as build_invoke
    from db.pipeline import get_layer
    from sonic_sounds.paths import ALBUMS_DIR

    action = args.action
    layer_id = "manual"
    try:
        layer = get_layer(action)
        layer_id = layer["id"]
        action = layer.get("mmx_action")
    except KeyError:
        pass

    if getattr(args, "dry_run", False):
        print(json.dumps({
            "dry_run": True,
            "album": args.album,
            "layer_id": layer_id,
            "action": action,
            "model": args.model,
            "prompt": args.prompt,
        }, indent=2))
        return 0

    kwargs = {
        "prompt": args.prompt or "",
        "model": args.model,
        "retry_on_transport_error": False,
    }
    if args.audio_file:
        kwargs["audio_file"] = args.audio_file
    if args.image_path:
        kwargs["image_path"] = args.image_path
    if args.voice:
        kwargs["voice"] = args.voice

    res = build_invoke.invoke(
        action=action,
        album_id=args.album,
        layer_id=layer_id,
        output_base=ALBUMS_DIR,
        **kwargs,
    )
    print(json.dumps({
        "ok": res.ok,
        "action": res.action,
        "model": res.model,
        "exit_code": res.exit_code,
        "output_path": res.output_path,
        "stderr": res.stderr[:300] if res.stderr else "",
    }, indent=2))
    return 0 if res.ok else res.exit_code or 1


def cmd_finalize(args) -> int:
    """Finalize an album (mastering, ID3 tags, loudness report, status=done)."""
    if not args.target:
        print("finalize requires <album-slug>", file=sys.stderr)
        return 1
    from scripts.finalize_album import run_finalize
    from sonic_sounds.paths import PROJ_ROOT

    try:
        result = run_finalize(
            args.target,
            skip_mastering=getattr(args, "skip_mastering", False),
            apply_id3=not getattr(args, "no_id3", False),
            base_dir=PROJ_ROOT,
            db_path=args.db,
        )
        print(json.dumps(result, indent=2))
        return 0 if result.get("ok") else 1
    except FileNotFoundError as exc:
        print(f"finalize failed: {exc}", file=sys.stderr)
        return 1


def cmd_migrate(args) -> int:
    """Run SQLite schema migrations."""
    from db.migrations import run_migrations
    res = run_migrations(args.db)
    print(json.dumps(res, indent=2))
    return 0 if not res.get("errors") else 1


def cmd_doctor(args) -> int:
    """Check Python, SQLite, ffmpeg/ffprobe, and MiniMax mmx health."""
    from sonic_sounds import __version__
    from sonic_sounds.mmx import mmx_doctor

    mmx_info = mmx_doctor()
    db_info = {}
    try:
        db_info = global_status(args.db)
        db_ok = True
    except Exception as exc:
        db_ok = False
        db_info = {"error": str(exc)}

    report = {
        "sonic_sounds_version": __version__,
        "python": sys.version.split()[0],
        "db_path": str(args.db),
        "db_ok": db_ok,
        "db_counts": db_info,
        "ffmpeg": shutil.which("ffmpeg"),
        "ffprobe": shutil.which("ffprobe"),
        "mmx": mmx_info,
    }
    print(json.dumps(report, indent=2))
    return 0 if (mmx_info.get("installed") and db_ok) else 1


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Sonic Sounds CLI",
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--db",
        type=Path,
        default=DEFAULT_DB_PATH,
        help=f"Path to db (default: {DEFAULT_DB_PATH})",
    )

    subparsers = parser.add_subparsers(dest="command", help="command")

    p_serve = subparsers.add_parser("serve", help="start the daemon")
    p_serve.add_argument("--port", type=int, default=8765)
    p_serve.add_argument("--host", default="127.0.0.1")
    p_serve.set_defaults(func=cmd_serve)

    p_status = subparsers.add_parser("status", help="4-line status summary")
    p_status.set_defaults(func=cmd_status)

    p_list = subparsers.add_parser("list", help="list albums/sessions/artists")
    p_list.add_argument("what", choices=["albums", "sessions", "artists"])
    p_list.add_argument("--album", help="filter sessions by album")
    p_list.set_defaults(func=cmd_list)

    p_chat = subparsers.add_parser("chat", help="append user message to events")
    p_chat.add_argument("--session", help="session uuid")
    p_chat.add_argument("--message", help="message text")
    p_chat.set_defaults(func=cmd_chat)

    p_pause = subparsers.add_parser("pause", help="pause a session")
    p_pause.add_argument("target", nargs="?", help="session uuid")
    p_pause.set_defaults(func=cmd_pause)

    p_resume = subparsers.add_parser("resume", help="resume a session")
    p_resume.add_argument("target", nargs="?", help="session uuid")
    p_resume.set_defaults(func=cmd_resume)

    p_complete = subparsers.add_parser("complete", help="complete a session")
    p_complete.add_argument("target", nargs="?", help="session uuid")
    p_complete.set_defaults(func=cmd_complete)

    p_invoke = subparsers.add_parser("invoke", help="invoke a pipeline layer or mmx action")
    p_invoke.add_argument("action", nargs="?", help="layer id or mmx action")
    p_invoke.add_argument("--album", default="half-light-hours")
    p_invoke.add_argument("--prompt", default="")
    p_invoke.add_argument("--model", default=None)
    p_invoke.add_argument("--voice", default=None)
    p_invoke.add_argument("--audio-file", default=None)
    p_invoke.add_argument("--image-path", default=None)
    p_invoke.add_argument("--dry-run", action="store_true")
    p_invoke.set_defaults(func=cmd_invoke)

    p_finalize = subparsers.add_parser("finalize", help="finalize an album")
    p_finalize.add_argument("target", nargs="?", help="album slug")
    p_finalize.add_argument("--skip-mastering", action="store_true")
    p_finalize.add_argument("--no-id3", action="store_true")
    p_finalize.set_defaults(func=cmd_finalize)

    p_migrate = subparsers.add_parser("migrate", help="run SQLite migrations")
    p_migrate.set_defaults(func=cmd_migrate)

    p_doctor = subparsers.add_parser("doctor", help="verify Python, DB, ffmpeg, and mmx 1.0.31+")
    p_doctor.set_defaults(func=cmd_doctor)

    args = parser.parse_args()
    if not args.command:
        parser.print_help()
        return 0
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
