"""Category-aware provider routing for the ``research_by_category`` tool.

``research_by_category`` is a thin, provider-specific overlay on top of the
generic ``web_search`` toolbox: given a free-form query it classifies the query
into a domain *category* and triggers the provider best suited to that
category.

Categories are declared as data (``CATEGORIES``) so a new domain can be added
without touching the facade -- only this module changes. Each category groups
one or more providers; the caller may pass ``provider=`` to :func:`search_category`
to call any of them separately. There is **no implicit fallback chain** -- the
model controls which source it queries.

  * ``scholarly`` -> ``openalex`` / ``crossref`` / ``arxiv`` / ``zenodo`` / ``semanticscholar`` / ``huggingface`` / ``huggingface-papers``
  * ``legal``     -> ``courtlistener`` / ``ecfr`` / ``federalregister`` /
                     ``oldp`` / ``hudoc`` / ``govinfo``
                     (``eurlex`` / ``german`` were retired — no public
                     endpoint; see the provider docs)
  * ``patent``      -> ``epo`` / ``kipris`` / ``patentsview`` / ``lens`` /
                     ``google-patents`` (keyless lookup; listed last so the
                     full-text `epo` default is kept)
                     (key-gated except google-patents — no keyless patent
                     *search* API remains; Google search is robots-Disallowed)
  * ``financial`` -> ``yahoo`` / ``frankfurter`` / ``eurostat`` /
                     ``bundesbank`` / ``bis`` / ``coingecko`` / ``alphavantage``
  * ``geo``       -> ``open-meteo`` (place/coordinate lookup) / ``overpass``
  * ``general``   -> ``duckduckgo`` (generic search-engine fallback)

Routing rules:

  * ``kind == "adapter"`` -> instantiate the domain adapter and call its
    ``search()`` directly. The domain adapters are *not* part of the default
    search provider registry, so routing through them keeps ``web_search``'s
    default behaviour untouched.
  * ``kind == "engine"``  -> delegate to the toolbox's normal search path
    (``tb.search_web``), which owns caching, dedupe and budgeting.

Classification is keyword based with word boundaries, so a query such as
"late breaking news" does not match the bare token ``lat``. The ``general``
category carries no trigger keywords and is always the implicit fallback.
"""

from __future__ import annotations

import threading
from dataclasses import dataclass
from typing import Callable, Dict, List, Optional, Tuple

from gossamer import _core as _rust

__all__ = [
    "Category",
    "CATEGORIES",
    "DEFAULT_CATEGORY",
    "classify",
    "resolve",
    "search_category",
]


@dataclass(frozen=True)
class Category:
    """One domain category.

    A category groups one or more *providers*. The agent may call any of them
    separately (pass ``provider=`` to :func:`search_category`) rather than being
    auto-routed to a single provider -- there is no implicit fallback chain, so
    the model keeps control of which source it queries.
    """

    name: str
    description: str
    keywords: Tuple[str, ...]
    providers: Tuple[str, ...]  # ordered; any may be called separately
    kind: str  # "adapter" | "engine"

    @property
    def default_provider(self) -> str:
        """Provider used when the caller does not pick one (first listed)."""
        return self.providers[0]

    @property
    def is_fallback(self) -> bool:
        """True for the ``general`` category (no trigger keywords)."""
        return not self.keywords

    def has_provider(self, provider: str) -> bool:
        """True if *provider* is callable for this category."""
        return provider in self.providers


# Academic works / papers / citations / DOIs / journals. OpenAlex stays first
# (the category default); Semantic Scholar is an explicit opt-in provider.
_SCHOLARLY: Tuple[str, ...] = (
    "paper", "papers", "citation", "citations", "journal",
    "peer-reviewed", "peer reviewed", "arxiv", "e-print", "doi",
    "scholar", "academic", "academia", "publication", "publications",
    "research paper", "professor", "university", "thesis", "theses",
    "abstract", "semanticscholar", "refereed", "conference paper",
    "open access", "huggingface", "hugging face", "model card",
    "daily papers",
)

