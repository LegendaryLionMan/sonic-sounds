"""build/handlers_albums.py — HTTP handlers for /api/albums/* (Day 4).

Per PLAN-2026-08-09-v3.4 §Day 4:
- Albums CRUD endpoints, all async, all DB calls via asyncio.to_thread
- State transitions: create, update, archive, plus drilldowns (tracks,
  assets, sessions per album)

Endpoints registered:
  GET    /api/albums                — list (optional ?status=)
  POST   /api/albums                — create (201 on success, 400 on bad input)
  GET    /api/albums/<id>           — get one (404 if missing)
  PATCH  /api/albums/<id>           — partial update (404 if missing)
  POST   /api/albums/<id>/archive   — soft-delete (status='archived')
  GET    /api/albums/<id>/tracks    — list tracks for album
  GET    /api/albums/<id>/assets    — list assets (optional ?kind=)
  GET    /api/albums/<id>/sessions  — list sessions for album

Pattern (from Day 3 build/serve.py):
- All handlers async def
- All sync DB calls inside async handlers use asyncio.to_thread
- Validation errors → 400, missing row → 404, integrity conflicts → 409
- After each request the per-thread DB connection is closed via a
  finally block in _run(). This prevents the "database is locked" failure
  mode where a thread pool worker reuses a connection with a stale WAL
  write lock from a previous (failed) request.
"""
import asyncio
import logging
from typing import Any

from quart import Blueprint, request, jsonify

from db import albums as db_albums

_log = logging.getLogger("sonic_sounds.handlers.albums")


# Import db.connection lazily inside each function so per-test tempdb
# isolation (which re-imports db.* modules) is honored. Top-level
# `from db import ...` would freeze on the first import's function
# objects whose __globals__ reference the wrong module instance.
#
# Note: db_albums is imported at top because db.albums's CRUD functions
# don't depend on the live db path the way db.connection does — they
# all take an explicit db_path argument. So caching the module reference
# here is safe.


# Quart Blueprint lets us register a set of routes with one call.
# url_prefix is set at register time so tests can mount on a sub-path.
albums_bp = Blueprint("albums", __name__)


async def _run(fn, *args, **kwargs):
    """Offload a sync db call to a thread, with full open/close per call.

    Why not use the per-thread connection cache: in async tests under
    Quart, requests land on whichever worker thread the executor picks,
    and the per-thread cache means later requests on the same worker
    might inherit stale state from a request that hit an exception. The
    diagnostic case was: open_session fired max-3 guard on the first
    attempt of test_open_session_409_max_active because the cache held
    a snapshot from a previous test's `count_active_sessions` call.

    Opening a fresh connection per call costs ~1ms but eliminates the
    cross-test state leak.
    """
    from db import connection as db_conn
    def _wrapped():
        try:
            db_conn.close_db()  # Clear any cached conn from this thread
            return fn(*args, **kwargs)
        finally:
            db_conn.close_db()
    return await asyncio.to_thread(_wrapped)


def _required_fields(payload: dict, fields: list[str]) -> tuple[bool, str]:
    """Return (ok, missing_field_or_empty)."""
    for f in fields:
        if not payload.get(f):
            return False, f
    return True, ""


# ============================================================
# List + create
# ============================================================

@albums_bp.route("/api/albums", methods=["GET"])
async def list_albums():
    """List albums, optionally filtered by status.

    Each row is decorated with track_count (number of tracks in the
    album) so the library.js cassette wall can render "N tracks" in
    one round-trip. Backward-compatible — the row still has all the
    album-level fields.
    """
    status = request.args.get("status")
    rows = await _run(db_albums.list_albums, status=status)
    # Decorate with track_count from db.albums.list_tracks_count
    for r in rows:
        try:
            count = await _run(db_albums.list_tracks_count, r["id"])
        except Exception:
            count = None
        r["track_count"] = count
    return jsonify(rows)


@albums_bp.route("/api/albums", methods=["POST"])
async def create_album():
    payload: Any = await request.get_json(silent=True) or {}
    ok, missing = _required_fields(payload, ["id", "title", "primary_artist_id"])
    if not ok:
        return jsonify({"error": f"missing required field: {missing}"}), 400

    try:
        row = await _run(
            db_albums.create_album,
            payload["id"],
            payload["title"],
            payload["primary_artist_id"],
            status=payload.get("status", "active"),
            release_date=payload.get("release_date"),
            runtime_min=payload.get("runtime_min"),
            cover_path=payload.get("cover_path"),
            cassette_sticker_path=payload.get("cassette_sticker_path"),
            isrc=payload.get("isrc"),
            m09_sonic_dna=payload.get("m09_sonic_dna"),
        )
    except Exception as e:
        return jsonify({"error": str(e)}), 409
    return jsonify(row), 201


