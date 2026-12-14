"""build/serve.py — Quart ASGI app (Day 3).

Per PLAN-2026-07-28-v3.4 §Day 3:
- serve.py: singleton lock, signal handlers, startup sequence
- http_router.py: dispatch table for Day 3 endpoints

Day 3 implements 5 endpoints:
  /api/health      GET  subsystem status JSON
  /site/*          GET  static files from site/ directory
  /assets/*        GET  static files from assets/ directory
  /api/audio/<id>  GET  audio with HTTP Range support
  /api/albums      GET  list albums (placeholder for Day 4)
  /api/sessions    GET  list sessions (placeholder for Day 4)

Long-term architecture note (Day 3 audit, 2026-08-09):

The Quart test_client `.get()` is async — sync handlers return a
coroutine that never gets awaited. All handlers must be `async def`.
Sync DB calls inside async handlers use `asyncio.to_thread()` (Python 3.9+)
which offloads the synchronous sqlite3 call to a thread pool. This is the
correct long-term pattern: sqlite3 is sync-only, but Quart is async-only.

The same `create_app()` factory is used in production (hypercorn) and
tests (test_client). This eliminates all subprocess-based test races.
"""
import argparse
import json
import logging
import os
import signal
import sys
import threading
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional

from quart import Quart, jsonify, send_file, request, abort

# Project imports
sys.path.insert(0, str(Path(__file__).parent.parent))
# Note: we intentionally do NOT bind db.* names at module top-level here.
# When tests delete+reimport db.* modules to reset DEFAULT_DB_PATH for
# per-class tempdbs, top-level bindings like `from db import open_db`
# would freeze on the FIRST import's function objects (whose __globals__
# point at the OLD module instance with the wrong DEFAULT_DB_PATH).
# Instead we do local imports of db.connection inside each handler/route
# closure so the call always sees the current sys.modules["db.connection"].
from db.queries import global_status
from build.singleton import SingletonLock, SingletonLockError
from build.signals import (
    install_signal_handlers, is_shutdown_requested,
    request_shutdown, DEFAULT_SHUTDOWN_SIGNALS,
)
# Day 4: split handlers into their own modules so each set of routes
# has a single home (albums vs sessions). The Blueprints are registered
# via register_routes() below.
from build.handlers_albums import albums_bp
from build.handlers_sessions import sessions_bp
from build.handlers_events import events_bp
from build.handlers_decisions import decisions_bp
from build.handlers_build import build_bp
from build.handlers_intake import intake_bp

_log = logging.getLogger("sonic_sounds.daemon")

# Project paths
from sonic_sounds.paths import PROJ_ROOT, SITE_DIR, ASSETS_DIR, META_DIR

DEFAULT_LOCK = META_DIR / "daemon.lock"
DEFAULT_LOG = META_DIR / "daemon.log"


def create_app() -> Quart:
    """Quart app factory.

    Returns a Quart app configured with all Day 3 routes.
    Used in both production (hypercorn) and testing (QuartClient).
    """
    app = Quart(__name__)
    app.config["PROJ_ROOT"] = PROJ_ROOT
    app.config["SITE_DIR"] = SITE_DIR
    app.config["ASSETS_DIR"] = ASSETS_DIR
    _install_security_headers(app)
    register_routes(app)
    return app


# === HTTP response hardening ==========================================
# Per the 2026-09-06 advanced E2E audit (Suite 3):
# - Strip the framework banner (Server: hypercorn-h11 leaks
#   implementation fingerprint)
# - X-Content-Type-Options: nosniff (prevent MIME-sniffing XSS)
# - Referrer-Policy: same-origin (don't leak full URLs)
# - X-Frame-Options: DENY (clickjacking — local-only daemon, no
#   legitimate embedder)
#
# All four are added on EVERY response (HTML, API, static). They
# are no-ops for our offline desktop daemon and defense-in-depth
# if the daemon is ever exposed via a tunnel.

