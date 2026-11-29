"""Install the optional ``gossamer-browser`` sidecar executable.

The Python package cannot put the 70+ MB browser binary in every wheel's
dependency closure on unsupported platforms. This module provides a small
cross-platform installer that downloads the matching GitHub release asset:

    gossamer-browser-install

It selects only the platforms with published sidecar wheels/binaries:
Windows x86_64, Linux x86_64, and macOS arm64. On other platforms it exits
cleanly so callers can keep using the static fetch path.
"""

from __future__ import annotations

import argparse
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path
from typing import Optional

from gossamer.browser_isolation import _MIN_SIDECAR_VERSION_TEXT

_REPO = "opticsWolf/gossamer"
_ASSET_PREFIX = "gossamer-browser-"
_DEFAULT_VERSION = _MIN_SIDECAR_VERSION_TEXT


def _normalise_version(value: str) -> str:
    return value.strip().lstrip("v")


def _version_tuple(value: str) -> Optional[tuple[int, int, int]]:
    match = re.search(r"(\d+)\.(\d+)\.(\d+)", value or "")
    if not match:
        return None
    return tuple(int(part) for part in match.groups())  # type: ignore[return-value]


def target_asset(
    *,
    system: Optional[str] = None,
    machine: Optional[str] = None,
) -> str:
    """Return the GitHub release asset name for this platform."""
    system = (system or sys.platform).lower()
    machine = (machine or platform.machine()).lower()

    if system.startswith("win") and machine in {"amd64", "x86_64"}:
        return "x86_64-pc-windows-msvc.exe"
    if system.startswith("linux") and machine in {"amd64", "x86_64"}:
        return "x86_64-unknown-linux-gnu"
    if system == "darwin" and machine in {"arm64", "aarch64"}:
        return "aarch64-apple-darwin"
    raise RuntimeError(
        "gossamer-browser has no published binary for "
        f"{system or sys.platform}/{machine or platform.machine()}; "
        "use the static fetch path or build from source with "
        "`cargo install gossamer-browser`"
    )


def default_install_dir() -> Path:
    explicit = os.environ.get("GOSSAMER_BROWSER_INSTALL_DIR", "").strip()
    if explicit:
        return Path(explicit).expanduser()
    if sys.platform == "win32":
        base = os.environ.get("LOCALAPPDATA")
        if base:
            return Path(base) / "gossamer" / "bin"
        return Path.home() / ".gossamer" / "bin"
    return Path.home() / ".local" / "bin"


def release_url(version: str, asset: str) -> str:
    version = _normalise_version(version)
    return (
        f"https://github.com/{_REPO}/releases/download/"
        f"browser-sidecar-v{version}/{_ASSET_PREFIX}{asset}"
    )


def _probe_version(binary: Path) -> Optional[str]:
    try:
        proc = subprocess.run(
            [str(binary), "--version"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=10,
            env=os.environ.copy(),
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if proc.returncode != 0:
        return None
    match = re.search(r"\d+\.\d+\.\d+", proc.stdout or "")
    return match.group(0) if match else None


def _download(url: str, destination: Path) -> None:
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(
        prefix="gossamer-browser-", dir=destination.parent, delete=False
    ) as handle:
        temp_path = Path(handle.name)
        try:
            with urllib.request.urlopen(url, timeout=120) as response:
                shutil.copyfileobj(response, handle)
            handle.flush()
            os.fsync(handle.fileno())
        except Exception:
            handle.close()
            temp_path.unlink(missing_ok=True)
            raise
    try:
        if os.name != "nt":
            temp_path.chmod(0o755)
        os.replace(temp_path, destination)
    except Exception:
        temp_path.unlink(missing_ok=True)
        raise


def _binary_name() -> str:
    return "gossamer-browser.exe" if sys.platform == "win32" else "gossamer-browser"


def main(argv: Optional[list[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        description="Install the gossamer-browser sidecar executable"
    )
    parser.add_argument(
        "--version",
        default=_DEFAULT_VERSION,
        help=f"sidecar release version (default: {_DEFAULT_VERSION})",
    )
    parser.add_argument(
        "--dest",
        default=None,
        help="install directory (default: platform user bin directory)",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="reinstall even when a current binary is already present",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print the download URL and destination without downloading",
    )
    args = parser.parse_args(argv)

    version = _normalise_version(args.version)
    if re.fullmatch(r"\d+\.\d+\.\d+", version) is None:
        parser.error(f"invalid sidecar version: {args.version!r}")

    try:
        asset = target_asset()
    except RuntimeError as exc:
        print(f"gossamer-browser-install: {exc}", file=sys.stderr)
        return 1

    destination = (
        Path(args.dest).expanduser()
        if args.dest
        else default_install_dir()
    ) / _binary_name()
    url = release_url(version, asset)

    if args.dry_run:
        print(f"URL: {url}")
        print(f"Destination: {destination}")
        return 0

    existing = _probe_version(destination) if destination.is_file() else None
    wanted = _version_tuple(version)
    if (
        not args.force
        and existing is not None
        and wanted is not None
        and _version_tuple(existing) is not None
        and _version_tuple(existing) >= wanted  # type: ignore[operator]
    ):
        print(f"gossamer-browser {existing} is already installed at {destination}")
        return 0

    print(f"Downloading {url}")
    try:
        _download(url, destination)
    except Exception as exc:
        print(
            f"gossamer-browser-install: download failed: {exc}",
            file=sys.stderr,
        )
        return 1

    installed = _probe_version(destination)
    if installed is None or _version_tuple(installed) != wanted:
        destination.unlink(missing_ok=True)
        print(
            "gossamer-browser-install: downloaded binary did not report "
            f"version {version}; refusing to keep it",
            file=sys.stderr,
        )
        return 1

    print(f"Installed gossamer-browser {installed} at {destination}")
    print(
        "Add that directory to PATH or set "
        f"GOSSAMER_BROWSER_SIDECAR={destination}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