# Case law, statutes, regulations, bills, government codes — plus EU /
# German case law (HUDOC/ECtHR, CJEU, BVerfG/BGH). Deliberately *no* bare
# "datenschutz" / "klage" (too broad — they pull generic privacy news and
# complaints into legal); the distinctive "dsgvo"/"gdpr" cover that need.
_LEGAL: Tuple[str, ...] = (
    "case law", "statute", "statutes", "regulation", "regulations",
    "code of federal regulations", "cfr", "congress bill", "bill",
    "eur-lex", "eu law", "court", "legislation", "legislature",
    "federal register", "ordinance", "precedent", "appeal",
    "supreme court", "government code",
    # EU / German case law (Part 2 provider research).
    "echr", "hudoc", "egmr", "menschenrechte", "eugh", "cjeu",
    "celex", "ecli", "gdpr", "dsgvo", "bverfg",
    "bundesverfassungsgericht", "bgh", "bundesgerichtshof",
    "rechtsprechung", "urteil", "urteile", "aktenzeichen",
)

# Stock quotes, market data, exchange rates, indices — plus Eurozone
# central-bank / macro statistics (Bundesbank, ECB, Eurostat, BIS). Deliberately
# *no* bare "bis" (German for "until") or "frankfurter" (sausage/newspaper)
# — both caused false positives in review; the specific forms below are safe.
_FINANCIAL: Tuple[str, ...] = (
    "stock", "quote", "quotes", "finance", "financial", "market",
    "exchange rate", "index", "indices", "share", "shares", "trading",
    "bull market", "bear market", "portfolio", "dividend", "ticker",
    "cryptocurrency", "crypto",
    # Eurozone / German macro & rates (Part 2 provider research).
    "bundesbank", "ecb", "ezb", "eurostat", "hicp", "hvpi",
    "leitzins", "leitzinsen", "geldpolitik", "zinssatz",
    "euribor", "eonia", "estr", "eurozone", "euro-zone",
    "euro area", "euroraum", "bip", "staatsverschuldung",
    "staatsschulden", "arbeitslosenquote",
    # German equity terms (DAX coverage gap found in review spot-checks).
    "aktie", "aktien", "aktienkurs", "dax", "dividende",
)

# Patents and prior art (new in 0.7.0 — all providers key-gated; there is no
# keyless patent search API left). Deliberately *no* bare "pct" (finance
# false positive: "pct of revenue") or "claims" (insurance) — the phrased
# forms below are unambiguous.
_PATENT: Tuple[str, ...] = (
    "patent", "patents", "patented", "patentability",
    "patent application", "patent search", "prior art",
    "uspto", "epo", "espacenet", "jpo", "kipo", "kipris",
    "cnipa", "dpma", "depatisnet", "pct application", "patent office",
)

# Weather / climate / coordinates / place lookups.
_GEO: Tuple[str, ...] = (
    "weather", "climate", "temperature", "forecast", "forecasts",
    "coordinates", "coordinate", "latitude", "longitude", "geocod",
    "hurricane", "tropical storm", "heat wave", "cold snap",
    "open-meteo", "place name", "zip code", "zipcode", "postal code",
    "rainfall", "snowfall",
)