_HARDENED_HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "same-origin",
    "X-Frame-Options": "DENY",
    "Server": "sonic-sounds",
}


def _install_security_headers(app: Quart) -> None:
    """Install @after_request handler that adds security headers."""
    @app.after_request
    def _add_headers(response):
        # Delete the framework-leaking Server header first (Hypercorn
        # sets "hypercorn-h11" before our handler runs).
        response.headers.pop("Server", None)
        for k, v in _HARDENED_HEADERS.items():
            response.headers[k] = v
        return response


async def _run_in_thread(fn, *args, **kwargs):
    """Run a sync function in a thread (Python 3.9+ asyncio.to_thread)."""
    import asyncio
    return await asyncio.to_thread(fn, *args, **kwargs)


def _build_runner_loaded() -> bool:
    """Day 6 build runner is wired and importable."""
    try:
        import build.runner  # noqa: F401
        return True
    except Exception:
        return False


def _sweepers_loaded() -> bool:
    """Day 8 sweepers module is importable."""
    try:
        import sweepers  # noqa: F401
        return True
    except Exception:
        return False


def _mmx_status_summary() -> str:
    """Check whether the mmx CLI is resolvable."""
    try:
        import shutil
        from sonic_sounds.mmx import resolve_mmx_cmd
        cmd = resolve_mmx_cmd()
        if Path(cmd).exists() or shutil.which(cmd):
            return "ok"
        return "not found"
    except Exception:
        return "unavailable"