# ============================================================
# Single-album operations
# ============================================================

@albums_bp.route("/api/albums/<album_id>", methods=["GET"])
async def get_album(album_id: str):
    row = await _run(db_albums.get_album, album_id)
    if not row:
        return jsonify({"error": "album not found"}), 404
    return jsonify(row)


@albums_bp.route("/api/albums/<album_id>", methods=["PATCH"])
async def update_album(album_id: str):
    payload: Any = await request.get_json(silent=True) or {}

    # Reject fields that PATCH shouldn't touch (id, created_at, etc).
    ALLOWED = {
        "title", "primary_artist_id", "status", "release_date",
        "runtime_min", "cover_path", "cassette_sticker_path",
        "isrc", "m09_sonic_dna",
    }
    clean = {k: v for k, v in payload.items() if k in ALLOWED}

    row = await _run(db_albums.update_album, album_id, **clean)
    if not row:
        return jsonify({"error": "album not found"}), 404
    return jsonify(row)


@albums_bp.route("/api/albums/<album_id>/archive", methods=["POST"])
async def archive_album(album_id: str):
    """Soft-delete: status → 'archived'. Returns 200 with the row, 404 if missing.

    Note: this calls db.albums.archive_album which delegates to update_album
    with status='archived'. Hard delete is intentionally not exposed via HTTP —
    use the CLI or the db layer directly.
    """
    row = await _run(db_albums.archive_album, album_id)
    if not row:
        return jsonify({"error": "album not found"}), 404
    return jsonify(row)


# ============================================================
# Day 11: finalize + reopen
# ============================================================

@albums_bp.route("/api/albums/<album_id>/finalize", methods=["POST"])
async def finalize_album_endpoint(album_id: str):
    """Day 11: finalize an album.

    Delegates to scripts.finalize_album.run_finalize(). Body params:
      target_lufs (default -14 = Spotify) — target integrated loudness
      true_peak_dbtp (default -1.0) — true-peak ceiling
      skip_mastering (default false) — skip ffmpeg loudnorm (dry-run)
      apply_id3 (default true) — write ID3 tags via mutagen

    Returns:
      200 {ok, lufs_measured, true_peak, mastered_files, id3_applied, album_status}
      404 if the album doesn't exist
      500 with error if mastering fails (album_status may still flip
      to 'done' if the album row write succeeded).
    """
    from scripts.finalize_album import run_finalize
    payload = await request.get_json(silent=True) or {}
    try:
        result = await _run(
            run_finalize, album_id,
            target_lufs=float(payload.get("target_lufs", -14.0)),
            true_peak_dbtp=float(payload.get("true_peak_dbtp", -1.0)),
            skip_mastering=bool(payload.get("skip_mastering", False)),
            apply_id3=bool(payload.get("apply_id3", True)),
        )
        status_code = 200 if result.get("ok") else 500
        return jsonify(result), status_code
    except FileNotFoundError as e:
        return jsonify({"error": str(e), "ok": False}), 404
    except Exception as e:
        _log.exception(f"finalize failed for {album_id}")
        return jsonify({"error": f"{type(e).__name__}: {e}", "ok": False}), 500


@albums_bp.route("/api/albums/<album_id>/reopen", methods=["POST"])
async def reopen_album_endpoint(album_id: str):
    """Day 11: reopen a finalized album (status 'done' → 'active').

    Flips the album status back to 'active' so the studio can resume
    work on it. Does NOT undo mastering (mastered files stay in _master/).
    """
    row = await _run(db_albums.get_album, album_id)
    if not row:
        return jsonify({"error": "album not found"}), 404
    if row.get("status") not in ("done", "archived"):
        return jsonify({
            "error": f"album is in status {row['status']!r}; reopen only applies to done or archived",
            "current_status": row["status"],
        }), 409
    updated = await _run(db_albums.update_album, album_id, status="active")
    return jsonify(updated), 200


# ============================================================
# Drilldowns
# ============================================================

@albums_bp.route("/api/albums/<album_id>/tracks", methods=["GET"])
async def list_album_tracks(album_id: str):
    rows = await _run(db_albums.list_tracks, album_id)
    return jsonify(rows)


@albums_bp.route("/api/albums/<album_id>/assets", methods=["GET"])
async def list_album_assets(album_id: str):
    kind = request.args.get("kind")
    rows = await _run(db_albums.list_assets, album_id, kind=kind)
    return jsonify(rows)


