"""Self-contained resource extraction for stored content.

When a page or document is stored as markdown, the markdown frequently
references images by URL. Two things happen depending on the source:

* **HTML pages** keep ``![alt](url)`` image refs in their markdown (and,
  via ``_absolutize_markdown_links``, those URLs are already absolute).
* **PDF / office converters drop images from the markdown** -- it has no
  image refs even when the source contains figures (PDF rasters are
  recoverable via ``extract_image_bytes`` and wired in by
  ``DocumentExtractor`` when ``include_images=True``).

This module makes stored markdown fully self-contained by downloading those
images into a sibling ``<stem>.files/`` directory (next to the stored
``<stem>.md``) and rewriting the markdown to point at the local copies.

Two entry points, both sharing the same download/store/rewrite machinery:

* :meth:`ResourceStore.extract` -- pulls every ``![...](url)`` ref found in
  the markdown (URLs resolved against ``base_url``). Covers HTML and any
  document whose converter kept image refs.
* :meth:`ResourceStore.extract_embedded` -- for formats (notably PDF) whose
  converter drops images: hand it the raw image bytes and it writes them and
  appends a "Figures" section linking each, since there is no ref in the
  markdown to rewrite.

All network access goes through an injectable ``httpx`` client (a lazy
module-level client is used by default), so the module is fully testable
offline. Downloads honour the SSRF policy via :func:`validate_public_url`.
"""

from __future__ import annotations

import hashlib
import logging
import re
from pathlib import Path
from urllib.parse import urljoin

import httpx
from gossamer import _core as _rust
from gossamer.ssrf import validate_public_url, SsrfBlockedError

logger = logging.getLogger(__name__)

# Lazy, process-wide default client -- created on first use so importing this
# module (and the offline tests that inject a fake client) never open a socket.
_DEFAULT_CLIENT: httpx.Client | None = None


def _default_client() -> httpx.Client:
    """Return a lazily-created, shared :class:`httpx.Client`` (module-scoped)."""
    global _DEFAULT_CLIENT
    if _DEFAULT_CLIENT is None:
        _DEFAULT_CLIENT = httpx.Client(follow_redirects=True, timeout=30.0)
    return _DEFAULT_CLIENT


# Any inline image ref (absolute OR relative), optional ``"title"``.
_MD_IMG_ANY_RE = re.compile(
    r"!\[([^\]]*)\]\(\s*([^)\s\"']+)(?:\s+\"([^\"]*)\")?\s*\)"
)

# Known image suffix -> canonical on-disk suffix (normalize .jpeg -> .jpg).
_IMAGE_EXTS = {
    ".png": "png",
    ".jpg": "jpg",
    ".jpeg": "jpg",
    ".gif": "gif",
    ".webp": "webp",
    ".bmp": "bmp",
    ".svg": "svg",
    ".tiff": "tiff",
    ".tif": "tiff",
}

# Magic-byte prefixes -> canonical suffix. Checked first so an image served
# without a usable extension / content-type still lands with the right name.
_MAGIC_TO_EXT = {
    b"\x89PNG\r\n\x1a\n": "png",
    b"\xff\xd8\xff": "jpg",
    b"GIF87a": "gif",
    b"GIF89a": "gif",
    b"\x42\x4d": "bmp",
}

_DEFAULT_MAX_BYTES = 8 * 1024 * 1024
_DEFAULT_TIMEOUT = 30.0
_DEFAULT_MAX_IMAGES = 200


def _detect_ext_from_magic(data: bytes) -> str | None:
    """Return a canonical image suffix from magic bytes, else ``None``."""
    return _service_detect_ext_from_magic(data)


def _detect_ext_from_content_type(ctype: str) -> str | None:
    # First fallible expression runs here so exotic inputs raise exactly
    # as before; the mapping itself lives in Rust (src/cacheutils.rs).
    probe = (ctype or "")
    if probe and not isinstance(probe, str):
        probe.split(";")  # noqa: B018 - intentional type gate
        return None  # unreachable
    return _rust.resource_ext_from_content_type(
        probe if isinstance(probe, str) else "")


def _safe_name(base: str, ext: str) -> str:
    # Type gates first (identical errors); rendering in Rust.
    if not isinstance(base, str):
        re.sub(r"[^A-Za-z0-9._-]+", "-", base)  # noqa: B018 - gate
    ext_s = ext if isinstance(ext, str) else ("" if not ext else str(ext))
    return _rust.resource_safe_name(base, ext_s)


