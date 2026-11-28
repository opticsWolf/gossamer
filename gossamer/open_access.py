"""DOI normalization and open-access location lookup (OpenAlex + Unpaywall)."""

from __future__ import annotations

import json
import re
from urllib.parse import quote, unquote, urlsplit

import httpx

from gossamer.env import getenv as _env_get
from gossamer.research_providers import OpenAlexAdapter
from gossamer.search_providers import ProviderRateLimitError, retry_after_seconds

UNPAYWALL_BASE = "https://api.unpaywall.org/v2"

_DOI_RE = re.compile(r"^10\.\d{4,9}/\S+$", re.IGNORECASE)
_DOI_HOSTS = {"doi.org", "www.doi.org", "dx.doi.org"}


def normalize_doi(value: str) -> str:
    """Normalize a bare DOI, ``doi:`` value, or DOI resolver URL."""
    return _service_normalize_doi(value)



def _oa_candidate(location: dict, *, is_best: bool, work_is_oa: bool) -> dict | None:
    return _service_oa_candidate(location, is_best, work_is_oa)


def _unpaywall_candidate(location: dict, *, is_best: bool) -> dict | None:
    return _service_unpaywall_candidate(location, is_best)


def fetch_unpaywall(doi: str, email: str, timeout: float = 20.0) -> dict:
    """Fetch one Unpaywall v2 record; maps HTTP errors to typed failures."""
    url = f"{UNPAYWALL_BASE}/{quote(doi, safe='')}"
    try:
        response = httpx.get(url, params={"email": email}, timeout=timeout)
        response.raise_for_status()
    except httpx.HTTPStatusError as exc:
        status = exc.response.status_code if exc.response is not None else 0
        if status == 429:
            raise ProviderRateLimitError(
                "unpaywall", 429,
                retry_after=retry_after_seconds(exc),
                message="Unpaywall rate limit (HTTP 429); back off before retrying.",
            ) from exc
        raise
    payload = response.json()
    if not isinstance(payload, dict):
        raise ValueError("Unpaywall API returned a non-object JSON response")
    return payload


def unpaywall_candidates(payload: dict) -> tuple[list[dict], dict]:
    candidates, work = _service_unpaywall_candidates(payload)
    return candidates, work


class OpenAccessLocator:
    """Resolve a DOI to inspectable OA locations; never downloads.

    OpenAlex is queried first. When it yields no usable candidate (or fails)
    and ``GOSSAMER_UNPAYWALL_EMAIL`` is configured, Unpaywall v2 is queried as
    an opt-in fallback; without an email it is skipped without a request.
    """

    def __init__(self, adapter_factory=OpenAlexAdapter, unpaywall_email=None, unpaywall_fetcher=None):
        self._adapter_factory = adapter_factory
        email = unpaywall_email if unpaywall_email is not None else _env_get("GOSSAMER_UNPAYWALL_EMAIL", "")
        self._unpaywall_email = email.strip() if isinstance(email, str) else ""
        self._unpaywall_fetcher = unpaywall_fetcher or fetch_unpaywall

    def _query_unpaywall(self, normalized: str) -> tuple[list[dict], dict, dict | None]:
        """Query Unpaywall when an email is configured; never raises."""
        if not self._unpaywall_email:
            return [], {}, None
        try:
            payload = self._unpaywall_fetcher(normalized, self._unpaywall_email)
            candidates, work = unpaywall_candidates(payload)
            return candidates, work, None
        except ProviderRateLimitError as exc:
            return [], {}, {"code": "rate_limited", "message": str(exc)}
        except httpx.HTTPStatusError as exc:
            status = exc.response.status_code if exc.response is not None else 0
            code = "rate_limited" if status == 429 else "provider_error"
            return [], {}, {"code": code, "message": str(exc)}
        except Exception as exc:  # noqa: BLE001 - fallback failures stay advisory
            return [], {}, {"code": "provider_error", "message": str(exc)}

    def locate(self, doi: str) -> dict:
        try:
            normalized = normalize_doi(doi)
        except ValueError as exc:
            return {
                "doi": doi,
                "status": "error",
                "error": {"code": "invalid_doi", "message": str(exc)},
                "candidates": [],
            }

        records: list[dict] = []
        error: dict | None = None
        include_unpaywall_error = False
        try:
            records = self._adapter_factory().fetch_by_doi(normalized)
        except ProviderRateLimitError as exc:
            error = {"code": "rate_limited", "message": str(exc)}
            include_unpaywall_error = True
        except httpx.HTTPStatusError as exc:
            status = exc.response.status_code if exc.response is not None else 0
            error = {
                "code": "rate_limited" if status == 429 else "provider_error",
                "message": str(exc),
            }
        except Exception as exc:  # noqa: BLE001 - surface provider failures as data
            error = {"code": "provider_error", "message": str(exc)}

        fallback_candidates: list[dict] = []
        fallback_work: dict = {}
        fallback_error: dict | None = None
        need_fallback = error is not None or not records
        invalid_message = ""
        if records and error is None:
            record = records[0]
            try:
                raw = json.loads(record.get("raw") or "{}")
            except (TypeError, json.JSONDecodeError) as exc:
                invalid_message = str(exc)
            else:
                open_access = raw.get("open_access") or {}
                work_is_oa = bool(open_access.get("is_oa"))
                best = raw.get("best_oa_location")
                locations = raw.get("locations") or []
                ordered: list[tuple[dict, bool]] = []
                if isinstance(best, dict):
                    ordered.append((best, True))
                if isinstance(locations, list):
                    ordered.extend((item, False) for item in locations)
                urls: set[str] = set()
                for location, is_best in ordered:
                    candidate = _oa_candidate(
                        location, is_best=is_best, work_is_oa=work_is_oa
                    )
                    if candidate is not None and candidate["url"] not in urls:
                        urls.add(candidate["url"])
                        break
                else:
                    need_fallback = True
        if need_fallback:
            fallback_candidates, fallback_work, fallback_error = self._query_unpaywall(
                normalized
            )

        return _service_locate_result(
            normalized,
            records,
            error,
            fallback_candidates,
            fallback_work,
            fallback_error,
            bool(self._unpaywall_email),
            include_unpaywall_error,
            invalid_message,
        )


