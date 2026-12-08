"""build/invoke.py — mmx multimodal dispatcher for the build runner.

Delegates command building and normalization to ``sonic_sounds.mmx`` while
preserving ``build.invoke.subprocess.run`` patching for existing tests and
supporting all MiniMax ``mmx`` 1.0.31+ modalities.
"""
from __future__ import annotations

import logging
import subprocess
import time
from pathlib import Path
from typing import Any, Optional, Sequence

from sonic_sounds import mmx as _mmx

_log = logging.getLogger("sonic_sounds.build.invoke")

InvokeResult = _mmx.InvokeResult
LATEST_MODELS = _mmx.LATEST_MODELS
_MMX_RETRY_RC = _mmx.MMX_RETRY_RC
_MMX_RETRY_DELAY_SEC = _mmx.MMX_RETRY_DELAY_SEC


def _resolve_mmx_cmd() -> str:
    """Pick the mmx CLI path. Honours SONIC_SOUNDS_MMX_CMD env var."""
    return _mmx.resolve_mmx_cmd()


def _escape_for_cmd(s: Any) -> str:
    """Escape a value for the Windows cmd command line."""
    return _mmx.escape_for_cmd(s)


def _extract_output_path(stdout: str, output_dir: Path) -> Optional[str]:
    """Parse output file path from mmx stdout or newest file in output_dir."""
    return _mmx.extract_output_path(stdout, output_dir)


def _run(args: Sequence[str], *, model: Optional[str] = None) -> InvokeResult:
    """Run mmx subprocess using ``build.invoke.subprocess`` so test mocks apply."""
    arg_list = [str(a) for a in args]
    action = " ".join(arg_list[1:3]) if len(arg_list) > 2 else "mmx"
    start = time.monotonic()
    try:
        proc = subprocess.run(
            arg_list,
            capture_output=True,
            text=True,
            timeout=180,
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
            stdout="",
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
            stdout="",
            stderr=f"{type(exc).__name__}: {exc}",
            elapsed_sec=elapsed,
            model=model,
        )


def invoke_music_generate(
    *,
    output_dir: Path,
    prompt: str = "",
    duration_sec: int = 60,
    lyrics: Optional[str] = None,
    instrumental: bool = True,
    model: str = LATEST_MODELS["music"],
    retry_on_transport_error: bool = True,
) -> InvokeResult:
    """Invoke music generation (music-3.0)."""
    return _mmx.music_generate(
        output_dir=output_dir,
        prompt=prompt,
        duration_sec=duration_sec,
        lyrics=lyrics,
        instrumental=instrumental,
        model=model,
        retry_on_transport_error=retry_on_transport_error,
        runner=lambda cmd: _run(cmd, model=model),
    )


def invoke_image_generate(
    *,
    output_dir: Path,
    prompt: str,
    size: Optional[str] = None,
    aspect_ratio: str = "1:1",
    model: str = LATEST_MODELS["image"],
    area: Optional[str] = None,
    output_format: Optional[str] = None,
    ref_images: Optional[Sequence[str]] = None,
    retry_on_transport_error: bool = True,
) -> InvokeResult:
    """Invoke ``mmx image generate`` (default MiniMax-H3-Image)."""
    return _mmx.image_generate(
        output_dir=output_dir,
        prompt=prompt,
        model=model,
        aspect_ratio=None if size else aspect_ratio,
        size=size,
        area=area,
        output_format=output_format,
        ref_images=ref_images,
        retry_on_transport_error=retry_on_transport_error,
        runner=lambda cmd: _run(cmd, model=model),
    )