class ResourceStore:
    """Download image references (and injected embedded images) into a
    ``<stem>.files/`` sibling directory and rewrite the markdown to point at
    the local copies, returning a manifest describing what happened."""

    def __init__(
        self,
        *,
        headers: dict | None = None,
        client: httpx.Client | None = None,
        timeout: float = _DEFAULT_TIMEOUT,
        max_bytes: int = _DEFAULT_MAX_BYTES,
        max_images: int = _DEFAULT_MAX_IMAGES,
    ) -> None:
        self._headers = headers
        # Fall back to the shared lazy client when none is injected (the
        # default construction path); tests inject a fake client instead.
        self._client = client if client is not None else _default_client()
        self._timeout = timeout
        self._max_bytes = max_bytes
        self._max_images = max_images

    # -- public API ---------------------------------------------------------

    def extract(
        self,
        *,
        markdown: str,
        base_url: str,
        out_dir: Path,
        stem: str,
    ) -> dict:
        """Rewrite every ``![...](url)`` ref in *markdown* to a local copy.

        URLs are resolved against *base_url* (already-absolute URLs pass
        through). Images are written to ``<out_dir>/<stem>.files/`` and the
        markdown body is rewritten to reference them relatively. Returns a
        manifest with the rewritten ``markdown`` so the caller can persist it.

        The ``<stem>.files/`` directory is created lazily -- only when the
        first image is written -- so content with no image refs leaves no
        empty resource folder behind.
        """
        files_dir = Path(out_dir) / f"{stem}.files"
        seen_url: dict[str, str] = {}
        seen_hash: dict[str, str] = {}
        refs = _service_extract_image_refs(markdown, base_url)
        resolutions = {}
        for reference in refs:
            if not reference["resolvable"]:
                continue
            url = reference["resolved"]
            if url not in resolutions:
                resolutions[url] = self._store_url(
                    url, files_dir, seen_url, seen_hash,
                )
        plan = _service_rewrite_image_refs(refs, markdown, stem, resolutions)
        return {
            "markdown": plan["markdown"],
            "dir": str(files_dir),
            "stem": stem,
            "referenced": plan["referenced"],
            "files": plan["files"],
            "skipped": plan["skipped"],
        }

    def extract_embedded(
        self,
        *,
        markdown: str,
        out_dir: Path,
        stem: str,
        images: list[dict],
    ) -> dict:
        """Write *images* (``{data, filename?}``) that are *not* referenced in
        *markdown* into ``<stem>.files/`` and append a "Figures" section
        linking each. Used for formats whose converter dropped the images.

        Lazy: with no *images* supplied, no folder is created and the
        markdown is returned unchanged.
        """
        files_dir = Path(out_dir) / f"{stem}.files"
        plan = _service_embedded_figures(markdown, stem, images)
        for fname in plan["written"]:
            # Payload bytes are re-read from the caller's image list below.
            pass
        for img in images:
            data = img.get("data")
            if not data:
                continue
            ext = img.get("ext") or _detect_ext_from_magic(data) or "img"
            ext = _IMAGE_EXTS.get("." + ext, ext)
            fname = img.get("filename") or _safe_name(
                f"figure-{images.index(img) + 1}", ext
            )
            self._write_bytes(files_dir, fname, data)
        return {
            "markdown": plan["markdown"],
            "dir": str(files_dir),
            "stem": stem,
            "referenced": 0,
            "embedded": plan["embedded"],
            "files": plan["files"],
            "skipped": [],
        }

    # -- internals ----------------------------------------------------------

    def _store_url(
        self, url: str, files_dir: Path,
        seen_url: dict[str, str], seen_hash: dict[str, str],
    ) -> str | None:
        if not url.startswith(("http://", "https://", "ftp://")):
            return None
        try:
            validate_public_url(url)
        except SsrfBlockedError:
            return None
        if url in seen_url:
            return seen_url[url]
        try:
            resp = self._client.get(
                url, headers=self._headers, timeout=self._timeout,
                follow_redirects=True,
            )
        except httpx.RequestError as e:
            logger.debug("ResourceStore download failed for %s: %s", url, e)
            return None
        except Exception as e:  # noqa: BLE001 - never let one asset fail a store
            logger.debug("ResourceStore download error for %s: %s", url, e)
            return None
        if resp.status_code >= 400:
            return None
        data = resp.content
        try:
            decision = _service_store_url_decision(
                url,
                resp.headers.get("content-type", ""),
                data,
                self._max_bytes,
                list(seen_hash.values()),
            )
        except Exception:  # noqa: BLE001 - one asset must not fail the store
            return None
        if not decision:
            return None
        digest = decision["digest"]
        if digest in seen_hash:
            return seen_hash[digest]
        candidate = decision["filename"]
        self._write_bytes(files_dir, candidate, data)
        seen_url[url] = candidate
        seen_hash[digest] = candidate
        return candidate

    @staticmethod
    def _write_bytes(files_dir: Path, fname: str, data: bytes) -> None:
        try:
            _service_write_resource_bytes(str(files_dir), fname, data)
        except OSError as e:
            logger.debug("ResourceStore write failed for %s: %s", fname, e)