def _service_normalize_doi(value):
    if not isinstance(value, str):
        raise ValueError("DOI must be a string")
    doi = value.strip()
    if doi.lower().startswith("doi:"):
        doi = doi[4:].strip()
    else:
        parsed = urlsplit(doi)
        if (parsed.scheme.lower() in {"http", "https"}
                and (parsed.hostname or "").lower() in _DOI_HOSTS):
            if parsed.query or parsed.fragment:
                raise ValueError("DOI resolver URLs must not include a query or fragment")
            doi = unquote(parsed.path.lstrip("/"))
    if not _DOI_RE.fullmatch(doi):
        raise ValueError("expected a DOI such as 10.1234/example")
    return doi.lower()

def _service_locate_result(
    doi,
    records,
    openalex_error,
    fallback_candidates,
    fallback_work,
    unpaywall_error,
    unpaywall_enabled,
    include_unpaywall_error,
    invalid_record_message,
):
    """Pure fallback for the Rust locator envelope (wheel without oracle shims)."""
    sources = ["openalex", "unpaywall"] if unpaywall_enabled else ["openalex"]

    def fallback_hit(provider_errors=None):
        out = {
            "doi": doi,
            "provider": "unpaywall",
            "sources": ["openalex", "unpaywall"],
            "status": "open_access",
            "work": fallback_work,
            "candidates": fallback_candidates,
        }
        if provider_errors is not None:
            out["provider_errors"] = provider_errors
        return out

    if openalex_error is not None:
        if fallback_candidates:
            message = (
                openalex_error.get("message", "")
                if isinstance(openalex_error, dict)
                else ""
            )
            return fallback_hit([{"provider": "openalex", "message": message}])
        record = {
            "code": (
                openalex_error.get("code", "provider_error")
                if isinstance(openalex_error, dict)
                else "provider_error"
            ),
            "message": (
                openalex_error.get("message", "")
                if isinstance(openalex_error, dict)
                else ""
            ),
        }
        if include_unpaywall_error and unpaywall_error is not None:
            record["unpaywall"] = unpaywall_error
        return {
            "doi": doi,
            "provider": "openalex",
            "sources": sources,
            "status": "error",
            "error": record,
            "candidates": [],
        }

    record = records[0] if records else None
    if record is None:
        if fallback_candidates:
            return fallback_hit()
        return {
            "doi": doi,
            "provider": "openalex",
            "sources": sources,
            "status": "not_found",
            "candidates": [],
        }

    try:
        raw = json.loads(record.get("raw") or "{}")
        if not isinstance(raw, dict):
            raise ValueError("provider raw record must be an object")
    except (TypeError, ValueError, json.JSONDecodeError):
        return {
            "doi": doi,
            "provider": "openalex",
            "status": "error",
            "error": {
                "code": "invalid_provider_record",
                "message": invalid_record_message,
            },
            "candidates": [],
        }

    open_access = raw.get("open_access") or {}
    work_is_oa = bool(open_access.get("is_oa"))
    best = raw.get("best_oa_location")
    locations = raw.get("locations") or []
    ordered = []
    if isinstance(best, dict):
        ordered.append((best, True))
    if isinstance(locations, list):
        ordered.extend((item, False) for item in locations)
    candidates = []
    seen = set()
    for location, is_best in ordered:
        candidate = _oa_candidate(location, is_best=is_best, work_is_oa=work_is_oa)
        if candidate is None:
            continue
        url = candidate.get("url") or ""
        if url in seen:
            continue
        seen.add(url)
        candidates.append(candidate)

    def work(extra=None):
        source = extra if isinstance(extra, dict) else {}
        return {
            "id": record.get("id"),
            "title": record.get("title") or source.get("title"),
            "url": record.get("url"),
            "published": record.get("published") or source.get("published"),
            "is_oa": work_is_oa or extra is not None,
            "oa_status": open_access.get("oa_status") or source.get("oa_status"),
        }

    if candidates:
        return {
            "doi": doi,
            "provider": "openalex",
            "sources": ["openalex"],
            "status": "open_access",
            "work": work(),
            "candidates": candidates,
        }
    if fallback_candidates:
        merged = list(candidates)
        urls = set(seen)
        for item in fallback_candidates:
            url = item.get("url") or "" if isinstance(item, dict) else ""
            if url not in urls:
                urls.add(url)
                merged.append(item)
        return {
            "doi": doi,
            "provider": "unpaywall",
            "sources": ["openalex", "unpaywall"],
            "status": "open_access",
            "work": work(fallback_work),
            "candidates": merged,
        }
    status = "open_access_no_location" if work_is_oa else "closed_access"
    return {
        "doi": doi,
        "provider": "openalex",
        "sources": sources,
        "status": status,
        "work": work(),
        "candidates": [],
    }