# --- category table (order matters: tie-break for equal hit counts) ------
CATEGORIES: Tuple[Category, ...] = (
    Category(
        name="scholarly",
        description="Academic works, papers, citations, DOIs, journals.",
        keywords=_SCHOLARLY,
        providers=("openalex", "crossref", "arxiv", "zenodo", "semanticscholar",
                   "huggingface", "huggingface-papers"),
        kind="adapter",
    ),
    Category(
        name="legal",
        description=(
            "Case law, statutes, regulations, bills, government codes; "
            "ECHR/HUDOC, CJEU/CELEX and German case law "
            "(BVerfG, BGH, Rechtsprechung)."
        ),
        keywords=_LEGAL,
        providers=("courtlistener", "ecfr", "federalregister",
                   "oldp", "hudoc", "govinfo"),
        kind="adapter",
    ),
    Category(
        name="patent",
        description=(
            "Patents and prior art (USPTO, EPO, KIPO, JPO, CNIPA, DPMA; "
            "Lens aggregates WO/EP/DE/CN/US; Google Patents lookup is "
            "keyless). EPO/KIPRIS/PatentsView/Lens need keys; "
            "google-patents resolves publication numbers without one "
            "(free-text: site:patents.google.com web search)."
        ),
        keywords=_PATENT,
        # google-patents stays last: it is lookup-only (numbers, not
        # free text), so the full-text epo default is kept.
        providers=("epo", "kipris", "patentsview", "lens", "google-patents"),
        kind="adapter",
    ),
    Category(
        name="financial",
        description=(
            "Stock quotes, market data, exchange rates, indices; "
            "ECB/Eurozone rates and EU macro statistics "
            "(Bundesbank, Eurostat, HICP, Euribor)."
        ),
        keywords=_FINANCIAL,
        # Keyless first: alphavantage needs a key.
        providers=("yahoo", "frankfurter", "eurostat", "bundesbank",
                   "bis", "coingecko", "alphavantage"),
        kind="adapter",
    ),
    Category(
        name="geo",
        description="Weather, climate, coordinates and place lookups.",
        keywords=_GEO,
        providers=("open-meteo", "overpass"),
        kind="adapter",
    ),
    Category(
        name="general",
        description="General web search (fallback when no domain matches).",
        keywords=(),
        providers=("duckduckgo",),
        kind="engine",
    ),
)

DEFAULT_CATEGORY: Category = CATEGORIES[-1]

def describe_categories() -> str:
    """LLM-facing tool description, auto-generated from ``CATEGORIES``.

    Derived from the single source of truth so the ``research_by_category``
    tool description can never drift from the actual routing table -- add a
    category to ``CATEGORIES`` and this description updates automatically.
    Only category *names* are listed here to keep the static description small;
    the full taxonomy (descriptions and provider ids) is returned on demand by
    calling ``research_by_category`` with no query.
    """
    names = ", ".join(c.name for c in CATEGORIES)
    return (
        "Category-aware, provider-specific search. Classifies the query into a "
        f"domain category ({names}) and calls that category's default provider. "
        "Omit the query to return the full taxonomy (category descriptions and "
        "provider ids) as JSON. Pass provider=<id> to call a specific source; "
        "pass category=<name> to skip classification. No automatic fallback "
        "between providers -- the caller chooses. Pass providers=[...] for an "
        "explicit scholarly multi-search merged by DOI/arXiv ID. OpenAlex-only "
        "filter/select/title/author options pass through to that API. Returns the chosen category, provider, "
        "and results as JSON. Provider failures keep results as an "
        "empty list and add a top-level error field."
    )

# provider id -> adapter factory (imported lazily so this module stays
# importable even if research_providers is unavailable in a slim runtime).
_ADAPTER_FACTORIES: Dict[str, Callable[[], object]] = {
    "openalex": "gossamer.research_providers.OpenAlexAdapter",
    "crossref": "gossamer.research_providers.CrossrefAdapter",
    "arxiv": "gossamer.research_providers.ArxivAdapter",
    "courtlistener": "gossamer.research_providers.CourtListenerAdapter",
    "ecfr": "gossamer.research_providers.EcfrAdapter",
    "federalregister": "gossamer.research_providers.FederalRegisterAdapter",
    "alphavantage": "gossamer.research_providers.AlphaVantageAdapter",
    "yahoo": "gossamer.research_providers.YahooFinanceAdapter",
    "frankfurter": "gossamer.research_providers.FrankfurterAdapter",
    "eurostat": "gossamer.research_providers.EurostatAdapter",
    "bundesbank": "gossamer.research_providers.BundesbankAdapter",
    "bis": "gossamer.research_providers.BisAdapter",
    "coingecko": "gossamer.research_providers.CoinGeckoAdapter",
    "zenodo": "gossamer.research_providers.ZenodoAdapter",
    "semanticscholar": "gossamer.research_providers.SemanticScholarAdapter",
    "huggingface": "gossamer.research_providers.HuggingFaceAdapter",
    "huggingface-papers": "gossamer.research_providers.HuggingFacePapersAdapter",
    "overpass": "gossamer.research_providers.OverpassAdapter",
    "oldp": "gossamer.research_providers.OldpAdapter",
    "hudoc": "gossamer.research_providers.HudocAdapter",
    "govinfo": "gossamer.research_providers.GovInfoAdapter",
    "epo": "gossamer.research_providers.EpoOpsAdapter",
    "kipris": "gossamer.research_providers.KiprisAdapter",
    "patentsview": "gossamer.research_providers.PatentsViewAdapter",
    "lens": "gossamer.research_providers.LensAdapter",
    "google-patents": "gossamer.research_providers.GooglePatentsAdapter",
    "open-meteo": "gossamer.research_providers.OpenMeteoAdapter",
}