def register_routes(app: Quart) -> None:
    """Register all Day 3 routes on the Quart app."""

    @app.route("/api/health", methods=["GET"])
    async def health():
        """Health endpoint with subsystem status."""
        status = await _run_in_thread(global_status)
        payload = {
            "status": "ok",
            "timestamp": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "subsystems": {
                "db": "ok",
                "http": "ok",
                "static": "ok",
                "audio": "ok (range support)",
                "build_runner": "ok" if _build_runner_loaded() else "not yet (Day 6)",
                "sweepers": "ok" if _sweepers_loaded() else "not yet (Day 8)",
                "mmx": _mmx_status_summary(),
            },
            "counts": status,
        }
        return jsonify(payload)

    @app.route("/api/mmx/status", methods=["GET"])
    async def mmx_status():
        """Return MiniMax mmx CLI diagnostics and latest model mappings."""
        from sonic_sounds.mmx import mmx_doctor
        report = await _run_in_thread(mmx_doctor)
        return jsonify(report)

    # === Harness identity endpoint =========================================
    # Added 2026-10-03. The E2E suite spent a full session validating a
    # STALE COPY of the project (a second checkout at
    # Documents/Projects/album-studio) because port 8765 was already held
    # by a daemon launched from that other tree. All browser assertions
    # passed -- against the wrong code.
    #
    # This endpoint lets the test harness assert that the daemon it is
    # talking to is serving the same tree it is reading from disk.
    @app.route("/api/debug/identity", methods=["GET"])
    async def debug_identity():
        import hashlib
        import os as _os
        from db.connection import default_db_path
        def _tree_fingerprint():
            """Hash the mtime+size of a few sentinel files under site/.
            Changes whenever the served tree changes."""
            parts = []
            for name in ("themes.css", "header-player.js", "header-player.css",
                         "albums.html", "intake.html", "album.html"):
                p = SITE_DIR / name
                try:
                    st = p.stat()
                    parts.append(f"{name}:{st.st_size}:{int(st.st_mtime)}")
                except OSError:
                    parts.append(f"{name}:MISSING")
            return hashlib.sha256("|".join(parts).encode()).hexdigest()[:16]
        def _pid_cwd():
            import psutil  # optional
            try:
                return psutil.Process(_os.getpid()).cwd()
            except Exception:
                return _os.getcwd()
        return jsonify({
            "proj_root": str(PROJ_ROOT),
            "site_dir": str(SITE_DIR),
            "db_path": str(default_db_path()),
            "tree_fingerprint": _tree_fingerprint(),
            "pid": _os.getpid(),
            "cwd": _pid_cwd(),
        })

    @app.route("/", methods=["GET"])
    async def index():
        """Root URL redirects to the unified 3-pane workspace."""
        from quart import redirect
        return redirect("/site/workspace.html", code=302)

    # === Default state.json placeholder =====================================
    # Per the 2026-09-06 advanced E2E audit (Suite 8): dashboard.html
    # probes several candidate paths for state.json. Serve an empty
    # default object for the two most likely paths so the dashboard
    # doesn't fire console 404s. The build agent can still write a
    # real state.json to .meta/state.json or /site/state.json to
    # override this default.
    EMPTY_STATE_JSON = json.dumps({
        "schema": "v1",
        "note": "default empty state; replace by writing .meta/state.json",
        "albums": {},
    })

    @app.route("/site/state.json", methods=["GET"])
    @app.route("/.meta/state.json", methods=["GET"])
    async def default_state_json():
        from quart import Response as _Resp
        # If a real file exists on disk, serve that instead.
        for candidate in (SITE_DIR / "state.json", PROJ_ROOT / ".meta" / "state.json"):
            if candidate.exists():
                return await send_file(str(candidate), mimetype="application/json")
        return _Resp(EMPTY_STATE_JSON, mimetype="application/json",
                     headers={"Cache-Control": "no-cache"})

    # === Default favicon (transparent 1x1 ICO) ==============================
    # Browsers auto-request /favicon.ico on every page load. Without a
    # handler the daemon returns 404, polluting the console. Per the
    # 2026-09-06 advanced E2E audit (Suite 8), library + dashboard had
    # 1 lingering console error each — this is almost certainly it.
    @app.route("/favicon.ico", methods=["GET"])
    async def default_favicon():
        from quart import Response as _Resp
        # 16-byte transparent 1x1 ICO (well-known smallest valid ICO)
        TRANSPARENT_ICO = (
            b"\x00\x00\x01\x00\x01\x00\x01\x01\x00\x00\x01\x00\x18\x00"
            b"\x30\x00\x00\x00\x16\x00\x00\x00\x28\x00\x00\x00\x01\x00"
            b"\x00\x00\x02\x00\x00\x00\x01\x00\x18\x00\x00\x00\x00\x00"
            b"\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00"
            b"\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00"
        )
        return _Resp(TRANSPARENT_ICO, mimetype="image/x-icon",
                     headers={"Cache-Control": "public, max-age=86400"})

    @app.route("/site/<path:filepath>", methods=["GET"])
    async def site_static(filepath: str):
        """Static file handler for site/ directory."""
        if "\x00" in filepath:
            abort(400)  # embedded NUL makes Path.resolve() raise ValueError (500)
        # Serve directory root as studio.html (last-resort fallback)
        if filepath == "" or filepath.endswith("/"):
            target = (SITE_DIR / (filepath + "studio.html")).resolve()
        else:
            target = (SITE_DIR / filepath).resolve()
        try:
            target.relative_to(SITE_DIR.resolve())
        except ValueError:
            abort(403)
        if not target.is_file():
            abort(404)
        # Dev-friendly caching. `no-cache` does NOT mean "don't cache" --
        # it means "revalidate before using". The browser still sends
        # If-None-Match/If-Modified-Since and gets a cheap 304 when
        # nothing changed, but an edited CSS/JS file is picked up on the
        # next reload with no cache-busting query strings needed.
        #
        # This replaces the hand-bumped "?v=hpN" approach, which was
        # easy to get wrong (a missed tag silently served stale assets)
        # and broke tests/test_header_player.py's exact-string assertion.
        resp = await send_file(str(target), conditional=True)
        resp.headers["Cache-Control"] = "no-cache"
        return resp

    @app.route("/assets/<path:filepath>", methods=["GET"])
    async def assets_static(filepath: str):
        """Static file handler for assets/ directory."""
        if "\x00" in filepath:
            abort(400)
        target = (ASSETS_DIR / filepath).resolve()
        try:
            target.relative_to(ASSETS_DIR.resolve())
        except ValueError:
            abort(403)
        if not target.is_file():
            abort(404)
        resp = await send_file(str(target), conditional=True)
        resp.headers["Cache-Control"] = "no-cache"
        return resp

    # === Day 11+: album cover art handler ===
    # The seed stores cover_path relative to ~/OneDrive/Hermes/albums/<album>/.
    # Without this endpoint, the studio's <img> and albums.html cover
    # art can't resolve (the seed's relative paths don't match the
    # /site/ static handler). The endpoint falls back to the canonical
    # OneDrive location per R10.
    @app.route("/api/albums/<album_id>/cover", methods=["GET"])
    async def album_cover(album_id: str):
        from db import albums as db_albums
        from db.connection import open_db, close_db
        def _lookup():
            conn = open_db()
            try:
                row = conn.execute(
                    "SELECT cover_path, cassette_sticker_path FROM albums WHERE id = ?",
                    (album_id,),
                ).fetchone()
                if row:
                    return {"cover_path": row["cover_path"],
                            "cassette_sticker_path": row["cassette_sticker_path"]}
                return None
            finally:
                close_db()
        album = await _run_in_thread(_lookup)
        if not album:
            abort(404)
        # If the album has no cover_path, return a 1x1 transparent PNG
        # so the browser's <img> tag doesn't fire a 404 console error.
        # This is a deliberate small improvement over returning 404
        # for placeholder rows in the library grid. Per the 2026-09-06
        # advanced E2E audit: without this, every album without a
        # cover (test albums, drafts) fires a console 404.
        if not album.get("cover_path"):
            TRANSPARENT_PNG = (
                b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01"
                b"\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89"
                b"\x00\x00\x00\rIDATx\x9cc\xfc\xcf\xc0P\x0f\x00\x05\x01"
                b"\x01\x00\xa6\xa7\x9c\xa4\x00\x00\x00\x00IEND\xaeB`\x82"
            )
            from quart import Response as _Resp
            return _Resp(TRANSPARENT_PNG, mimetype="image/png",
                         headers={"Cache-Control": "public, max-age=3600"})
        from sonic_sounds.storage import AlbumWorkspace

        cover_rel = album["cover_path"]
        ws = AlbumWorkspace(album_id)
        target = None
        try:
            target = ws.resolve_file(cover_rel, preferred_folders=("cover-art", "merch"))
        except ValueError:
            target = None
        candidates = ([target] if target else []) + [
            PROJ_ROOT / cover_rel,
            PROJ_ROOT / "cover-art" / Path(cover_rel).name,
        ]
        import mimetypes as _m
        for c in candidates:
            if c.exists() and c.is_file():
                mime, _ = _m.guess_type(str(c))
                return await send_file(str(c), mimetype=mime or "image/jpeg")
        # File referenced but not on disk — same placeholder treatment
        # so we don't 404 the library grid.
        TRANSPARENT_PNG = (
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01"
            b"\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89"
            b"\x00\x00\x00\rIDATx\x9cc\xfc\xcf\xc0P\x0f\x00\x05\x01"
            b"\x01\x00\xa6\xa7\x9c\xa4\x00\x00\x00\x00IEND\xaeB`\x82"
        )
        from quart import Response as _Resp
        return _Resp(TRANSPARENT_PNG, mimetype="image/png",
                     headers={"Cache-Control": "public, max-age=3600"})

    # === Asset binary streaming ============================================
    # Per the 2026-09-06 audit: assets were listed but had no preview UI.
    # To enable the lightbox on the album page, assets need to be
    # streamable via a single endpoint that resolves the same fallback
    # paths the cover handler uses (project root, OneDrive canonical,
    # project subdirs). Mirrors album_cover above but per-asset.
    @app.route("/api/assets/<asset_id>", methods=["GET"])
    async def asset_binary(asset_id: str):
        from db.connection import open_db, close_db
        # Asset ids look like "<album_id>:<kind>:<stem>" (e.g.
        # "half-light-hours:cover:album-cover-front-square"). The album
        # id may contain hyphens; we split from the LEFT on the first
        # two colons.
        parts = asset_id.split(":", 2)
        if len(parts) != 3:
            abort(404, description=f"malformed asset id: {asset_id!r}")
        album_id, kind, stem = parts

        def _lookup():
            conn = open_db()
            try:
                row = conn.execute(
                    "SELECT path FROM assets WHERE id = ?",
                    (asset_id,),
                ).fetchone()
                if row:
                    return row["path"]
                return None
            finally:
                close_db()
        rel = await _run_in_thread(_lookup)
        if not rel:
            abort(404, description=f"asset not found: {asset_id!r}")
        from sonic_sounds.storage import AlbumWorkspace

        ws = AlbumWorkspace(album_id)
        try:
            resolved = ws.resolve_file(rel, preferred_folders=(kind,)) if kind else ws.resolve_file(rel)
        except ValueError:
            resolved = None
        candidates = ([resolved] if resolved else []) + [
            PROJ_ROOT / rel,
            PROJ_ROOT / kind / Path(rel).name,
        ]
        import mimetypes as _m
        for c in candidates:
            if c.exists() and c.is_file():
                mime, _ = _m.guess_type(str(c))
                return await send_file(str(c), mimetype=mime or "application/octet-stream")
        abort(404, description=f"asset file missing on disk: {rel}")

    @app.route("/api/audio/<track_id>", methods=["GET"])
    async def audio_range(track_id: str):
        """Audio handler with HTTP Range support (per Day 3 plan).

        Streams the MP3 file with proper Range request handling so audio
        scrubbing works in browsers.
        """
        # Local import so per-test tempdb isolation (which re-imports db.*
        # modules) is honored — a top-level `from db import open_db`
        # would freeze on the FIRST import's function object whose
        # __globals__ reference the wrong module instance.
        from db.connection import open_db, close_db
        def _lookup():
            conn = open_db()
            try:
                row = conn.execute(
                    "SELECT t.mp3_path, t.duration_sec, t.album_id "
                    "FROM tracks t WHERE t.id = ?",
                    (track_id,),
                ).fetchone()
                if row:
                    return {"mp3_path": row["mp3_path"],
                            "duration_sec": row["duration_sec"],
                            "album_id": row["album_id"]}
                return None
            finally:
                # Use close_db() so the per-thread connection cache is
                # popped, not just closed. Otherwise the next open_db() in
                # this thread would return a closed connection from cache.
                close_db()

        track = await _run_in_thread(_lookup)
        if not track or not track.get("mp3_path"):
            abort(404)

        mp3_rel = track["mp3_path"]
        # The seed (db/seed.py) stores paths relative to the canonical
        # album location at ~/OneDrive/Hermes/albums/<album>/. The
        # audio handler tries local candidates first (so dev iterations
        # without OneDrive still work), then falls back to the canonical
        # location (R10). All candidates are resolved as absolute
        # paths so the conditional=True send_file can do byte-range
        # requests on the actual file.
        from sonic_sounds.storage import AlbumWorkspace

        album_id = track.get("album_id") or ""
        target = None
        if album_id:
            try:
                target = AlbumWorkspace(album_id).resolve_file(mp3_rel, preferred_folders=("music",))
            except ValueError:
                target = None
        candidates = ([target] if target else []) + [
            PROJ_ROOT / mp3_rel,
            PROJ_ROOT / "music" / Path(mp3_rel).name,
        ]
        target = None
        for c in candidates:
            if c.exists() and c.is_file():
                target = c
                break
        if target is None:
            abort(404)

        # === Suffix byte-range: handle locally ============================
        # RFC 9110 allows "Range: bytes=-N" meaning "the last N bytes".
        # Werkzeug (datastructures/range.py) raises
        # AssertionError("Bad range provided") for that form, which
        # surfaces as HTTP 500 on an otherwise valid request. Found by
        # Suite 24 (AUDIO: HTTP Range handling).
        #
        # We answer suffix ranges ourselves and return an explicit
        # 206. Open-ended ("bytes=N-") and closed ("bytes=A-B") ranges
        # are left to send_file, which handles them correctly.
        import re as _re
        _range_hdr = request.headers.get("Range") or ""
        _m = _re.match(r"^\s*bytes\s*=\s*-(\d+)\s*$", _range_hdr, _re.IGNORECASE)
        if _m:
            from quart import Response as _Resp
            want = int(_m.group(1))
            size = target.stat().st_size
            if want <= 0 or size == 0:
                abort(416)
            start = max(0, size - want)
            with open(target, "rb") as fh:
                fh.seek(start)
                payload = fh.read()
            return _Resp(
                payload,
                status=206,
                mimetype="audio/mpeg",
                headers={
                    "Content-Range": f"bytes {start}-{size - 1}/{size}",
                    "Accept-Ranges": "bytes",
                    "Content-Length": str(len(payload)),
                },
            )

        return await send_file(str(target), conditional=True, mimetype="audio/mpeg")

    # === Day 4: albums + sessions handlers (split into modules) ===
    # The Blueprints from build/handlers_albums.py and
    # build/handlers_sessions.py own these route groups. We register
    # them here so the existing Day 3 architecture (one create_app()
    # factory, single route table) is preserved.
    app.register_blueprint(albums_bp)
    app.register_blueprint(sessions_bp)

    # === Day 5: events + decisions handlers (split into modules) ===
    # Same pattern as Day 4: each handler module owns its blueprint
    # and is registered here. These wrap db/events.py and
    # db/decisions.py respectively, which already shipped with the
    # db layer (tests in test_events.py + test_decisions.py cover
    # those at the db level).
    app.register_blueprint(events_bp)
    app.register_blueprint(decisions_bp)
    app.register_blueprint(build_bp)
    app.register_blueprint(intake_bp)