# >>> rust-anything: open-access-rs is on. `rust-anything disable ../rust/open-access-rs` removes this block.
def _rust_anything_open_access_rs():
    import importlib
    import os
    import sys
    mode = os.environ.get("RUST_ANYTHING_MODE")
    if mode == "old" or os.environ.get("RUST_ANYTHING_UNIT_OPEN_ACCESS") == "original":
        return
    at = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../rust/open-access-rs/python"))
    sys.path.insert(0, at)
    try:
        native = importlib.import_module("open_access_rs")
    except ImportError:
        if mode == "new":
            raise
        return
    finally:
        sys.path.remove(at)
    globals().update({name: getattr(native, name) for name in ["_service_normalize_doi", "_service_locate_result"]})


_rust_anything_open_access_rs()
del _rust_anything_open_access_rs
# <<< rust-anything: open-access-rs

def _service_oa_candidate(location, is_best, work_is_oa):
    if not isinstance(location, dict):
        return None
    location_is_oa = location.get("is_oa")
    if location_is_oa is False or (location_is_oa is None and not work_is_oa):
        return None
    pdf_url = location.get("pdf_url")
    landing_page_url = location.get("landing_page_url")
    url = pdf_url or landing_page_url
    if not isinstance(url, str) or not url.strip():
        return None
    source = location.get("source")
    if isinstance(source, dict):
        source_name = source.get("display_name")
        source_id = source.get("id")
    else:
        source_name = source if isinstance(source, str) else None
        source_id = None
    return {
        "url": url,
        "kind": "pdf" if pdf_url else "landing_page",
        "pdf_url": pdf_url,
        "landing_page_url": landing_page_url,
        "source": source_name,
        "source_id": source_id,
        "is_oa": location_is_oa if location_is_oa is not None else work_is_oa,
        "license": location.get("license"),
        "version": location.get("version"),
        "is_best": is_best,
    }


def _service_unpaywall_candidate(location, is_best):
    if not isinstance(location, dict):
        return None
    pdf_url = location.get("url_for_pdf") or location.get("pdf_url")
    landing = (
        location.get("url_for_landing_page")
        or location.get("landing_page_url")
        or location.get("url")
    )
    url = pdf_url or landing
    if not isinstance(url, str) or not url.strip():
        return None
    source = location.get("source")
    source_name = source.get("display_name") if isinstance(source, dict) else (
        source if isinstance(source, str) else None
    )
    if not source_name:
        source_name = location.get("endpoint_label") or location.get("host_type")
    return {
        "url": url,
        "kind": "pdf" if pdf_url else "landing_page",
        "pdf_url": pdf_url,
        "landing_page_url": landing,
        "source": source_name,
        "source_id": None,
        "is_oa": True,
        "license": location.get("license"),
        "version": location.get("version"),
        "is_best": is_best,
    }


def _service_unpaywall_candidates(payload):
    best = payload.get("best_oa_location")
    locations = payload.get("oa_locations") or []
    ordered = []
    if isinstance(best, dict):
        ordered.append((best, True))
    if isinstance(locations, list):
        ordered.extend((item, False) for item in locations)
    candidates = []
    seen = set()
    for location, is_best in ordered:
        candidate = _service_unpaywall_candidate(location, is_best=is_best)
        if candidate is None or candidate["url"] in seen:
            continue
        seen.add(candidate["url"])
        candidates.append(candidate)
    work = {
        "id": None,
        "title": payload.get("title"),
        "url": payload.get("doi_url"),
        "published": payload.get("published_date"),
        "is_oa": bool(payload.get("is_oa", bool(candidates))),
        "oa_status": payload.get("oa_status"),
    }
    return candidates, work

