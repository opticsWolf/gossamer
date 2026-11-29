"""Sidecar client tests for the optional gossamer-browser renderer."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from types import SimpleNamespace

import pytest

import gossamer.browser_isolation as iso
import gossamer.fetch as fetch
from gossamer.agent_tools import ToolboxConfig, WebResearcherToolbox

URL = "https://example.com/browser-isolation"
VERSION = "0.2.3"


def _fake_run(payload: dict | None = None, *, returncode: int = 0, stderr: str = ""):
    def fake_run(cmd, **kwargs):
        return SimpleNamespace(
            returncode=returncode,
            stdout=json.dumps(payload or {}) + "\n",
            stderr=stderr,
        )

    return fake_run


@pytest.fixture(autouse=True)
def _clean_env(monkeypatch):
    monkeypatch.delenv("GOSSAMER_BROWSER_TIMEOUT", raising=False)
    monkeypatch.delenv("GOSSAMER_BROWSER_SIDECAR", raising=False)


class TestSidecarRender:
    def test_success_sends_request_and_returns_html(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        calls = {}

        def fake_run(cmd, **kwargs):
            calls["cmd"] = cmd
            calls["input"] = kwargs["input"]
            calls["timeout"] = kwargs["timeout"]
            return SimpleNamespace(
                returncode=0,
                stdout=json.dumps(
                    {
                        "ok": True,
                        "sidecar_version": VERSION,
                        "verdict": "pass",
                        "html": "<html><body>ok</body></html>",
                    }
                )
                + "\n",
                stderr="",
            )

        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(iso.subprocess, "run", fake_run)

        html = iso.render_browser_html(URL, max_iterations=3, timeout=12)

        assert html == "<html><body>ok</body></html>"
        assert calls["cmd"] == [str(binary)]
        request = json.loads(calls["input"])
        assert request == {"url": URL, "profile": "chrome", "max_iterations": 3}
        assert calls["timeout"] == 12

    def test_missing_sidecar_is_reported(self, monkeypatch):
        monkeypatch.setattr(iso, "sidecar_path", lambda: None)
        with pytest.raises(iso.BrowserRenderError, match="not installed"):
            iso.render_browser_html(URL)

    def test_old_sidecar_without_version_is_rejected(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(
            iso.subprocess,
            "run",
            _fake_run({"ok": True, "html": "<html>old</html>"}),
        )
        with pytest.raises(iso.BrowserRenderError, match="too old"):
            iso.render_browser_html(URL)

    def test_old_sidecar_version_is_rejected(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(
            iso.subprocess,
            "run",
            _fake_run(
                {
                    "ok": True,
                    "sidecar_version": "0.2.2",
                    "html": "<html>old</html>",
                }
            ),
        )
        with pytest.raises(iso.BrowserRenderError, match="too old"):
            iso.render_browser_html(URL)

    def test_native_abort_becomes_browser_render_error(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(
            iso.subprocess,
            "run",
            _fake_run(
                None,
                returncode=3221226505,
                stderr=(
                    "[V8DeadlineWatcher] deadline 25000ms expired\n"
                    "memory allocation of 68719476736 bytes failed\n"
                    "note: run with `RUST_BACKTRACE=1` environment variable\n"
                ),
            ),
        )
        with pytest.raises(iso.BrowserRenderError) as excinfo:
            iso.render_browser_html(URL)
        message = str(excinfo.value)
        assert "0xC0000409" in message
        assert "memory allocation" in message
        assert excinfo.value.exit_code == 3221226505
        assert "V8DeadlineWatcher" in excinfo.value.stderr

    def test_timeout_becomes_browser_render_error(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)

        def fake_run(cmd, **kwargs):
            raise subprocess.TimeoutExpired(cmd, kwargs["timeout"])

        monkeypatch.setattr(iso.subprocess, "run", fake_run)
        with pytest.raises(iso.BrowserRenderError, match="timed out"):
            iso.render_browser_html(URL, timeout=9)

    def test_challenge_is_reported(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(
            iso.subprocess,
            "run",
            _fake_run(
                {
                    "ok": False,
                    "sidecar_version": VERSION,
                    "error": "Anti-bot challenge detected (edge-block)",
                    "error_type": "challenge",
                },
                returncode=1,
            ),
        )
        with pytest.raises(iso.BrowserRenderError, match="challenge"):
            iso.render_browser_html(URL)

    def test_empty_html_is_reported(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        monkeypatch.setattr(
            iso.subprocess,
            "run",
            _fake_run({"ok": True, "sidecar_version": VERSION, "html": ""}),
        )
        with pytest.raises(iso.BrowserRenderError, match="no HTML"):
            iso.render_browser_html(URL)

    def test_timeout_env_is_clamped(self, monkeypatch):
        monkeypatch.setenv("GOSSAMER_BROWSER_TIMEOUT", "1")
        assert iso.browser_timeout_seconds() == 5.0


class TestDiscovery:
    def test_sidecar_path_honors_env(self, monkeypatch, tmp_path):
        binary = tmp_path / "custom-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setenv("GOSSAMER_BROWSER_SIDECAR", str(binary))
        assert iso.sidecar_path() == binary

    def test_sidecar_available_uses_path(self, monkeypatch, tmp_path):
        binary = tmp_path / "gossamer-browser"
        binary.write_text("", encoding="utf-8")
        monkeypatch.setattr(iso, "sidecar_path", lambda: binary)
        assert iso.sidecar_available()
        assert iso.browser_isolation_enabled()


class TestFallback:
    def test_browser_first_falls_back_on_native_abort(self, tmp_path, monkeypatch):
        tb = WebResearcherToolbox(
            config=ToolboxConfig(
                cache_dir=str(tmp_path / "cache"),
                respect_robots=False,
                fetch_mode="browser",
                ddgs_delay=0.0,
            )
        )
        tb._fetch_interval = 0
        tb._fetch._static_fetch = lambda url: ("static-md", [], {}, "static")
        monkeypatch.setattr(fetch, "_browser_oxide_available", True)

        def fake_run(cmd, **kwargs):
            return SimpleNamespace(
                returncode=3221226505,
                stdout="",
                stderr="memory allocation of 68719476736 bytes failed\n",
            )

        monkeypatch.setattr(iso, "sidecar_path", lambda: Path("fake-browser"))
        monkeypatch.setattr(iso.subprocess, "run", fake_run)

        data = json.loads(tb.inspect_html_page(URL, use_smart="browser"))

        assert data["fetch_method"] == "static"
        assert data["markdown"] == "static-md"
