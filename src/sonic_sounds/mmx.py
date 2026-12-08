"""Unified MiniMax ``mmx`` (1.0.31+) multimodal integration for Sonic Sounds.

Provides portable binary resolution, command builders, quota parsing,
diagnostics, and dispatchers for all supported MiniMax modalities:
  - text     (MiniMax-M3.1-Flash / MiniMax-M4)
  - image    (MiniMax-H3-Image / image-01)
  - video    (MiniMax-H3 / MiniMax-Hailuo-2.3)
  - speech   (speech-2.8-hd / speech-2.8-turbo)
  - asr      (asr-1.0)
  - vision   (MiniMax-VLM via ``mmx vision describe``)
  - search   (MiniMax Web Search via ``mmx search query``)
  - music    (MiniMax-Music3 / ``music-3.0`` open-weights or custom wrapper)
"""
from __future__ import annotations

import json
import logging
import os
import re
import shutil
import subprocess
import time
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Optional, Sequence

_log = logging.getLogger("sonic_sounds.mmx")

LATEST_MODELS: dict[str, str] = {
    "text": "MiniMax-M3.1-Flash",
    "text_reasoning": "MiniMax-M4",
    "image": "MiniMax-H3-Image",
    "image_legacy": "image-01",
    "video": "MiniMax-H3",
    "video_legacy": "MiniMax-Hailuo-2.3",
    "speech": "speech-2.8-hd",
    "speech_turbo": "speech-2.8-turbo",
    "asr": "asr-1.0",
    "vision": "MiniMax-VLM",
    "music": "music-3.0",
}

ALLOWED_MUSIC_MODELS: frozenset[str] = frozenset({"music-3.0", "MiniMax-Music3"})
BLOCKED_MUSIC_MODELS: frozenset[str] = frozenset({
    "music-2.6", "music-2.6-free", "music-2.5", "music-2.5+",
    "music-2.0", "music-1.0", "music-1.5",
})

SUPPORTED_MODALITIES: tuple[str, ...] = (
    "text.chat",
    "image.generate",
    "video.generate",
    "speech.synthesize",
    "speech.transcribe",
    "vision.describe",
    "search.query",
    "music.generate",
)

MMX_RETRY_RC = 6
MMX_RETRY_DELAY_SEC = 30.0
_OUTPUT_EXTENSIONS = (
    ".mp3", ".wav", ".flac", ".opus", ".aac",
    ".jpg", ".jpeg", ".png", ".webp",
    ".mp4", ".mov", ".webm",
    ".srt", ".vtt", ".json",
)


@dataclass
class InvokeResult:
    """Outcome of a single mmx or multimodal invocation."""

    action: str
    args: list[str]
    exit_code: int
    stdout: str = ""
    stderr: str = ""
    output_path: Optional[str] = None
    elapsed_sec: float = 0.0
    retried: bool = False
    model: Optional[str] = None
    payload: dict[str, Any] = field(default_factory=dict)

    @property
    def ok(self) -> bool:
        return self.exit_code == 0


def resolve_mmx_cmd() -> str:
    """Resolve the ``mmx`` CLI path portably across Windows/macOS/Linux."""
    override = os.environ.get("SONIC_SOUNDS_MMX_CMD")
    if override:
        return override
    for cand in ("mmx", "mmx.cmd"):
        found = shutil.which(cand)
        if found:
            return found
    npm_win = Path.home() / "AppData" / "Roaming" / "npm" / "mmx.cmd"
    if npm_win.exists():
        return str(npm_win)
    return "mmx"


def mmx_env() -> dict[str, str]:
    """Return subprocess environment, setting MMX_CONFIG_DIR if needed."""
    env = os.environ.copy()
    if "MMX_CONFIG_DIR" not in env:
        mmx_dir = Path.home() / ".mmx"
        if mmx_dir.is_dir():
            env["MMX_CONFIG_DIR"] = str(mmx_dir)
    return env


def escape_for_cmd(value: Any) -> str:
    """Escape a value safely for Windows CreateProcess/.cmd command lines."""
    if value is None:
        return ""
    text = str(value)
    bs = "\\"
    dq = '"'
    text = text.replace(bs, bs + bs)
    text = text.replace(dq, bs + dq)
    text = text.replace("\n", bs + "n")
    text = text.replace("\r", bs + "r")
    return text


