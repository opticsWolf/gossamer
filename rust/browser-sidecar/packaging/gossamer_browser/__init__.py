"""Console wrapper for the bundled ``gossamer-browser`` sidecar binary."""

from __future__ import annotations

import os
import subprocess
import sys
from importlib.resources import as_file, files


def binary_name() -> str:
    """Return the bundled executable name for this platform."""
    return "gossamer-browser.exe" if os.name == "nt" else "gossamer-browser"


def binary_path():
    """Return a context manager yielding the bundled executable path."""
    return as_file(files(__name__).joinpath("bin", binary_name()))


def main() -> int:
    """Run the sidecar with inherited stdin/stdout/stderr and its exit status."""
    with binary_path() as executable:
        command = [os.fspath(executable), *sys.argv[1:]]
        if os.name == "nt":
            return subprocess.call(command)
        os.execv(command[0], command)
        return 0