def _import_path(dotted: str) -> object:
    module_name, _, attr = dotted.rpartition(".")
    module = __import__(module_name, fromlist=[attr])
    return getattr(module, attr)


# Process-wide adapter instances, keyed by provider id. Adapter politeness
# (per-call gaps) and quota accounting live on the instance, so a fresh
# instance per call would make cross-call throttling a no-op (review B.4).
# The cache holds one instance per provider for the process lifetime;
# `reset_adapter_cache` drops them (tests, or after fork).
_ADAPTER_CACHE: Dict[str, object] = {}
_ADAPTER_CACHE_LOCK = threading.Lock()


def reset_adapter_cache() -> None:
    """Drop all cached adapter instances (see above)."""
    with _ADAPTER_CACHE_LOCK:
        _ADAPTER_CACHE.clear()


def _make_adapter(provider: str) -> object:
    """Return the shared domain adapter registered for *provider*.

    Instances are cached per provider id so rate-limit and quota state
    persists across calls instead of resetting on every query.
    """
    with _ADAPTER_CACHE_LOCK:
        cached = _ADAPTER_CACHE.get(provider)
        if cached is None:
            dotted = _service_provider_factory_path(provider)
            if dotted is None:
                raise ValueError(_service_unknown_provider_message(provider))
            cached = _import_path(dotted)()
            _ADAPTER_CACHE[provider] = cached
        return cached


def classify(query: str) -> Category:
    """Return the category with the most trigger-keyword hits in *query*.

    Matching uses word boundaries; the score is the number of distinct
    keywords matched, so a mixed query ("stock photos of bill murray") goes
    to the dominant topic instead of the first table entry. Ties keep the
    table order (scholarly > legal > financial > geo), which preserves the
    old first-hit behavior for single-topic queries. The ``general``
    category (no keywords) is the implicit fallback and is never matched
    directly.
    """
    # Scoring kernel in Rust (src/categories.rs); the name re-resolves
    # through the table below so descriptions/providers stay single-sourced
    # here. Pinned by tests/test_rust_parity_categories.py.
    name = _rust.classify_query(query or "")
    return _find_category(name) or DEFAULT_CATEGORY


# Public alias -- "resolve a query to its category".
resolve = classify


def _find_category(name: str) -> Optional[Category]:
    """Return the category named *name* (case-insensitive), or None."""
    key = (name or "").strip().lower()
    for category in CATEGORIES:
        if category.name.lower() == key:
            return category
    return None


def _category_for_provider(provider: str) -> Optional[Category]:
    """Return the category that owns *provider*, or None if unknown."""
    for category in CATEGORIES:
        if provider in category.providers:
            return category
    return None


# Every provider named across all categories, for "unknown provider" errors.
_ALL_PROVIDERS: Tuple[str, ...] = tuple(
    provider for category in CATEGORIES for provider in category.providers
)


def _parse_engine_results(raw: object) -> object:
    """Best-effort parse of a toolbox ``search_web`` JSON reply."""
    if isinstance(raw, str):
        import json

        try:
            return json.loads(raw)
        except (json.JSONDecodeError, TypeError):
            return {"raw": raw}
    return raw