def _windows_or_posix_path(path: Path | str) -> str:
    """Normalize path formatting for mmx CLI path flags."""
    return str(Path(path))


def extract_output_path(stdout: str, output_dir: Optional[Path] = None) -> Optional[str]:
    """Parse an output file path from mmx stdout or fall back to newest file."""
    candidates: list[Path] = []
    for raw in stdout.splitlines():
        line = raw.strip()
        if not line:
            continue
        if line.startswith("{") and line.endswith("}"):
            try:
                obj = json.loads(line)
                for key in ("path", "file", "saved", "out", "output_path"):
                    val = obj.get(key)
                    if isinstance(val, str) and val:
                        candidates.append(Path(val))
            except json.JSONDecodeError:
                pass
        if ":" in line:
            tail = line.split(":", 1)[1].strip().strip('"').strip("'")
            if any(tail.lower().endswith(ext) for ext in _OUTPUT_EXTENSIONS):
                candidates.append(Path(tail))
        elif line.startswith("/") or (len(line) > 2 and line[1] == ":"):
            if any(line.lower().endswith(ext) for ext in _OUTPUT_EXTENSIONS):
                candidates.append(Path(line))
    if candidates:
        return str(candidates[-1])
    if output_dir is not None:
        try:
            files = sorted(
                (p for p in Path(output_dir).glob("*") if p.is_file()),
                key=lambda p: p.stat().st_mtime,
                reverse=True,
            )
            if files:
                return str(files[0])
        except OSError:
            pass
    return None


def default_run(args: Sequence[str], *, timeout: int = 180, model: Optional[str] = None) -> InvokeResult:
    """Execute an mmx CLI command via subprocess.run."""
    arg_list = [str(a) for a in args]
    action = " ".join(arg_list[1:3]) if len(arg_list) > 2 else "mmx"
    start = time.monotonic()
    try:
        proc = subprocess.run(
            arg_list,
            capture_output=True,
            text=True,
            timeout=timeout,
            env=mmx_env(),
        )
        elapsed = time.monotonic() - start
        return InvokeResult(
            action=action,
            args=arg_list,
            exit_code=proc.returncode,
            stdout=proc.stdout or "",
            stderr=proc.stderr or "",
            elapsed_sec=elapsed,
            model=model,
        )
    except subprocess.TimeoutExpired as exc:
        elapsed = time.monotonic() - start
        _log.error("mmx invocation timed out after %.1fs", elapsed)
        return InvokeResult(
            action=action,
            args=arg_list,
            exit_code=124,
            stderr=f"TIMEOUT after {elapsed:.1f}s: {exc}",
            elapsed_sec=elapsed,
            model=model,
        )
    except Exception as exc:
        elapsed = time.monotonic() - start
        _log.error("mmx invocation failed: %s", exc)
        return InvokeResult(
            action=action,
            args=arg_list,
            exit_code=1,
            stderr=f"{type(exc).__name__}: {exc}",
            elapsed_sec=elapsed,
            model=model,
        )


def _run_with_retry(
    args: Sequence[str],
    *,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
    retry_on_transport_error: bool = True,
    retry_delay_sec: float = MMX_RETRY_DELAY_SEC,
    model: Optional[str] = None,
    output_dir: Optional[Path] = None,
) -> InvokeResult:
    exec_fn = runner or (lambda cmd: default_run(cmd, model=model))
    res = exec_fn(args)
    if res.model is None:
        res.model = model
    if res.output_path is None:
        res.output_path = extract_output_path(res.stdout, output_dir)
    if not res.ok and res.exit_code == MMX_RETRY_RC and retry_on_transport_error:
        _log.info("mmx returned rc=%s; retrying after %.1fs", res.exit_code, retry_delay_sec)
        time.sleep(retry_delay_sec)
        res = exec_fn(args)
        res.retried = True
        if res.model is None:
            res.model = model
        if res.output_path is None:
            res.output_path = extract_output_path(res.stdout, output_dir)
    return res


