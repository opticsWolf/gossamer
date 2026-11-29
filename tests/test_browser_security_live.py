"""Live sidecar egress-policy checks (opt-in with ``GOSSAMER_LIVE=1``).

These tests exercise the real sidecar process rather than a mocked response:
the CONNECT proxy must reject private targets and an inherited
``BROWSER_OXIDE_PROXY`` must fail closed. They are intentionally marked
``live`` so the default test suite stays hermetic.
"""

import pytest

import gossamer.browser_isolation as iso

pytestmark = pytest.mark.live


def _require_sidecar():
    if not iso.sidecar_available():
        pytest.skip("gossamer-browser sidecar not installed")


@pytest.mark.parametrize(
    "url",
    [
        "http://127.0.0.1:80/",
        "http://10.0.0.1/",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/",
    ],
)
def test_private_targets_are_rejected(live, url):
    _require_sidecar()
    with pytest.raises(iso.BrowserRenderError) as error:
        iso.render_browser_html(url, max_iterations=1)
    text = str(error.value).lower()
    assert any(
        marker in text
        for marker in ("denied", "blocked", "private", "not public", "non-public")
    ), text


def test_inherited_browser_proxy_fails_closed(live, monkeypatch):
    _require_sidecar()
    monkeypatch.setenv("BROWSER_OXIDE_PROXY", "http://127.0.0.1:9")
    with pytest.raises(iso.BrowserRenderError) as error:
        iso.render_browser_html("https://news.ycombinator.com/", max_iterations=2)
    assert "proxy" in str(error.value).lower()


def test_public_page_renders(live):
    _require_sidecar()
    html = iso.render_browser_html("https://news.ycombinator.com/", max_iterations=2)
    assert "<html" in html.lower()