def _search_multiple_scholarly(
    query: str,
    *,
    category: Optional[str],
    provider: Optional[str],
    providers,
    max_results: int,
    filter: Optional[str],
    select: Optional[str],
    title: Optional[str] = None,
    author: Optional[str] = None,
) -> dict:
    """Search an explicit scholarly provider list sequentially and merge IDs."""
    empty = {"query": query, "results": []}
    if provider is not None:
        return {
            **empty,
            "error": "use either provider= or providers=, not both",
        }
    if filter is not None or select is not None or title is not None or author is not None:
        return {
            **empty,
            "error": "OpenAlex filter/select/title/author options cannot be combined with providers=",
        }
    if not isinstance(providers, (list, tuple)) or not providers:
        return {**empty, "error": "providers= must be a non-empty list"}
    if any(not isinstance(item, str) or not item for item in providers):
        return {**empty, "error": "providers= entries must be non-empty provider ids"}
    requested = list(providers)
    if len(set(requested)) != len(requested):
        return {**empty, "error": "providers= cannot contain duplicate provider ids"}

    if category is not None:
        category_obj = _find_category(category)
        if category_obj is None:
            return {
                **empty,
                "category": category,
                "error": f"unknown category {category!r}",
            }
    else:
        owners = [_category_for_provider(item) for item in requested]
        if any(owner is None for owner in owners):
            unknown = [item for item, owner in zip(requested, owners) if owner is None]
            return {
                **empty,
                "providers": requested,
                "error": f"unknown provider(s): {', '.join(unknown)}",
            }
        owner_names = {owner.name for owner in owners if owner is not None}
        if len(owner_names) != 1:
            return {
                **empty,
                "providers": requested,
                "error": "all providers= entries must belong to the same category",
            }
        category_obj = _find_category(next(iter(owner_names)))

    if category_obj is None or category_obj.name != "scholarly" or category_obj.kind != "adapter":
        return {
            **empty,
            "category": category_obj.name if category_obj else category,
            "providers": requested,
            "error": "multi-provider merge is currently supported only for scholarly",
        }
    unavailable = [item for item in requested if not category_obj.has_provider(item)]
    if unavailable:
        return {
            **empty,
            "category": category_obj.name,
            "providers": requested,
            "available_providers": list(category_obj.providers),
            "error": f"provider(s) unavailable for scholarly: {', '.join(unavailable)}",
        }

    from gossamer.research_merge import merge_scholarly_records

    provider_records = []
    errors = []
    for item in requested:
        try:
            result = _make_adapter(item).search(query, max_results=max_results)
            if not isinstance(result, list):
                raise ValueError("provider returned a non-list result")
            provider_records.append((item, result))
        except Exception as exc:  # noqa: BLE001 - preserve partial provider results
            errors.append({"provider": item, "message": str(exc)})

    merged = merge_scholarly_records(provider_records)
    payload = {
        "query": query,
        "category": category_obj.name,
        "provider": None,
        "providers": requested,
        "available_providers": list(category_obj.providers),
        "provider_kind": category_obj.kind,
        "description": category_obj.description,
        "results": merged,
    }
    if errors:
        payload["provider_errors"] = errors
        payload["error"] = (
            "All requested providers failed"
            if not provider_records
            else "One or more requested providers failed"
        )
    return payload


