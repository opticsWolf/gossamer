"""Optional subprocess client for the ``gossamer-browser`` sidecar.

The sidecar embeds ``browser_oxide`` and owns browser egress: it starts an
authenticated loopback CONNECT proxy, validates every target address, and
disables proxy-bypassing transports (WebSocket/SSE/WebRTC/iframes).  This
module only starts the one-shot executable, passes the JSON request, and
turns its output into the existing :class:`BrowserRenderError` contract.

The Rust CLI/MCP uses the same executable.  Discovery order:

1. ``GOSSAMER_BROWSER_SIDECAR`` (a file path or a command on ``PATH``)
2. the directory containing the running Python interpreter
3. ``PATH``

Environment
-----------
``GOSSAMER_BROWSER_TIMEOUT``
    Per-render sidecar timeout in seconds. Default ``45``; values below 5s
    are clamped up.
``GOSSAMER_BROWSER_PROFILE``
    Sidecar browser profile. Default ``chrome`` (platform-specific preset).
``GOSSAMER_BROWSER_ISOLATION``
    Accepted for backwards compatibility but ignored: the sidecar is always
    a child process. It no longer selects in-process rendering.
"""

from __future__ import annotations

import json
import logging
import math
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Optional

from gossamer.env import getenv

logger = logging.getLogger(__name__)

DEFAULT_TIMEOUT_SECONDS = 45.0
_MIN_TIMEOUT_SECONDS = 5.0
_MIN_SIDECAR_VERSION = (0, 2, 3)
_MIN_SIDECAR_VERSION_TEXT = "0.2.3"
_SIDECAR_NAME = "gossamer-browser"

# Windows NTSTATUS values that may appear if an older/third-party renderer
# crashes. The sidecar's own handled failures are JSON.
_WINDOWS_EXIT_NAMES = {
    0xC0000409: "STATUS_STACK_BUFFER_OVERRUN",
    0xC0000005: "STATUS_ACCESS_VIOLATION",
    0xC00000FD: "STATUS_STACK_OVERFLOW",
}


class BrowserRenderError(RuntimeError):
    """A browser render failed, crashed, or timed out.

    ``exit_code``/``stderr`` are populated for native-abort diagnostics.
    The exception itself is ordinary Python and safe to catch; the native
    process that produced it is already gone.
    """

    def __init__(
        self,
        message: str,
        *,
        exit_code: Optional[int] = None,
        stderr: str = "",
    ) -> None:
        super().__init__(message)
        self.exit_code = exit_code
        self.stderr = stderr


def _executable_names() -> tuple[str, ...]:
    if sys.platform == "win32":
        return (f"{_SIDECAR_NAME}.exe", _SIDECAR_NAME)
    return (_SIDECAR_NAME,)


def _existing_path(value: str) -> Optional[Path]:
    if not value.strip():
        return None
    path = Path(value).expanduser()
    if path.is_file():
        return path
    if path.parent == Path("."):
        found = shutil.which(value)
        return Path(found) if found else None
    return None


def sidecar_path() -> Optional[Path]:
    """Locate the ``gossamer-browser`` executable, if installed."""
    env_value = getenv("GOSSAMER_BROWSER_SIDECAR", None)
    if env_value:
        explicit = _existing_path(env_value)
        if explicit is not None:
            return explicit
        logger.warning(
            "GOSSAMER_BROWSER_SIDECAR=%r does not name a file or command",
            env_value,
        )

    interpreter_dir = Path(sys.executable).resolve().parent
    for name in _executable_names():
        candidate = interpreter_dir / name
        if candidate.is_file():
            return candidate

    package_dir = Path(__file__).resolve().parent
    for name in _executable_names():
        candidate = package_dir / "_bin" / name
        if candidate.is_file():
            return candidate

    for name in _executable_names():
        found = shutil.which(name)
        if found:
            return Path(found)
    return None