# === Daemon lifecycle ===

class Daemon:
    """The sonic-sounds daemon.

    Lifecycle:
      1. Acquire singleton lock
      2. Initialize logging
      3. Run pending migrations
      4. Install signal handlers
      5. Start ASGI server (blocks until shutdown signal)
      6. Cleanup
    """

    def __init__(self,
                 host: str = "127.0.0.1",
                 port: int = 8765,
                 lock_path: Optional[Path] = None,
                 log_path: Optional[Path] = None):
        self.host = host
        self.port = port
        self.lock_path = lock_path or DEFAULT_LOCK
        self.log_path = log_path or DEFAULT_LOG
        self.lock = SingletonLock(self.lock_path)
        # Day 8: sweeper thread lifecycle
        self._sweeper_threads: list = []
        self._sweeper_stop = None

    def setup_logging(self) -> None:
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        logging.basicConfig(
            level=logging.INFO,
            format="%(asctime)s [%(name)s] %(levelname)s: %(message)s",
            handlers=[
                logging.StreamHandler(sys.stdout),
                logging.FileHandler(str(self.log_path), mode="a"),
            ],
        )

    def acquire_lock(self) -> None:
        try:
            self.lock.acquire()
        except SingletonLockError as e:
            _log.error(f"Cannot start daemon: {e}")
            sys.exit(1)
        _log.info(f"acquired singleton lock at {self.lock_path}")

    def install_signal_handlers(self) -> None:
        install_signal_handlers()
        _log.info(f"installed signal handlers for {DEFAULT_SHUTDOWN_SIGNALS}")

    def start_sweepers(self) -> None:
        """Start Day 8 sweeper threads (idle_pause, wal_checkpoint, quota,
        mirror, log_rotate). Each runs in its own daemon thread so a
        broken sweeper can't crash the daemon. Stops on stop_sweepers().
        """
        try:
            from sweepers import start_all as sweepers_start
        except Exception as e:
            _log.warning(f"sweepers module unavailable, skipping: {e}")
            return
        self._sweeper_threads, self._sweeper_stop = sweepers_start()

    def stop_sweepers(self) -> None:
        """Signal all sweeper threads to exit and join them."""
        if not self._sweeper_threads or self._sweeper_stop is None:
            return
        try:
            from sweepers import stop_all as sweepers_stop
        except Exception as e:
            _log.warning(f"sweepers stop unavailable: {e}")
            return
        sweepers_stop(self._sweeper_threads, self._sweeper_stop, timeout=5.0)
        self._sweeper_threads = []
        self._sweeper_stop = None

    def run_migrations(self) -> None:
        # Local import so per-test tempdb isolation is honored.
        from db import run_migrations as _run_migrations
        result = _run_migrations()
        if result["errors"]:
            _log.error(f"migration errors: {result['errors']}")
            sys.exit(1)
        _log.info(f"migrations applied (schema_version={result['schema_version']})")

    def start(self) -> None:
        """Start the daemon (blocking until shutdown signal).

        Setup steps run inside a try block so any failure (lock error,
        migration error, etc.) releases the lock before sys.exit().
        Without this, a startup failure would leave the lock file on
        disk and block subsequent daemon starts until manually cleaned.
        """
        lock_acquired = False
        try:
            self.setup_logging()
            self.acquire_lock()
            lock_acquired = True
            self.run_migrations()
            self.install_signal_handlers()
            # Day 8: start sweepers BEFORE the HTTP server so health
            # checks can see them as "ok" from the very first request.
            self.start_sweepers()

            app = create_app()
            _log.info(f"starting on {self.host}:{self.port}")

            import asyncio
            from hypercorn.config import Config
            from hypercorn.asyncio import serve as hypercorn_serve

            config = Config()
            config.bind = [f"{self.host}:{self.port}"]
            config.graceful_timeout = 2.0
            # Suppress the hypercorn-h11 Server header. Our after_request
            # hook adds a generic "sonic-sounds" header instead.
            config.include_server_header = False

            try:
                asyncio.run(hypercorn_serve(app, config))
            except KeyboardInterrupt:
                pass
        finally:
            # Always release the lock, even if sys.exit(1) was called
            # by a setup step. The lock file on disk would otherwise
            # block the next daemon start (Finding #9).
            if lock_acquired:
                try:
                    self.lock.release()
                except Exception as e:
                    _log.warning(f"lock release failed during shutdown: {e}")
            # Day 8: stop sweeper threads before closing db conn
            try:
                self.stop_sweepers()
            except Exception as e:
                _log.warning(f"sweeper shutdown failed: {e}")
            try:
                from db.connection import close_db as _close_db
                _close_db()
            except Exception as e:
                _log.warning(f"db close failed during shutdown: {e}")


# === CLI entry point ===

def main() -> int:
    parser = argparse.ArgumentParser(description="sonic-sounds daemon")
    parser.add_argument("--host", default="127.0.0.1", help="bind host")
    parser.add_argument("--port", type=int, default=8765, help="bind port")
    parser.add_argument("--lock", type=Path, default=DEFAULT_LOCK, help="singleton lock path")
    parser.add_argument("--log", type=Path, default=DEFAULT_LOG, help="daemon log path")
    args = parser.parse_args()

    daemon = Daemon(host=args.host, port=args.port,
                    lock_path=args.lock, log_path=args.log)
    daemon.start()
    return 0


if __name__ == "__main__":
    sys.exit(main())