@albums_bp.route("/api/albums/<album_id>/sessions", methods=["GET"])
async def list_album_sessions(album_id: str):
    # Lazy import to avoid circular dep with sessions handler.
    from db import sessions as db_sessions
    rows = await _run(db_sessions.list_sessions, album_id=album_id)
    return jsonify(rows)


# ============================================================
# Quick Create & Canonical Album Storage Vault (v0.4.0)
# ============================================================

@albums_bp.route("/api/albums/quick-create", methods=["POST"])
async def quick_create_album():
    """Single-step album creation: Artist + Album + Brief + Tracks + 12-folder Vault."""
    from sonic_sounds.storage import AlbumWorkspace, slugify_segment

    payload: dict[str, Any] = await request.get_json(silent=True) or {}
    title = (payload.get("title") or "").strip()
    if not title:
        return jsonify({"error": "missing required field: title"}), 400

    requested_id = (payload.get("id") or "").strip()
    artist_name = (payload.get("artist") or "Maren Sol").strip() or "Maren Sol"
    sonic_dna = (payload.get("sonic_dna") or payload.get("m09_sonic_dna") or "").strip() or None
    prompt_text = (payload.get("prompt") or "").strip()
    vibe_text = (payload.get("vibe") or "").strip()
    bpm = payload.get("bpm")
    raw_tracks = payload.get("tracks") or []
    do_scaffold = payload.get("scaffold", True) is not False
    do_open_session = payload.get("open_session", True) is not False

    def _create_all():
        from db import album_briefs as db_briefs
        from db import albums as _db_albums
        from db import sessions as db_sessions

        if requested_id:
            if "/" in requested_id or "\\" in requested_id or ".." in requested_id:
                return {"_error": ("invalid album id", 400)}
            if _db_albums.get_album(requested_id) is not None:
                return {"_error": (f"album already exists: {requested_id}", 409)}
            album_id = requested_id
        else:
            base_slug = slugify_segment(title)
            album_id = base_slug
            suffix = 2
            while _db_albums.get_album(album_id) is not None:
                album_id = f"{base_slug}-{suffix}"
                suffix += 1

        artist_id = (payload.get("artist_id") or "").strip() or slugify_segment(artist_name)
        artist = _db_albums.get_artist(artist_id)
        if artist is None:
            artist = _db_albums.create_artist(
                artist_id,
                artist_name,
                persona=vibe_text or sonic_dna or "AI-assisted studio artist",
                is_fictional=True,
            )

        album = _db_albums.create_album(
            album_id,
            title,
            artist["id"],
            status="active",
            m09_sonic_dna=sonic_dna,
        )

        created_tracks = []
        if isinstance(raw_tracks, list):
            for idx, item in enumerate(raw_tracks, start=1):
                if isinstance(item, str):
                    t_title = item.strip()
                    t_mood = vibe_text or None
                    t_dur = None
                elif isinstance(item, dict):
                    t_title = (item.get("title") or "").strip()
                    t_mood = (item.get("mood") or vibe_text or "").strip() or None
                    t_dur = item.get("duration_sec")
                else:
                    continue
                if not t_title:
                    continue
                created_tracks.append(
                    _db_albums.create_track(
                        album_id,
                        idx,
                        t_title,
                        mood=t_mood,
                        duration_sec=t_dur,
                    )
                )

        brief_payload = {
            "questions": {
                "M01_concept": prompt_text or vibe_text or title,
                "M03_genre": sonic_dna or "",
                "M08_artist": artist_name,
                "M09_sonicDNA": sonic_dna or "",
            },
            "sonic_dna": {
                "raw": sonic_dna or "",
                "vibe": vibe_text,
                "bpm": bpm,
            },
        }
        db_briefs.upsert_brief(
            album_id,
            brief_payload,
            sonic_dna=brief_payload["sonic_dna"],
        )

        workspace_info = None
        if do_scaffold:
            workspace_info = AlbumWorkspace(album_id).scaffold(
                title=title,
                artist=artist_name,
                sonic_dna=sonic_dna,
            )

        session = None
        session_note = None
        if do_open_session:
            try:
                session = db_sessions.open_session(album_id)
                if session is None:
                    session_note = "Max active sessions limit reached; open manually after pausing another session."
            except Exception as exc:
                session_note = str(exc)

        return {
            "album": album,
            "artist": artist,
            "tracks": created_tracks,
            "session": session,
            "session_note": session_note,
            "workspace": workspace_info,
        }

    result = await _run(_create_all)
    if "_error" in result:
        msg, code = result["_error"]
        return jsonify({"error": msg}), code
    return jsonify(result), 201