def search_category(
    tb: object,
    query: str,
    category: Optional[str] = None,
    provider: Optional[str] = None,
    max_results: int = 5,
    filter: Optional[str] = None,
    select: Optional[str] = None,
    providers: Optional[List[str]] = None,
    title: Optional[str] = None,
    author: Optional[str] = None,
) -> dict:
    """Trigger **one** provider via *tb* for *query*.

    Resolution order (the caller keeps control -- there is no implicit
    fallback chain):

      1. ``category=<name>`` given            -> use that category directly.
      2. ``provider=<id>`` given (no category) -> use the category that owns
         that provider (reverse-resolved). The query is *not* reclassified.
      3. neither given                         -> classify *query* into a
         domain category and use its default provider.

    When a category is fixed, an explicit ``provider`` must belong to it;
    otherwise the category's default (first) provider is used.

    Parameters
    ----------
    tb : WebResearcherToolbox
        The toolbox facade; used for the engine search path.
    query : str
        The free-form search query / research topic.
    category : str, optional
        Force a domain category (e.g. ``scholarly``, ``legal``,
        ``financial``, ``geo``, ``general``). When given, the query is not
        reclassified.
    provider : str, optional
        Explicit provider to call. Given alone, its owning category is
        reverse-resolved; given with *category*, it must belong to that
        category. When omitted, the resolved category's default provider is
        used.
    max_results : int
        Maximum number of results to return.
    filter : str, optional
        OpenAlex-native filter expression. Valid only with provider='openalex'.
    select : str, optional
        OpenAlex-native field projection. Valid only with provider='openalex'.
    providers : list[str], optional
        Explicit list for sequential scholarly search/merge. Valid only for the
        scholarly category and mutually exclusive with provider=.

    Returns
    -------
    dict
        A normalized, JSON-serialisable payload naming the chosen category,
        the provider actually called, its available providers, and a list-valued
        ``results`` field. Failures add a top-level string ``error``.
    """
    if providers is not None:
        return _search_multiple_scholarly(
            query,
            category=category,
            provider=provider,
            providers=providers,
            max_results=max_results,
            filter=filter,
            select=select,
            title=title,
            author=author,
        )

    # Resolve the category: explicit, reverse-resolved from the provider, or
    # by classifying the query (only when the caller left both unspecified).
    if category is not None:
        category_obj = _find_category(category)
        if category_obj is None:
            return {
                "query": query,
                "category": category,
                "provider": provider,
                "available_categories": [c.name for c in CATEGORIES],
                "error": (
                    f"unknown category {category!r}; choose from: "
                    f"{', '.join(c.name for c in CATEGORIES)}"
                ),
                "results": [],
            }
    elif provider is not None:
        category_obj = _category_for_provider(provider)
        if category_obj is None:
            return {
                "query": query,
                "category": None,
                "provider": provider,
                "available_providers": list(_ALL_PROVIDERS),
                "error": (
                    f"unknown provider {provider!r}; choose from: "
                    f"{', '.join(_ALL_PROVIDERS)}"
                ),
                "results": [],
            }
    else:
        category_obj = classify(query)

    # Resolve the provider: explicit (validated) or the category default.
    if provider is None:
        provider = category_obj.default_provider
    elif not category_obj.has_provider(provider):
        return {
            "query": query,
            "category": category_obj.name,
            "provider": provider,
            "available_providers": list(category_obj.providers),
            "provider_kind": category_obj.kind,
            "error": (
                f"provider {provider!r} is not available for category "
                f"{category_obj.name!r}; choose from: "
                f"{', '.join(category_obj.providers)}"
            ),
            "results": [],
        }

    if (filter is not None or select is not None or title is not None or author is not None) and provider != "openalex":
        return {
            "query": query,
            "category": category_obj.name,
            "provider": provider,
            "available_providers": list(category_obj.providers),
            "provider_kind": category_obj.kind,
            "error": "OpenAlex filter/select/title/author options require provider='openalex'",
            "results": [],
        }

    error = None
    metadata = {}
    try:
        if category_obj.kind == "adapter":
            adapter = _make_adapter(provider)
            if provider == "openalex" and (filter is not None or select is not None or title is not None or author is not None):
                native_kwargs = {}
                if filter is not None:
                    native_kwargs["filter"] = filter
                if select is not None:
                    native_kwargs["select"] = select
                if title is not None:
                    native_kwargs["title"] = title
                if author is not None:
                    native_kwargs["author"] = author
                provider_result = adapter.search(
                    query, max_results=max_results, **native_kwargs,
                )
            else:
                provider_result = adapter.search(query, max_results=max_results)
        else:
            provider_result = _parse_engine_results(
                tb.search_web(query, max_results=max_results, provider=provider)
            )

        if isinstance(provider_result, list):
            results = provider_result
        elif isinstance(provider_result, dict):
            candidate_results = provider_result.get("results")
            results = candidate_results if isinstance(candidate_results, list) else []
            error = provider_result.get("error")
            metadata = {
                key: value
                for key, value in provider_result.items()
                if key not in {"results", "error"}
            }
            if error is None and not isinstance(candidate_results, list):
                error = f"{provider} returned an invalid result payload"
        else:
            results = []
            error = f"{provider} returned an invalid result payload"
    except Exception as exc:  # noqa: BLE001 - surface as result, never raise
        results = []
        error = f"{provider} search failed: {exc}"

    payload = {
        "query": query,
        "category": category_obj.name,
        "provider": provider,
        "available_providers": list(category_obj.providers),
        "provider_kind": category_obj.kind,
        "description": category_obj.description,
        **metadata,
        "results": results,
    }
    if error is not None:
        payload["error"] = str(error)
    return payload