def sidecar_available() -> bool:
    """True when the hardened sidecar executable is discoverable."""
    return sidecar_path() is not None


def browser_isolation_enabled() -> bool:
    """Compatibility alias: rendering is always out of process now."""
    return sidecar_available()


def browser_timeout_seconds() -> float:
    """Resolve ``GOSSAMER_BROWSER_TIMEOUT`` (seconds) with a safe floor."""
    raw = getenv("GOSSAMER_BROWSER_TIMEOUT", None)
    if raw in (None, ""):
        return DEFAULT_TIMEOUT_SECONDS
    try:
        value = float(raw)
    except (TypeError, ValueError):
        logger.warning(
            "GOSSAMER_BROWSER_TIMEOUT=%r is not a number; using %.0fs",
            raw,
            DEFAULT_TIMEOUT_SECONDS,
        )
        return DEFAULT_TIMEOUT_SECONDS
    if not math.isfinite(value):
        logger.warning(
            "GOSSAMER_BROWSER_TIMEOUT=%r is not finite; using %.0fs",
            raw,
            DEFAULT_TIMEOUT_SECONDS,
        )
        return DEFAULT_TIMEOUT_SECONDS
    if value < _MIN_TIMEOUT_SECONDS:
        logger.warning(
            "GOSSAMER_BROWSER_TIMEOUT=%.1fs is below the %.0fs floor; clamping",
            value,
            _MIN_TIMEOUT_SECONDS,
        )
        return _MIN_TIMEOUT_SECONDS
    return value


def _format_exit_code(code: Optional[int]) -> str:
    if code is None:
        return "unknown"
    if code < 0:
        return f"signal {-code}"
    unsigned = code & 0xFFFFFFFF
    name = _WINDOWS_EXIT_NAMES.get(unsigned)
    if code > 0x7FFFFFFF or name:
        rendered = f"0x{unsigned:08X}"
        return f"{rendered} ({name})" if name else rendered
    return str(code)


def _stderr_tail(stderr: str, limit: int = 1200) -> str:
    """Pick the most informative stderr line from a crashed sidecar."""
    lines = [line.strip() for line in (stderr or "").splitlines() if line.strip()]
    lines = [
        line
        for line in lines
        if not line.startswith("note: run with `RUST_BACKTRACE")
    ]
    if not lines:
        return ""
    preferred = [
        line
        for line in lines
        if any(
            marker in line.lower()
            for marker in (
                "memory allocation",
                "panicked",
                "fatal",
                "abort",
                "sigabrt",
                "error",
            )
        )
    ]
    return (preferred[-1] if preferred else lines[-1])[-limit:]


def _parse_status(stdout: str) -> Optional[dict]:
    """Return the last JSON object printed by the sidecar, if any."""
    for line in reversed((stdout or "").splitlines()):
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            payload = json.loads(line)
        except (TypeError, ValueError):
            continue
        if isinstance(payload, dict):
            return payload
    return None


def _version_tuple(value: str) -> Optional[tuple[int, int, int]]:
    core = value.split("-", 1)[0].split("+", 1)[0]
    parts = core.split(".")
    if len(parts) not in (2, 3):
        return None
    try:
        values = [int(part) for part in parts]
    except ValueError:
        return None
    while len(values) < 3:
        values.append(0)
    return values[0], values[1], values[2]


def _check_version(payload: dict, binary: Path) -> None:
    version = payload.get("sidecar_version")
    if not isinstance(version, str):
        raise BrowserRenderError(
            "gossamer-browser is too old; install "
            f"gossamer-browser>={_MIN_SIDECAR_VERSION_TEXT} "
            "(pip install -U gossamer-browser or cargo binstall gossamer-browser)"
        )
    parsed = _version_tuple(version)
    if parsed is None or parsed < _MIN_SIDECAR_VERSION:
        raise BrowserRenderError(
            f"gossamer-browser {version} at {binary} is too old; install "
            f">={_MIN_SIDECAR_VERSION_TEXT} "
            "(pip install -U gossamer-browser or cargo binstall gossamer-browser)"
        )


