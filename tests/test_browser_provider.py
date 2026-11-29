"""Offline tests for BrowserOxideSearchProvider (sidecar render is mocked)."""

import pytest

import gossamer.browser_isolation as iso
from gossamer.search_providers import (
    BrowserOxideSearchProvider,
    resolve_provider_name,
)

SAMPLE_SERP = """
<div class="result results_links results_links_deep web-result">
  <h2 class="result__title">
    <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa&amp;rut=xyz">
      Example <b>Result</b> A
    </a>
  </h2>
  <a class="result__snippet" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa">Snippet <em>one</em> text</a>
</div>
<div class="result">
  <h2 class="result__title">
    <a class="result__a" href="https://direct.example.org/b">Direct Result B</a>
  </h2>
  <a class="result__snippet" href="#">Snippet two &amp; more</a>
</div>
"""


@pytest.fixture()
def provider(monkeypatch):
    monkeypatch.setattr(
        iso,
        "render_browser_html",
        lambda url, *, max_iterations=5, profile="chrome": SAMPLE_SERP,
    )
    p = BrowserOxideSearchProvider(delay=0.0)
    yield p
    p.close()


def test_parse_results_extracts_triples():
    triples = BrowserOxideSearchProvider._parse_results(SAMPLE_SERP)
    assert len(triples) == 2
    title_a, url_a, snippet_a = triples[0]
    assert "Example" in title_a and "Result" in title_a and "<b>" not in title_a
    assert "uddg=" in url_a
    assert "<em>" not in snippet_a


def test_search_unwraps_redirects_and_limits(provider):
    out = provider.search("anything", max_results=5)
    assert len(out) == 2
    assert out[0]["url"] == "https://example.com/a"
    assert out[0]["title"] == "Example Result A"
    assert out[0]["snippet"] == "Snippet one text"
    assert out[1]["url"] == "https://direct.example.org/b"
    assert out[1]["snippet"] == "Snippet two & more"


def test_search_respects_max_results(provider):
    assert len(provider.search("q", max_results=1)) == 1


def test_challenge_raises(monkeypatch):
    def fail(*args, **kwargs):
        raise iso.BrowserRenderError("Anti-bot challenge detected (edge-block)")

    monkeypatch.setattr(iso, "render_browser_html", fail)
    p = BrowserOxideSearchProvider(delay=0.0)
    with pytest.raises(RuntimeError, match="challenge"):
        p.search("q")


def test_close_is_a_noop():
    p = BrowserOxideSearchProvider(delay=0.0)
    p.close()
    p.close()


def test_rate_limit_defaults_and_registry():
    p = BrowserOxideSearchProvider()
    assert p.rate_limit.search_interval == 1.0
    assert p.rate_limit.jitter == 1.0
    assert p.rate_limit.fetch_interval == 0.5
    assert p.rate_limit.quota is None
    assert resolve_provider_name("browser") == "browser"
    assert resolve_provider_name("Browser_Oxide") == "browser"