def invoke(
    *,
    action: Optional[str],
    album_id: str,
    layer_id: str,
    output_base: Path,
    **kwargs: Any,
) -> InvokeResult:
    """Dispatch by action (the mmx_action value from pipeline-deps.json)."""
    out_dir = Path(output_base) / album_id / layer_id
    out_dir.mkdir(parents=True, exist_ok=True)

    if action is None:
        _log.info("layer %s has no mmx_action - no-op invoke", layer_id)
        return InvokeResult(
            action="<none>",
            args=[],
            exit_code=0,
            stdout="",
            output_path=str(out_dir / "MANUAL.md"),
        )

    retry = bool(kwargs.get("retry_on_transport_error", True))

    if action == "music.generate":
        return invoke_music_generate(
            output_dir=out_dir,
            prompt=kwargs.get("prompt", ""),
            duration_sec=int(kwargs.get("duration_sec", 60)),
            lyrics=kwargs.get("lyrics"),
            instrumental=bool(kwargs.get("instrumental", True)),
            model=kwargs.get("model") or LATEST_MODELS["music"],
            retry_on_transport_error=retry,
        )
    if action == "image.generate":
        return invoke_image_generate(
            output_dir=out_dir,
            prompt=kwargs.get("prompt", ""),
            size=kwargs.get("size"),
            aspect_ratio=kwargs.get("aspect_ratio", "1:1"),
            model=kwargs.get("model") or LATEST_MODELS["image"],
            area=kwargs.get("area"),
            output_format=kwargs.get("output_format"),
            ref_images=kwargs.get("ref_images"),
            retry_on_transport_error=retry,
        )
    if action == "text.chat":
        model = kwargs.get("model") or LATEST_MODELS["text"]
        return _mmx.text_chat(
            kwargs.get("prompt", ""),
            system=kwargs.get("system"),
            model=model,
            max_tokens=int(kwargs.get("max_tokens", 4096)),
            temperature=kwargs.get("temperature"),
            runner=lambda cmd: _run(cmd, model=model),
        )
    if action == "video.generate":
        model = kwargs.get("model") or LATEST_MODELS["video"]
        out_path = Path(kwargs["output_path"]) if kwargs.get("output_path") else out_dir / "preview.mp4"
        return _mmx.video_generate(
            prompt=kwargs.get("prompt", ""),
            output_path=out_path,
            model=model,
            image=kwargs.get("image") or kwargs.get("image_path"),
            last_frame=kwargs.get("last_frame"),
            duration=int(kwargs.get("duration", 5)),
            ratio=kwargs.get("ratio", "16:9"),
            async_mode=bool(kwargs.get("async_mode", False)),
            retry_on_transport_error=retry,
            runner=lambda cmd: _run(cmd, model=model),
        )
    if action == "speech.synthesize":
        model = kwargs.get("model") or LATEST_MODELS["speech"]
        out_path = Path(kwargs["output_path"]) if kwargs.get("output_path") else out_dir / "speech.mp3"
        return _mmx.speech_synthesize(
            text=kwargs.get("text") or kwargs.get("prompt", ""),
            output_path=out_path,
            model=model,
            voice=kwargs.get("voice", "English_expressive_narrator"),
            emotion=kwargs.get("emotion"),
            fmt=kwargs.get("fmt", "mp3"),
            retry_on_transport_error=retry,
            runner=lambda cmd: _run(cmd, model=model),
        )
    if action == "speech.transcribe":
        audio_file = kwargs.get("audio_file")
        if not audio_file:
            raise ValueError("speech.transcribe requires audio_file")
        model = kwargs.get("model") or LATEST_MODELS["asr"]
        out_path = Path(kwargs["output_path"]) if kwargs.get("output_path") else out_dir / "transcript.json"
        return _mmx.speech_transcribe(
            audio_file=Path(audio_file),
            model=model,
            response_format=kwargs.get("response_format", "json"),
            language=kwargs.get("language"),
            timestamp_level=kwargs.get("timestamp_level"),
            output_path=out_path,
            retry_on_transport_error=retry,
            runner=lambda cmd: _run(cmd, model=model),
        )
    if action == "vision.describe":
        image_path = kwargs.get("image_path") or kwargs.get("image")
        if not image_path:
            raise ValueError("vision.describe requires image_path")
        return _mmx.vision_describe(
            image_path=image_path,
            prompt=kwargs.get("prompt", "Describe the image."),
            runner=lambda cmd: _run(cmd, model=LATEST_MODELS["vision"]),
        )
    if action == "search.query":
        return _mmx.search_query(
            query=kwargs.get("query") or kwargs.get("prompt", ""),
            runner=lambda cmd: _run(cmd, model="minimax-search"),
        )
    raise ValueError(f"unknown mmx_action: {action!r}")
