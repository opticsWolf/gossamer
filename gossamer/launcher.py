"""Launch the pure Rust gossamer binaries from Python packaging entry points.

Installed ``gossamer`` and ``gossamer-mcp`` commands run the lifted Rust app.
The release wheel bundles both executables under ``gossamer/_bin``; source
checkouts fall back to the Cargo target directory. Set ``GOSSAMER_RUST_BIN``
to a binary path or a directory containing the binaries to override discovery.
"""

from __future__ import annotations

import os
import stat
import subprocess
import sys
from pathlib import Path


def _binary_name(name: str) -> str:
    """Return the platform-specific executable name."""
    return f"{name}.exe" if os.name == "nt" else name


def _ensure_executable(path: Path) -> None:
    """Restore POSIX execute bits if a wheel installer dropped them."""
    if os.name == "nt":
        return
    mode = path.stat().st_mode
    wanted = stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH
    if (mode & wanted) != wanted:
        path.chmod(mode | wanted)


def find_rust_binary(name: str) -> Path:
    """Resolve a Rust executable across override, wheel, and source paths.

    Precedence is deliberate: an explicit ``GOSSAMER_RUST_BIN`` always wins,
    then the executable bundled in an installed wheel, then a local Cargo build.
    """
    binary_name = _binary_name(name)

    override = os.environ.get("GOSSAMER_RUST_BIN")
    if override:
        candidate = Path(override)
        if candidate.is_dir():
            candidate = candidate / binary_name
        if candidate.is_file():
            _ensure_executable(candidate)
            return candidate
        raise FileNotFoundError(
            "GOSSAMER_RUST_BIN is set to "
            f"{override!r}, but {str(candidate)!r} does not exist"
        )

    packaged = Path(__file__).resolve().parent / "_bin" / binary_name
    if packaged.is_file():
        _ensure_executable(packaged)
        return packaged

    root = Path(__file__).resolve().parent.parent
    for profile in ("release", "debug"):
        candidate = root / "rust" / "app" / "target" / profile / binary_name
        if candidate.is_file():
            _ensure_executable(candidate)
            return candidate

    raise FileNotFoundError(
        f"gossamer Rust binary not found (set GOSSAMER_RUST_BIN): {name}"
    )


def _binary(name: str) -> Path:
    """Resolve a binary for the console entry point, mapping errors to exits."""
    try:
        return find_rust_binary(name)
    except FileNotFoundError as exc:
        raise SystemExit(str(exc)) from exc


def run(name: str) -> int:
    """Execute one Rust binary with the caller's argv and return its exit code."""
    return subprocess.call([str(_binary(name)), *sys.argv[1:]])


def main() -> int:
    """``gossamer`` console-script entry point."""
    return run("gossamer")


def mcp_main() -> int:
    """``gossamer-mcp`` console-script entry point."""
    return run("gossamer-mcp")


if __name__ == "__main__":  # pragma: no cover - manual smoke path
    raise SystemExit(main())
