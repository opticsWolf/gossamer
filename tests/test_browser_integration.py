"""Live sidecar search integration (opt-in with ``-m slow``)."""

import pytest

from gossamer.browser_isolation import sidecar_available
from gossamer.search_providers import BrowserOxideSearchProvider

pytestmark = pytest.mark.slow


def test_sidecar_search_end_to_end():
    if not sidecar_available():
        pytest.skip("gossamer-browser sidecar not installed")

    prov = BrowserOxideSearchProvider(delay=0.0)
    try:
        results = prov.search("rust programming language", max_results=3)
    finally:
        prov.close()

    assert isinstance(results, list)
    assert len(results) <= 3
    for result in results:
        assert "title" in result and "url" in result and "snippet" in result
        assert result["url"].startswith("http")