def _request_json(url: str, max_iterations: int, profile: str) -> str:
    return json.dumps(
        {
            "url": url,
            "profile": profile,
            "max_iterations": max_iterations,
        },
        ensure_ascii=True,
        separators=(",", ":"),
    )


def render_browser_html(
    url: str,
    *,
    max_iterations: int = 5,
    profile: Optional[str] = None,
    timeout: Optional[float] = None,
) -> str:
    """Render *url* through the ``gossamer-browser`` sidecar.

    Raises :class:`BrowserRenderError` for a missing/old sidecar, timeout,
    native crash, challenge, malformed response, or empty render.
    """
    binary = sidecar_path()
    if binary is None:
        raise BrowserRenderError(
            "gossamer-browser is not installed; install it with "
            "pip install gossamer-browser, gossamer-browser-install, or "
            "cargo binstall gossamer-browser"
        )

    resolved_profile = profile or getenv("GOSSAMER_BROWSER_PROFILE", "chrome") or "chrome"
    resolved_timeout = (
        browser_timeout_seconds() if timeout is None else float(timeout)
    )
    if not math.isfinite(resolved_timeout):
        resolved_timeout = DEFAULT_TIMEOUT_SECONDS
    elif resolved_timeout < _MIN_TIMEOUT_SECONDS:
        resolved_timeout = _MIN_TIMEOUT_SECONDS

    request = _request_json(url, max_iterations, resolved_profile)
    try:
        proc = subprocess.run(
            [str(binary)],
            input=request,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=resolved_timeout,
            env=os.environ.copy(),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except subprocess.TimeoutExpired as exc:
        logger.warning(
            "gossamer-browser sidecar timed out after %.1fs for %s",
            resolved_timeout,
            url,
        )
        raise BrowserRenderError(
            f"gossamer-browser render timed out after {resolved_timeout:g}s for {url}"
        ) from exc
    except OSError as exc:
        raise BrowserRenderError(
            f"could not start gossamer-browser for {url}: {exc}"
        ) from exc

    stderr = proc.stderr or ""
    payload = _parse_status(proc.stdout or "")
    if proc.returncode != 0:
        # The sidecar reports handled failures (challenge, SSRF denial,
        # invalid request, security error) as JSON on stdout with exit 1.
        if payload is not None and payload.get("ok") is False:
            _check_version(payload, binary)
            message = str(
                payload.get("error")
                or f"gossamer-browser render failed for {url}"
            )
            raise BrowserRenderError(
                message, exit_code=proc.returncode, stderr=stderr
            )
        tail = _stderr_tail(stderr)
        logger.warning(
            "gossamer-browser crashed for %s (exit %s): %s",
            url,
            _format_exit_code(proc.returncode),
            tail or "(no stderr)",
        )
        detail = f": {tail}" if tail else ""
        raise BrowserRenderError(
            "gossamer-browser crashed for "
            f"{url} (exit {_format_exit_code(proc.returncode)}){detail}",
            exit_code=proc.returncode,
            stderr=stderr,
        )
    if payload is None:
        tail = _stderr_tail(stderr)
        detail = f": {tail}" if tail else ""
        raise BrowserRenderError(
            f"gossamer-browser returned no status for {url}{detail}",
            exit_code=proc.returncode,
            stderr=stderr,
        )

    _check_version(payload, binary)
    if not payload.get("ok"):
        message = str(
            payload.get("error") or f"gossamer-browser render failed for {url}"
        )
        raise BrowserRenderError(message, exit_code=proc.returncode, stderr=stderr)

    html = payload.get("html")
    if not isinstance(html, str) or not html:
        raise BrowserRenderError(
            f"gossamer-browser returned no HTML for {url}",
            exit_code=proc.returncode,
            stderr=stderr,
        )
    return html