def validate_music_model(model: Optional[str]) -> str:
    """Enforce the music-3.0 policy (block music-2.6/2.5 and earlier)."""
    chosen = (model or LATEST_MODELS["music"]).strip()
    if chosen in BLOCKED_MUSIC_MODELS:
        raise ValueError(
            f"Blocked music model {chosen!r}; only {sorted(ALLOWED_MUSIC_MODELS)} are allowed"
        )
    if chosen not in ALLOWED_MUSIC_MODELS:
        raise ValueError(
            f"Unsupported music model {chosen!r}; expected one of {sorted(ALLOWED_MUSIC_MODELS)}"
        )
    return chosen


def text_chat(
    prompt: str,
    *,
    system: Optional[str] = None,
    model: str = LATEST_MODELS["text"],
    max_tokens: int = 4096,
    temperature: Optional[float] = None,
    output_json: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Call ``mmx text chat`` (never combines --quiet with --output json)."""
    mmx = resolve_mmx_cmd()
    args: list[str] = [
        mmx, "text", "chat",
        "--model", model,
        "--max-tokens", str(max_tokens),
        "--message", f"user:{prompt}",
    ]
    if system:
        args.extend(["--system", system])
    if temperature is not None:
        args.extend(["--temperature", str(temperature)])
    if output_json:
        # Per mmx-cli skill: NEVER combine --quiet with --output json on text chat.
        args.extend(["--output", "json"])
    return _run_with_retry(args, runner=runner, retry_on_transport_error=False, model=model)


def image_generate(
    *,
    output_dir: Path,
    prompt: str,
    model: str = LATEST_MODELS["image"],
    aspect_ratio: Optional[str] = None,
    size: Optional[str] = None,
    area: Optional[str] = None,
    output_format: Optional[str] = None,
    ref_images: Optional[Sequence[str]] = None,
    out_file: Optional[Path] = None,
    out_prefix: str = "image",
    prompt_optimizer: bool = False,
    retry_on_transport_error: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx image generate`` with MiniMax-H3-Image or image-01."""
    mmx = resolve_mmx_cmd()
    out_dir = Path(output_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    args: list[str] = [
        mmx, "image", "generate",
        "--model", model,
        "--prompt", escape_for_cmd(prompt or "vinyl album cover art"),
    ]
    if out_file is not None:
        args.extend(["--out", _windows_or_posix_path(out_file)])
    else:
        args.extend(["--out-dir", _windows_or_posix_path(out_dir), "--out-prefix", out_prefix])

    is_h3 = model == "MiniMax-H3-Image"
    if aspect_ratio and not size:
        args.extend(["--aspect-ratio", aspect_ratio])
    elif size:
        if is_h3:
            args.extend(["--size", size])
        else:
            match = re.fullmatch(r"(\d+)x(\d+)", str(size).strip().lower())
            if match:
                args.extend(["--width", match.group(1), "--height", match.group(2)])
            else:
                args.extend(["--aspect-ratio", "1:1"])

    if is_h3 and area:
        args.extend(["--area", area])
    if is_h3 and output_format:
        args.extend(["--output-format", output_format])
    if prompt_optimizer:
        args.append("--prompt-optimizer")
    for ref in ref_images or ():
        args.extend(["--image", _windows_or_posix_path(ref)])
    args.append("--quiet")

    res = _run_with_retry(
        args,
        runner=runner,
        retry_on_transport_error=retry_on_transport_error,
        model=model,
        output_dir=out_dir,
    )
    if out_file is not None and res.ok and not res.output_path:
        res.output_path = str(out_file)
    return res


def video_generate(
    *,
    prompt: str,
    output_path: Optional[Path] = None,
    model: str = LATEST_MODELS["video"],
    image: Optional[str] = None,
    last_frame: Optional[str] = None,
    duration: int = 5,
    ratio: str = "16:9",
    async_mode: bool = False,
    retry_on_transport_error: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx video generate`` with MiniMax-H3 (or legacy Hailuo-2.3)."""
    mmx = resolve_mmx_cmd()
    args: list[str] = [
        mmx, "video", "generate",
        "--model", model,
        "--prompt", escape_for_cmd(prompt),
    ]
    if model == "MiniMax-H3":
        args.extend(["--duration", str(duration), "--ratio", ratio])
    if image:
        args.extend(["--image", _windows_or_posix_path(image)])
    if last_frame:
        args.extend(["--last-frame", _windows_or_posix_path(last_frame)])
    if output_path is not None:
        Path(output_path).parent.mkdir(parents=True, exist_ok=True)
        args.extend(["--download", _windows_or_posix_path(output_path)])
    if async_mode:
        args.append("--async")
    args.append("--quiet")

    out_dir = Path(output_path).parent if output_path is not None else None
    res = _run_with_retry(
        args,
        runner=runner,
        retry_on_transport_error=retry_on_transport_error,
        model=model,
        output_dir=out_dir,
    )
    if output_path is not None and res.ok and not res.output_path:
        res.output_path = str(output_path)
    return res


def speech_synthesize(
    *,
    text: str,
    output_path: Path,
    model: str = LATEST_MODELS["speech"],
    voice: str = "English_expressive_narrator",
    speed: Optional[float] = None,
    volume: Optional[float] = None,
    pitch: Optional[float] = None,
    emotion: Optional[str] = None,
    fmt: str = "mp3",
    sample_rate: Optional[int] = None,
    bitrate: Optional[int] = None,
    language: Optional[str] = None,
    subtitles: bool = False,
    retry_on_transport_error: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx speech synthesize`` (speech-2.8-hd)."""
    mmx = resolve_mmx_cmd()
    out = Path(output_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    args: list[str] = [
        mmx, "speech", "synthesize",
        "--model", model,
        "--text", text,
        "--voice", voice,
        "--format", fmt,
        "--out", _windows_or_posix_path(out),
    ]
    if speed is not None:
        args.extend(["--speed", str(speed)])
    if volume is not None:
        args.extend(["--volume", str(volume)])
    if pitch is not None:
        args.extend(["--pitch", str(pitch)])
    if emotion:
        args.extend(["--emotion", emotion])
    if sample_rate is not None:
        args.extend(["--sample-rate", str(sample_rate)])
    if bitrate is not None:
        args.extend(["--bitrate", str(bitrate)])
    if language:
        args.extend(["--language", language])
    if subtitles:
        args.append("--subtitles")

    res = _run_with_retry(
        args,
        runner=runner,
        retry_on_transport_error=retry_on_transport_error,
        model=model,
        output_dir=out.parent,
    )
    if res.ok and not res.output_path:
        res.output_path = str(out)
    return res


def speech_transcribe(
    *,
    audio_file: Path,
    model: str = LATEST_MODELS["asr"],
    response_format: str = "json",
    language: Optional[str] = None,
    timestamp_level: Optional[str] = None,
    output_path: Optional[Path] = None,
    retry_on_transport_error: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx speech transcribe`` (asr-1.0) for audio/lyrics transcription."""
    mmx = resolve_mmx_cmd()
    args: list[str] = [
        mmx, "speech", "transcribe",
        "--file", _windows_or_posix_path(audio_file),
        "--model", model,
        "--response-format", response_format,
    ]
    if language:
        args.extend(["--language", language])
    if timestamp_level and response_format in ("verbose_json", "srt", "vtt"):
        args.extend(["--timestamp-level", timestamp_level])
    if output_path is not None:
        Path(output_path).parent.mkdir(parents=True, exist_ok=True)
        args.extend(["--out", _windows_or_posix_path(output_path)])

    res = _run_with_retry(
        args,
        runner=runner,
        retry_on_transport_error=retry_on_transport_error,
        model=model,
        output_dir=Path(output_path).parent if output_path else None,
    )
    if output_path is not None and res.ok and not res.output_path:
        res.output_path = str(output_path)
    return res


def vision_describe(
    *,
    image_path: Path | str,
    prompt: str = "Describe the image.",
    output_json: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx vision describe`` for cover-art & UI visual QA."""
    mmx = resolve_mmx_cmd()
    args: list[str] = [
        mmx, "vision", "describe",
        "--image", _windows_or_posix_path(image_path),
        "--prompt", prompt,
    ]
    if output_json:
        args.extend(["--output", "json", "--quiet"])
    return _run_with_retry(
        args,
        runner=runner,
        retry_on_transport_error=False,
        model=LATEST_MODELS["vision"],
    )


def search_query(
    *,
    query: str,
    output_json: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Invoke ``mmx search query`` for reference-artist or trend lookup."""
    mmx = resolve_mmx_cmd()
    args: list[str] = [mmx, "search", "query", "--q", query]
    if output_json:
        args.extend(["--output", "json", "--quiet"])
    return _run_with_retry(args, runner=runner, retry_on_transport_error=False, model="minimax-search")


def _mmx_supports_music(mmx_cmd: str) -> bool:
    """Detect whether the resolved mmx binary exposes a ``music`` subcommand."""
    if os.environ.get("SONIC_SOUNDS_MMX_CMD"):
        # Custom wrapper/test command — let caller execute directly.
        return True
    try:
        res = default_run([mmx_cmd, "--help"], timeout=10)
        return bool(re.search(r"^\s+music\b", res.stdout, re.MULTILINE))
    except Exception:
        return False


def music_generate(
    *,
    output_dir: Path,
    prompt: str = "",
    duration_sec: int = 60,
    lyrics: Optional[str] = None,
    instrumental: bool = True,
    model: str = LATEST_MODELS["music"],
    retry_on_transport_error: bool = True,
    runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None,
) -> InvokeResult:
    """Generate music using ``music-3.0`` (custom wrapper, legacy CLI, or HTTP service)."""
    validated_model = validate_music_model(model)
    out_dir = Path(output_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    lyrics_arg = escape_for_cmd(lyrics) if lyrics else "."
    prompt_arg = escape_for_cmd(prompt) if prompt else "ambient album track"

    music_api_url = os.environ.get("SONIC_SOUNDS_MUSIC_API_URL", "").strip()
    if music_api_url and runner is None:
        return _call_music3_endpoint(
            music_api_url,
            output_dir=out_dir,
            prompt=prompt or "ambient album track",
            lyrics=lyrics or ".",
            duration_sec=duration_sec,
            instrumental=instrumental,
            model=validated_model,
        )

    mmx = resolve_mmx_cmd()
    args: list[str] = [
        mmx, "music", "generate",
        "--out", escape_for_cmd(str(out_dir)),
        "--duration", str(duration_sec),
        "--lyrics", lyrics_arg,
        "--prompt", prompt_arg,
    ]
    if instrumental:
        args.append("--instrumental")

    if runner is not None or _mmx_supports_music(mmx):
        return _run_with_retry(
            args,
            runner=runner,
            retry_on_transport_error=retry_on_transport_error,
            model=validated_model,
            output_dir=out_dir,
        )

    return InvokeResult(
        action="music.generate",
        args=args,
        exit_code=2,
        stderr=(
            "Upstream mmx-cli >= 1.0.28 retired the 'mmx music' command because "
            "MiniMax Music 3.0 (music-3.0) moved to open-weights distribution "
            "(MiniMaxAI/MiniMax-Music3). Set SONIC_SOUNDS_MUSIC_API_URL to a "
            "MiniMax-Music3 inference endpoint or SONIC_SOUNDS_MMX_CMD to a "
            "compatible wrapper."
        ),
        model=validated_model,
    )


def _call_music3_endpoint(
    url: str,
    *,
    output_dir: Path,
    prompt: str,
    lyrics: str,
    duration_sec: int,
    instrumental: bool,
    model: str,
) -> InvokeResult:
    """POST to an open-weights MiniMax-Music3 HTTP endpoint."""
    start = time.monotonic()
    body = json.dumps({
        "model": model,
        "prompt": prompt,
        "lyrics": lyrics,
        "duration_sec": duration_sec,
        "instrumental": instrumental,
    }).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req, timeout=180) as resp:
            raw = resp.read()
        out_file = output_dir / f"track-{int(time.time())}.mp3"
        out_file.write_bytes(raw)
        return InvokeResult(
            action="music.generate",
            args=["POST", url],
            exit_code=0,
            stdout=str(out_file),
            output_path=str(out_file),
            elapsed_sec=time.monotonic() - start,
            model=model,
        )
    except Exception as exc:
        return InvokeResult(
            action="music.generate",
            args=["POST", url],
            exit_code=1,
            stderr=f"{type(exc).__name__}: {exc}",
            elapsed_sec=time.monotonic() - start,
            model=model,
        )


def parse_quota_payload(payload: dict[str, Any]) -> dict[str, Any]:
    """Normalize quota payloads from mmx 1.0.31 ``model_remains`` or legacy flat dicts."""
    if not isinstance(payload, dict):
        return {}

    remains = payload.get("model_remains")
    if remains is None and isinstance(payload.get("data"), dict):
        remains = payload["data"].get("model_remains")

    general_pct: Optional[float] = None
    video_pct: Optional[float] = None
    audio_pct: Optional[float] = None
    interval_remains_ms: Optional[int] = None

    if isinstance(remains, list):
        for item in remains:
            if not isinstance(item, dict):
                continue
            name = str(item.get("model_name") or "").lower()
            pct = item.get("current_interval_remaining_percent")
            rem_ms = item.get("remains_time")
            if interval_remains_ms is None and rem_ms is not None:
                interval_remains_ms = int(rem_ms)
            if name == "general":
                general_pct = pct
            elif name == "video":
                video_pct = pct
            elif name in ("speech", "audio", "tts"):
                audio_pct = pct
        return {
            "general_pct": general_pct,
            "video_pct": video_pct,
            "audio_pct": audio_pct,
            "interval_remains_ms": interval_remains_ms or 0,
            "model_remains": remains,
            "raw": payload,
        }

    # Legacy flat dict shape
    general_pct = payload.get("general_pct") or payload.get("general") or payload.get("general_remaining_pct")
    video_pct = payload.get("video_pct") or payload.get("video") or payload.get("video_remaining_pct")
    audio_pct = payload.get("audio_pct") or payload.get("audio") or payload.get("audio_remaining_pct")
    interval_remains_ms = payload.get("interval_remains_ms") or payload.get("interval_remains") or 0
    return {
        "general_pct": general_pct,
        "video_pct": video_pct,
        "audio_pct": audio_pct,
        "interval_remains_ms": interval_remains_ms,
        "raw": payload,
    }


def quota_show(*, runner: Optional[Callable[[Sequence[str]], InvokeResult]] = None) -> Optional[dict[str, Any]]:
    """Run ``mmx quota show --output json --quiet`` and return normalized quota data."""
    mmx = resolve_mmx_cmd()
    cmd = [mmx, "quota", "show", "--output", "json", "--quiet"]
    res = runner(cmd) if runner else default_run(cmd, timeout=15)
    if not res.ok:
        _log.warning("mmx quota show rc=%s: %s", res.exit_code, res.stderr[:200])
        return None
    try:
        parsed = json.loads(res.stdout)
    except json.JSONDecodeError as exc:
        _log.debug("mmx quota show returned invalid JSON: %s", exc)
        return None
    return parse_quota_payload(parsed)


def _mask_key(key: Any) -> Optional[str]:
    if not key or not isinstance(key, str):
        return None
    if len(key) <= 10:
        return "***"
    return f"{key[:4]}...{key[-4:]}"


def mmx_doctor() -> dict[str, Any]:
    """Inspect local mmx installation, version, auth status, and latest models."""
    cmd = resolve_mmx_cmd()
    ver_res = default_run([cmd, "--version"], timeout=10)
    installed = ver_res.ok and "mmx" in ver_res.stdout.lower()
    version = ver_res.stdout.strip().splitlines()[0] if installed and ver_res.stdout.strip() else None

    auth_ok = False
    auth_method = None
    auth_source = None
    key_preview = None
    quota_summary = None

    if installed:
        auth_res = default_run([cmd, "auth", "status", "--output", "json"], timeout=15)
        if auth_res.ok and auth_res.stdout.strip():
            try:
                auth_json = json.loads(auth_res.stdout)
                auth_method = auth_json.get("method")
                auth_source = auth_json.get("source")
                key_preview = _mask_key(auth_json.get("key"))
                auth_ok = bool(auth_method)
                usage = auth_json.get("usage")
                if isinstance(usage, dict):
                    quota_summary = parse_quota_payload(usage)
            except json.JSONDecodeError:
                pass

    return {
        "installed": installed,
        "cmd": cmd,
        "version": version,
        "auth_ok": auth_ok,
        "auth_method": auth_method,
        "auth_source": auth_source,
        "key_preview": key_preview,
        "latest_models": dict(LATEST_MODELS),
        "modalities": list(SUPPORTED_MODALITIES),
        "quota": {
            "general_pct": quota_summary.get("general_pct") if quota_summary else None,
            "video_pct": quota_summary.get("video_pct") if quota_summary else None,
            "interval_remains_ms": quota_summary.get("interval_remains_ms") if quota_summary else None,
        },
    }
