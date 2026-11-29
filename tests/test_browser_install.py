"""Tests for the standalone gossamer-browser installer."""

from __future__ import annotations

import io
from pathlib import Path

import pytest

import gossamer.browser_install as install


def test_target_asset_maps_supported_platforms():
    assert (
        install.target_asset(system="win32", machine="AMD64")
        == "x86_64-pc-windows-msvc.exe"
    )
    assert (
        install.target_asset(system="linux", machine="x86_64")
        == "x86_64-unknown-linux-gnu"
    )
    assert (
        install.target_asset(system="darwin", machine="arm64")
        == "aarch64-apple-darwin"
    )


def test_target_asset_rejects_unsupported_platforms():
    with pytest.raises(RuntimeError, match="no published binary"):
        install.target_asset(system="linux", machine="aarch64")
    with pytest.raises(RuntimeError, match="no published binary"):
        install.target_asset(system="darwin", machine="x86_64")


def test_release_url_uses_sidecar_tag():
    url = install.release_url("0.2.3", "x86_64-unknown-linux-gnu")
    assert url == (
        "https://github.com/opticsWolf/gossamer/releases/download/"
        "browser-sidecar-v0.2.3/gossamer-browser-x86_64-unknown-linux-gnu"
    )


def test_download_writes_and_permissions(tmp_path, monkeypatch):
    target = tmp_path / "gossamer-browser"

    monkeypatch.setattr(
        install.urllib.request,
        "urlopen",
        lambda url, timeout: io.BytesIO(b"fake-binary"),
    )

    install._download("https://example.invalid/asset", target)

    assert target.read_bytes() == b"fake-binary"
    if install.os.name != "nt":
        assert target.stat().st_mode & 0o111


def test_main_dry_run(tmp_path, capsys):
    code = install.main(["--dry-run", "--dest", str(tmp_path)])
    captured = capsys.readouterr().out
    assert code == 0
    assert "browser-sidecar-v0.2.3" in captured
    assert str(tmp_path / install._binary_name()) in captured


def test_main_downloads_and_verifies(tmp_path, monkeypatch, capsys):
    calls = {}

    def fake_download(url, destination):
        calls["url"] = url
        calls["destination"] = Path(destination)

    monkeypatch.setattr(install, "target_asset", lambda: "x86_64-unknown-linux-gnu")
    monkeypatch.setattr(install, "_download", fake_download)
    monkeypatch.setattr(install, "_probe_version", lambda path: "0.2.3")

    code = install.main(["--dest", str(tmp_path)])

    assert code == 0
    assert calls["url"].endswith(
        "browser-sidecar-v0.2.3/gossamer-browser-x86_64-unknown-linux-gnu"
    )
    assert calls["destination"] == tmp_path / install._binary_name()
    assert "Installed gossamer-browser 0.2.3" in capsys.readouterr().out


def test_main_rejects_bad_download_version(tmp_path, monkeypatch, capsys):
    monkeypatch.setattr(install, "target_asset", lambda: "x86_64-unknown-linux-gnu")
    monkeypatch.setattr(install, "_download", lambda url, destination: None)
    monkeypatch.setattr(install, "_probe_version", lambda path: "0.0.1")

    code = install.main(["--dest", str(tmp_path)])

    assert code == 1
    assert "did not report version" in capsys.readouterr().err
