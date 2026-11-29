"""Binary discovery for the installed ``gossamer`` / ``gossamer-mcp`` commands."""

from __future__ import annotations

import os

import pytest

from gossamer import launcher


def _touch_binary(directory, name: str):
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / launcher._binary_name(name)
    path.write_bytes(b"")
    return path


def test_finds_binary_bundled_in_wheel(monkeypatch, tmp_path):
    package = tmp_path / "gossamer"
    package.mkdir()
    binary = _touch_binary(package / "_bin", "gossamer")
    monkeypatch.setattr(launcher, "__file__", str(package / "launcher.py"))
    monkeypatch.delenv("GOSSAMER_RUST_BIN", raising=False)

    assert launcher.find_rust_binary("gossamer") == binary
    if os.name != "nt":
        assert binary.stat().st_mode & 0o111


def test_falls_back_to_local_cargo_target(monkeypatch, tmp_path):
    package = tmp_path / "gossamer"
    package.mkdir()
    binary = _touch_binary(tmp_path / "rust" / "app" / "target" / "release", "gossamer")
    monkeypatch.setattr(launcher, "__file__", str(package / "launcher.py"))
    monkeypatch.delenv("GOSSAMER_RUST_BIN", raising=False)

    assert launcher.find_rust_binary("gossamer") == binary


def test_override_accepts_a_directory(monkeypatch, tmp_path):
    binary = _touch_binary(tmp_path / "custom", "gossamer-mcp")
    monkeypatch.setenv("GOSSAMER_RUST_BIN", str(tmp_path / "custom"))

    assert launcher.find_rust_binary("gossamer-mcp") == binary


def test_override_accepts_a_file(monkeypatch, tmp_path):
    binary = tmp_path / "my-gossamer"
    binary.write_bytes(b"")
    monkeypatch.setenv("GOSSAMER_RUST_BIN", str(binary))

    assert launcher.find_rust_binary("gossamer") == binary


def test_missing_binary_is_a_clear_exit(monkeypatch, tmp_path):
    package = tmp_path / "gossamer"
    package.mkdir()
    monkeypatch.setattr(launcher, "__file__", str(package / "launcher.py"))
    monkeypatch.delenv("GOSSAMER_RUST_BIN", raising=False)

    with pytest.raises(FileNotFoundError, match="Rust binary not found"):
        launcher.find_rust_binary("gossamer")
    with pytest.raises(SystemExit, match="Rust binary not found"):
        launcher._binary("gossamer")