@albums_bp.route("/api/albums/<album_id>/storage", methods=["GET"])
async def get_album_storage(album_id: str):
    """Return canonical 12-folder Maren Sol storage inventory for an album."""
    from sonic_sounds.storage import AlbumWorkspace

    album = await _run(db_albums.get_album, album_id)
    if album is None:
        return jsonify({"error": f"album not found: {album_id}"}), 404
    try:
        inv = await asyncio.to_thread(lambda: AlbumWorkspace(album_id).inventory())
    except ValueError as exc:
        return jsonify({"error": str(exc)}), 400
    return jsonify(inv)


@albums_bp.route("/api/albums/<album_id>/scaffold", methods=["POST"])
async def scaffold_album_storage(album_id: str):
    """Ensure the canonical 12-folder Maren Sol layout exists on disk for an album."""
    from sonic_sounds.storage import AlbumWorkspace

    album = await _run(db_albums.get_album, album_id)
    if album is None:
        return jsonify({"error": f"album not found: {album_id}"}), 404
    artist = await _run(db_albums.get_artist, album["primary_artist_id"])
    artist_name = artist["name"] if artist else None
    try:
        res = await asyncio.to_thread(
            lambda: AlbumWorkspace(album_id).scaffold(
                title=album["title"],
                artist=artist_name,
                sonic_dna=album.get("m09_sonic_dna"),
            )
        )
    except ValueError as exc:
        return jsonify({"error": str(exc)}), 400
    return jsonify(res)


@albums_bp.route("/api/albums/<album_id>/storage/file", methods=["GET"])
async def get_album_storage_file(album_id: str):
    """Stream or preview a file inside an album's canonical storage safely."""
    import mimetypes
    from quart import send_file
    from sonic_sounds.storage import AlbumWorkspace

    rel = (request.args.get("path") or "").strip()
    if not rel:
        return jsonify({"error": "missing required query param: path"}), 400

    album = await _run(db_albums.get_album, album_id)
    if album is None:
        return jsonify({"error": f"album not found: {album_id}"}), 404

    try:
        ws = AlbumWorkspace(album_id)
        resolved = await asyncio.to_thread(ws.resolve_file, rel)
    except ValueError as exc:
        return jsonify({"error": str(exc)}), 403

    if resolved is None:
        return jsonify({"error": f"file not found: {rel}"}), 404

    as_attachment = request.args.get("download") in ("1", "true", "yes")
    ext = resolved.suffix.lower()
    mime, _ = mimetypes.guess_type(str(resolved))
    if ext in (".md", ".lrc", ".txt"):
        mime = "text/plain; charset=utf-8"
    return await send_file(
        str(resolved),
        mimetype=mime or "application/octet-stream",
        as_attachment=as_attachment,
        attachment_filename=resolved.name if as_attachment else None,
    )


@albums_bp.route("/api/tracks/<track_id>/lyrics", methods=["GET"])
async def get_track_lyrics(track_id: str):
    """Return Markdown lyrics and synced LRC text for a track."""
    from sonic_sounds.storage import AlbumWorkspace

    track = await _run(db_albums.get_track, track_id)
    if track is None:
        return jsonify({"error": f"track not found: {track_id}"}), 404

    data = await asyncio.to_thread(
        lambda: AlbumWorkspace(track["album_id"]).read_track_lyrics(track)
    )
    return jsonify(data)


@albums_bp.route("/api/tracks/<track_id>/lyrics", methods=["PUT"])
async def put_track_lyrics(track_id: str):
    """Save Markdown lyrics and/or LRC timings for a track into its canonical vault."""
    from sonic_sounds.storage import AlbumWorkspace

    track = await _run(db_albums.get_track, track_id)
    if track is None:
        return jsonify({"error": f"track not found: {track_id}"}), 404

    payload: dict[str, Any] = await request.get_json(silent=True) or {}
    md = payload.get("markdown")
    lrc = payload.get("lrc")
    if md is None and lrc is None:
        return jsonify({"error": "provide markdown and/or lrc"}), 400
    if md is not None and not isinstance(md, str):
        return jsonify({"error": "markdown must be a string"}), 400
    if lrc is not None and not isinstance(lrc, str):
        return jsonify({"error": "lrc must be a string"}), 400

    updated = await _run(
        lambda: AlbumWorkspace(track["album_id"]).write_track_lyrics(
            track,
            markdown=md,
            lrc=lrc,
        )
    )
    return jsonify(updated)