def _service_detect_ext_from_magic(data):
    for magic, ext in _MAGIC_TO_EXT.items():
        if data[: len(magic)] == magic:
            return ext
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "webp"
    return None

def _service_store_url_decision(url, content_type, data, max_bytes, seen_filenames):
    if not str(url).startswith(("http://", "https://", "ftp://")):
        return None
    try:
        validate_public_url(url)
    except SsrfBlockedError:
        return None
    if not data or len(data) > max_bytes:
        return None
    detected = _detect_ext_from_content_type(content_type) or _detect_ext_from_magic(data)
    if not detected:
        return None
    ext = _IMAGE_EXTS.get("." + str(detected).lower())
    if ext is None:
        return None
    digest = hashlib.sha256(data).hexdigest()[:12]
    base = url.rstrip("/").rsplit("/", 1)[-1]
    stem = base.rsplit(".", 1)[0] if "." in base else base
    stem = stem or "image"
    candidate = _safe_name(stem, ext)
    index = 1
    while candidate in seen_filenames:
        candidate = f"{stem}-{index}-{digest}.{ext}"
        index += 1
    return {"filename": candidate, "digest": digest}


def _service_write_resource_bytes(files_dir, filename, data):
    directory = Path(files_dir)
    directory.mkdir(parents=True, exist_ok=True)
    (directory / filename).write_bytes(data)

# >>> rust-anything: resource-store-rs is on. `rust-anything disable ../rust/resource-store-rs` removes this block.
def _rust_anything_resource_store_rs():
    import importlib
    import os
    import sys
    mode = os.environ.get("RUST_ANYTHING_MODE")
    if mode == "old" or os.environ.get("RUST_ANYTHING_UNIT_RESOURCE_STORE") == "original":
        return
    at = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../rust/resource-store-rs/python"))
    sys.path.insert(0, at)
    try:
        native = importlib.import_module("resource_store_rs")
    except ImportError:
        if mode == "new":
            raise
        return
    finally:
        sys.path.remove(at)
    globals().update({name: getattr(native, name) for name in ["_service_detect_ext_from_magic", "_service_store_url_decision", "_service_write_resource_bytes"]})


_rust_anything_resource_store_rs()
del _rust_anything_resource_store_rs
# <<< rust-anything: resource-store-rs

def _service_extract_image_refs(markdown, base_url):
    refs = []
    for match in _MD_IMG_ANY_RE.finditer(markdown):
        target = match.group(2)
        resolvable = not (
            target.startswith("./") or target.startswith("#")
        ) and not target.startswith(("mailto:", "tel:", "data:", "javascript:"))
        if not resolvable:
            resolved = None
        elif target.startswith(("http://", "https://", "ftp://")):
            resolved = target
        else:
            resolved = urljoin(base_url, target)
        refs.append({
            "whole": match.group(0),
            "alt": match.group(1),
            "target": target,
            "title": match.group(3),
            "resolved": resolved,
            "resolvable": resolvable,
        })
    return refs


def _service_rewrite_image_refs(refs, markdown, stem, resolutions):
    rewritten = markdown
    skipped = []
    count = 0
    files = []
    for reference in refs:
        if not reference["resolvable"]:
            continue
        url = reference["resolved"]
        local = resolutions.get(url)
        if local is None:
            skipped.append({"url": url, "reason": "skipped"})
            continue
        rel = f"./{stem}.files/{local}"
        if reference["title"]:
            replacement = f'![{reference["alt"]}]({rel} "{reference["title"]}")'
        else:
            replacement = f'![{reference["alt"]}]({rel})'
        rewritten = rewritten.replace(reference["whole"], replacement, 1)
        count += 1
        name = f"{stem}.files/{local}"
        if name not in files:
            files.append(name)
    return {
        "markdown": rewritten,
        "referenced": count,
        "files": sorted(files),
        "skipped": skipped,
    }

def _service_embedded_figures(markdown, stem, images):
    injected = []
    written = []
    for idx, img in enumerate(images, start=1):
        data = img.get("data")
        if not data:
            continue
        ext = img.get("ext") or _detect_ext_from_magic(data) or "img"
        ext = _IMAGE_EXTS.get("." + ext, ext)
        fname = img.get("filename") or _safe_name(f"figure-{idx}", ext)
        if fname not in written:
            written.append(fname)
        injected.append((idx, fname))
    md = markdown or ""
    if injected:
        md = md.rstrip() + "\n\n" + "## Figures\n\n"
        for idx, fname in injected:
            md += f"![figure {idx}](./{stem}.files/{fname})\n\n"
    return {
        "markdown": md,
        "embedded": len(injected),
        "files": sorted(f"{stem}.files/{p}" for p in written),
        "written": written,
    }