_FACTORY_PATHS = {
    "openalex": "gossamer.research_providers.OpenAlexAdapter",
    "crossref": "gossamer.research_providers.CrossrefAdapter",
    "arxiv": "gossamer.research_providers.ArxivAdapter",
    "courtlistener": "gossamer.research_providers.CourtListenerAdapter",
    "ecfr": "gossamer.research_providers.EcfrAdapter",
    "federalregister": "gossamer.research_providers.FederalRegisterAdapter",
    "alphavantage": "gossamer.research_providers.AlphaVantageAdapter",
    "yahoo": "gossamer.research_providers.YahooFinanceAdapter",
    "frankfurter": "gossamer.research_providers.FrankfurterAdapter",
    "eurostat": "gossamer.research_providers.EurostatAdapter",
    "bundesbank": "gossamer.research_providers.BundesbankAdapter",
    "bis": "gossamer.research_providers.BisAdapter",
    "coingecko": "gossamer.research_providers.CoinGeckoAdapter",
    "zenodo": "gossamer.research_providers.ZenodoAdapter",
    "semanticscholar": "gossamer.research_providers.SemanticScholarAdapter",
    "huggingface": "gossamer.research_providers.HuggingFaceAdapter",
    "huggingface-papers": "gossamer.research_providers.HuggingFacePapersAdapter",
    "overpass": "gossamer.research_providers.OverpassAdapter",
    "oldp": "gossamer.research_providers.OldpAdapter",
    "hudoc": "gossamer.research_providers.HudocAdapter",
    "govinfo": "gossamer.research_providers.GovInfoAdapter",
    "epo": "gossamer.research_providers.EpoOpsAdapter",
    "kipris": "gossamer.research_providers.KiprisAdapter",
    "patentsview": "gossamer.research_providers.PatentsViewAdapter",
    "lens": "gossamer.research_providers.LensAdapter",
    "google-patents": "gossamer.research_providers.GooglePatentsAdapter",
    "open-meteo": "gossamer.research_providers.OpenMeteoAdapter",
}


def _service_provider_factory_path(provider):
    return _FACTORY_PATHS.get(provider)


def _service_unknown_provider_message(provider):
    return f"no adapter registered for provider {provider!r}"

# >>> rust-anything: research-service-rs is on. `rust-anything disable ../rust/research-service-rs` removes this block.
def _rust_anything_research_service_rs():
    import importlib
    import os
    import sys
    mode = os.environ.get("RUST_ANYTHING_MODE")
    if mode == "old" or os.environ.get("RUST_ANYTHING_UNIT_RESEARCH_SERVICE") == "original":
        return
    at = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../rust/research-service-rs/python"))
    sys.path.insert(0, at)
    try:
        native = importlib.import_module("research_service_rs")
    except ImportError:
        if mode == "new":
            raise
        return
    finally:
        sys.path.remove(at)
    globals().update({name: getattr(native, name) for name in ["_service_provider_factory_path", "_service_unknown_provider_message"]})


_rust_anything_research_service_rs()
del _rust_anything_research_service_rs
# <<< rust-anything: research-service-rs
