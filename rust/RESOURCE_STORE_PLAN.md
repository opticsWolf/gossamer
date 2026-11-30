# Resource store and image extraction — implementation plan

Status: **implemented on `main`, not yet released**
Written: 2026-11-30 on `main` at `4f79636` (`gossamer-web 0.13.1`)
Scope owner: Rust CLI/MCP + `gossamer::resourcestore`
Target release: **0.14.0** (new user-visible behavior; not a patch)
Related: [PORT.md](PORT.md), [DECISIONS.md](DECISIONS.md), [REMAINING_PORT_PLAN.md](REMAINING_PORT_PLAN.md)

## Implementation status

| Phase | Status |
| --- | --- |
| 0 — contract/tests | done (unit + integration coverage) |
| 1 — ResourceStore executor | done |
| 2 — secure binary fetch | done (`fetch_public_binary`) |
| 3 — PDF embedded images | done (PNG, 200 cap) |
| 4 — Markdown image refs | done |
| 5 — URL naming + HTML store | done (`inspect --store-dir`; MCP `store_dir`) |
| 6 — docs/schema/ADR | done (ADR-027) |
| 7 — release | pending explicit release go-ahead |

Deviations from the original draft:

- PDF figures are always encoded as PNG with `PdfImage::to_png_bytes()`, matching
  Python's `extract_image_bytes()`. The draft's JPEG branch is not used.
- `skipped` details are returned by the Rust executor for diagnostics but are
  not added to the CLI/MCP manifest, preserving the Python manifest shape.
- HTML stores are exposed by the Rust CLI/MCP as `--store-dir` / `store_dir`;
  `structured=true` still takes precedence and ignores it.
- `ftp://` remains accepted by the pure filename decision but is skipped by the
  HTTP(S) transport.

## 1. Executive summary

The Rust `extract --store --include-images` path advertises PDF figure
persistence but does not write image files. `stored.resources` is hard-coded to
an empty manifest, and `store=True` never downloads image references from
stored Markdown. The installed `gossamer` and `gossamer-mcp` commands therefore
lose assets that the Python oracle saves.

The deterministic resource helpers already exist in `gossamer::resourcestore`
and are exercised by the Python API through `rust/resource-store-rs`. What is
missing is a Rust executor that fetches, writes, deduplicates, and reports
resources, plus the call-site wiring in `extract`.

This plan closes that gap with Python parity as the acceptance bar:

1. freeze the contract and add red tests;
2. add a core `ResourceStore` executor and safe writes;
3. extract embedded PDF rasters;
4. download and rewrite Markdown image references;
5. align URL-derived store names and the HTML inspect surface;
6. update docs/schema/ADR and release as `0.14.0`.

Python remains the oracle. Do not delete or rewrite the Python implementation
as part of this work.

## 2. Pre-implementation state (verified 2026-11-30)

### 2.1 What works

- `gossamer::resourcestore` owns the pure decisions:
  - `detect_ext_from_magic()`;
  - `store_url_decision()`;
  - `image_refs()`;
  - `rewrite_image_refs()`;
  - `embedded_figures()`.
- `rust/resource-store-rs` exposes those helpers (plus
  `service_write_resource_bytes`) to Python.
- The Python `ResourceStore` and `DocumentExtractor` implement the full
  behavior:
  - `gossamer/resource_store.py:116` — `ResourceStore`;
  - `gossamer/document.py:720` — `_store_document`;
  - `gossamer/document.py:808` — `_pdf_embedded_images`;
  - `gossamer/document.py:851` — `_store_resources`.
- PDF support is available in the pinned `pdf_oxide 0.3.78`:
  - `PdfDocument::page_count()`;
  - `PdfDocument::extract_images(page)`;
  - `PdfImage::save_as_png()` / `save_as_jpeg()`;
  - `ImageData::{Jpeg, Raw}`.

### 2.2 What was missing in Rust

`rust/core/src/frontend/units/extract.rs:1268-1338` writes:

- `<stem><ext>` (original bytes);
- `<stem>.md` (full untruncated Markdown);

and then reports:

```json
{
  "dir": "<store-dir>/<stem>.files",
  "files": [],
  "referenced": 0,
  "embedded": 0
}
```

It never creates `<stem>.files/`. The only use of `include_images` in this
block is the JATS note at lines 1292-1296.

`rust/core/src/mcp_dispatch/mod.rs:90-109` validates only:

- `include_images && !store`;
- `include_images && structured`.

It does not enforce PDF-only or the URL/content-type rules that Python applies.

`rust/core/src/downloader.rs:273` provides `download_bytes()`, but it is not a
safe resource downloader for untrusted image URLs:

- it creates a new runtime/client per call;
- it uses `reqwest`'s automatic redirect policy;
- it does not re-run the SSRF gate on redirect hops;
- it does not use the configured proxy/headers/cookies.

`rust/core/src/resourcestore.rs` has no high-level executor, no writer, and no
network code. `rust/resource-store-rs/src/port.rs` is the only caller of the
helpers.

### 2.3 Observed behavior

Using the same generated one-page PDF with one raster image:

```text
Rust:
  gossamer extract test-image.pdf --store --store-dir out --include-images
  stored.resources = { files: [], referenced: 0, embedded: 0 }
  out/test-image.files does not exist

Python:
  toolbox.extract_document("test-image.pdf", store=True,
                            store_dir="out", include_images=True)
  stored.resources = {
      files: ["test-image.files/page1_1.png"],
      referenced: 0,
      embedded: 1
  }
  out/test-image.files/page1_1.png exists
  out/test-image.md contains "## Figures"
```

Using a `.txt` source:

```text
Rust:   succeeds with an empty resource manifest
Python: {"error": "include_images is only supported for PDF documents ..."}
```

The JATS behavior is intentionally the same in both implementations:

```text
resources.note = "JATS figures are remote hrefs, not saved"
```

### 2.4 Contract mismatch

The following user-facing documentation promises behavior the Rust path does
not provide:

- `rust/core/src/mcp_schema.json:272-276` (`include_images`);
- `rust/core/src/mcp_skill.md:195`;
- `rust/core/src/frontend/units/SKILL.md:195` (mirrored skill text);
- `README.md:41`;
- `docs/QUICKREF.md` (`--include-images`, figures);
- `docs/ARCHITECTURE.md:295` and `:355-369`.

Existing Rust tests cover only flag combinations:

- `rust/app-cases/extract-images-needs-store.toml`;
- `rust/app-cases/extract-images-structured.toml`.

There is no Rust PDF image fixture, no resource manifest test, and no CLI/MCP
test that checks the promised files exist.

### 2.5 Adjacent gaps

- **URL naming:** `extract.rs:1308` derives the store path from
  `PathBuf::from(source)`. For URLs, it ignores `final_url` and content type.
  Python uses the final URL path and content type, so extensionless and
  redirected documents can get different stems/extensions.
- **HTML inspect store:** Python `inspect_html_page(store_dir=...)` stores page
  images through `ResourceStore`. The Rust `inspect` command has no store
  option and the Rust MCP schema does not expose `store_dir`.
- **Manifest truthfulness:** the empty manifest points at a `.files` directory
  that does not exist. That is worse than omitting the field because a caller
  cannot distinguish “no images” from “not implemented”.
- **Failure semantics:** Python treats resource failures as best-effort; Rust
  has no equivalent error/skip reporting yet.

## 3. Goals and non-goals

### Goals

- Make Rust `extract --store` persist image assets for the same inputs as the
  Python oracle.
- Make `--include-images` extract embedded PDF rasters.
- Preserve the existing Python API behavior and use it as the parity oracle.
- Make all writes deterministic, bounded, and SSRF-safe.
- Make the returned manifest describe files that actually exist.
- Keep JATS’s documented no-op.
- Update the CLI/MCP/skill/docs contract and add tests for it.

### Non-goals

- General-purpose download management or a new mirror/candidate system.
- Image OCR, captioning, classification, or vision processing.
- Browser-based image fetching.
- New image decoders beyond what `pdf_oxide` already supports.
- Reworking the Python `ResourceStore` API or deleting the Python path.
- Fetching images unless `store=True` is requested.
- Solving the separate `inspect_html_page(store_dir=...)` product-surface
  question in the first increment (see Phase 5).

## 4. Target contract

### 4.1 `extract --store`

For a successful store:

- write the original bytes to `<dir>/<stem><ext>`;
- write the full untruncated Markdown to `<dir>/<stem>.md`;
- create `<dir>/<stem>.files/` only when at least one image is written;
- set `stored.resources.dir` to the `.files` path;
- set `stored.resources.files` to sorted paths relative to the store directory;
- set `referenced` to the number of rewritten Markdown refs;
- set `embedded` to the number of written embedded figures.

### 4.2 `include_images`

- valid only for PDF bytes when `store=true`;
- for non-PDF input, return the Python error shape:
  `{"error": "include_images is only supported for PDF documents (got .txt) — store without the flag instead"}`;
- for JATS, retain:
  `resources.note = "JATS figures are remote hrefs, not saved"`;
- for PDF, extract embedded raster images as
  `<stem>.files/page{i}_{j}.{ext}` and append a `## Figures` section to the
  stored Markdown.

### 4.3 Markdown image refs

When storing Markdown that contains `![...](...)`:

- resolve relative refs against the final document URL;
- download and validate each eligible image;
- write local copies to `<stem>.files/`;
- rewrite the Markdown to `./<stem>.files/<name>`;
- keep remote refs when the image cannot be safely stored;
- report a `skipped` reason for each unresolved/failed URL (new,
  backward-compatible field; see Decisions).

### 4.4 Failure policy

- One image failure must not fail the whole extract.
- Invalid/non-image/oversized/blocked assets are skipped.
- Write failures are reported as skipped and do not rewrite the Markdown to a
  missing file.
- Errors writing the original or Markdown remain command failures.
- Do not log credentials, signed query strings, or full private URLs at
  default log level.

### 4.5 Limits

Match Python defaults unless a new ADR changes them:

- 8 MiB per image;
- 30 s timeout per image;
- up to 200 images per stored document;
- HTTP(S) only;
- follow a bounded number of redirects.

Adds a 64 MiB per-document total cap and applies the 200-image cap to Markdown
refs as well as embedded figures. These safety limits are documented in
ADR-027.

## 5. Proposed architecture

### 5.1 Core executor

Add a stateful layer beside the existing pure helpers in
`rust/core/src/resourcestore.rs`:

```text
ResourceStore
  extract(markdown, base_url, out_dir, stem) -> StoreManifest
  extract_embedded(markdown, out_dir, stem, images) -> StoreManifest
  pdf_embedded_images(pdf_bytes) -> Vec<EmbeddedImage>
```

Suggested supporting types:

```text
ResourceOptions { timeout, max_bytes, max_images, max_total_bytes }
StoredImage    { filename, digest, bytes, ext }
StoreManifest  { dir, files, referenced, embedded, skipped }
```

Keep the existing public helper signatures for compatibility. The executor
owns filesystem and network effects; the pure helpers stay deterministic.

### 5.2 Secure binary fetch

Do not use `download_bytes()` unchanged for image URLs. Add a shared binary
fetch function, preferably in `fetch.rs` or a new `resource_fetch` module:

```text
fetch_public_binary(url, timeout, max_bytes) -> FetchedBinary
```

Requirements:

- use the process-wide configured client/runtime so proxy, User-Agent,
  headers, and cookies match page fetches;
- `redirect::Policy::none()` and manual hops;
- validate every hop with the existing SSRF host validator;
- cap redirects, time, and body size;
- accept only 2xx;
- return final URL and content type;
- reject `file:`, `data:`, and other non-network schemes;
- treat `ftp://` as skipped unless a real FTP path is added.

### 5.3 PDF image extraction

Use the pinned API:

- load `PdfDocument::from_bytes(bytes.to_vec())`;
- `page_count()`;
- `extract_images(page)`;
- use `PdfImage::to_png_bytes()` for every image (the Python oracle's
  `extract_image_bytes()` always returns PNG, including JPEG-backed images);
- name `page{page}_{index}.png` with one-based page/image counters;
- stop at 200 embedded images;
- skip vector-only pages, empty images, oversized images, and per-page errors;
- feed the resulting descriptors into the Rust figure writer; the pure
  `embedded_figures()` helper remains available for the Python binding.

This was validated against the checked-in `rust/fixtures/image.pdf` fixture
and `tests/test_doc_images.py`.

### 5.4 Wiring in `extract`

After the original and Markdown writes:

1. choose the effective source name from the final URL/content type (Phase 5);
2. create a `ResourceStore` with configured headers/timeout/limits;
3. run Markdown ref extraction/rewrite;
4. if `include_images` and PDF, extract embedded rasters and append figures;
5. write the final Markdown only if it changed;
6. return the actual manifest.

Enforce the PDF-only rule after the effective suffix is known. Local files can
be checked early; remote URLs must be checked after the final URL/content type
is available, matching Python’s `_store_document()` order.

## 6. Phased implementation

### Phase 0 — Freeze contract and add red tests

Deliverables:

- Add failing Rust tests for the target contract.
- Add a test fixture or generated PDF with one raster image and one without.
- Add app-case placeholders for:
  - PDF store + images;
  - non-PDF image flag;
  - no-image PDF (no `.files`);
  - JATS note.
- Document the exact output shape and error strings.
- If the full implementation is not the immediate next task, fix the docs and
  return an explicit error instead of an empty manifest in the interim.

Files:

- `rust/core/src/frontend/units/extract.rs` tests / case fixtures;
- `rust/app-cases/extract-*.toml`;
- `rust/core/src/resourcestore.rs` unit tests;
- `rust/core/src/mcp_dispatch/mod.rs` tests.

Exit criteria:

- New tests fail for the right reason, not because of a missing fixture.
- The contract is written down before behavior changes.

### Phase 1 — ResourceStore executor and safe writes

Deliverables:

- `ResourceStore` with:
  - lazy `.files` creation;
  - URL and digest deduplication;
  - sanitized names via `resource_safe_name`;
  - temp-file + rename writes;
  - max images/bytes;
  - per-image skip reporting;
  - `extract_embedded()` with a native writer (the Python-facing
  `embedded_figures()` helper keeps its existing contract).
- Reuse `store_url_decision()`, `rewrite_image_refs()`, and the existing
  pure decisions; do not duplicate their rules.
- Add unit tests for:
  - no images → no folder;
  - duplicate URL;
  - duplicate content;
  - filename collision;
  - write failure;
  - manifest truthfulness.

Exit criteria:

- Embedded image descriptors can be written and reported without any network.
- No path traversal and no empty `.files` directory.
- Tests do not require a real external network.

### Phase 2 — Secure binary fetch

Deliverables:

- shared `fetch_public_binary()` with per-hop SSRF checks;
- configured client reuse;
- body/redirect/time caps;
- final URL/content type;
- tests for:
  - direct private address;
  - redirect to private address;
  - redirect loop;
  - 404/non-2xx;
  - oversized body;
  - duplicate URL/content;
  - content-type/magic mismatch;
  - `file:`/`data:` rejection.

Exit criteria:

- No resource URL can reach a private/loopback/metadata address through a
  redirect.
- The helper can be used by the resource store without changing the Python
  `ResourceStore` contract.

### Phase 3 — PDF embedded images

Deliverables:

- `pdf_embedded_images()` using `pdf_oxide`;
- PDF-only `include_images` guard;
- `pageN_M.{png,jpg}` naming;
- `## Figures` injection;
- 200-image cap;
- vector-only and per-page failure handling;
- tests using the Python `_image_pdf()` fixture and a JPEG fixture.

Exit criteria:

- The generated image PDF produces:
  `stored.resources.embedded == 1`,
  `files == ["<stem>.files/page1_1.png"]`,
  the file exists,
  and the stored Markdown contains `## Figures` and the local ref.
- A PDF with no raster image creates no `.files` directory.
- A non-PDF with `--include-images` returns the exact Python error.

### Phase 4 — Markdown image references

Deliverables:

- `ResourceStore::extract()` wiring `image_refs()` + fetch + rewrite;
- lazy directory creation;
- URL/digest dedupe;
- `skipped` entries with reasons;
- tests with a local HTTP server for:
  - absolute and relative refs;
  - repeated refs;
  - non-image target;
  - 404;
  - SSRF block;
  - size limit;
  - write failure;
  - no refs.

Exit criteria:

- Stored Markdown has no remote image refs for successfully stored assets.
- `stored.resources.referenced` and `files` match the rewritten Markdown.
- A failed image leaves the original remote ref and does not create a false
  file entry.

### Phase 5 — URL naming and HTML inspect decision

Deliverables:

- Port Python `_store_document()` naming:
  - final URL path;
  - content-type fallback for extensionless/redirected URLs;
  - arXiv-style version fragments;
  - query/fragment stripping;
  - sanitized stem.
- Add tests for local path, URL with extension, URL without extension, redirect,
  query string, and content-type PDF.
- Decide the `inspect_html_page(store_dir=...)` surface:
  - Option A: add CLI/MCP `store_dir` and port the store path;
  - Option B: document it as Python-API-only and remove unused
    `inspect_request` plumbing.
- Do not leave the MCP schema and implementation disagreeing.

Exit criteria:

- Rust and Python produce the same store stem/extension for the same final URL
  and content type.
- The chosen inspect behavior is documented and tested.

### Phase 6 — Documentation, schema, and ADR

Deliverables:

- Add ADR-027: “Rust resource store owns image persistence.”
- Update:
  - `rust/core/src/mcp_schema.json` and `mcp_schema_data.json`;
  - `rust/core/src/mcp_skill.md`;
  - `rust/core/src/frontend/units/SKILL.md`;
  - `README.md`;
  - `docs/QUICKREF.md`;
  - `docs/ARCHITECTURE.md`;
  - `rust/HANDOFF.md`;
  - `rust/PORT.md` / `rust/REMAINING_PORT_PLAN.md`;
  - `CHANGELOG.md`.
- Remove the current “images land in `<stem>.files/`” claim until tests prove
  it if any phase slips.
- Keep the JATS no-op note and the Python API behavior documented separately.

Exit criteria:

- No user-facing document promises behavior that the shipped Rust binary does
  not implement.
- MCP schema and CLI help match actual behavior.

### Phase 7 — Verification and release

Gates:

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml -p gossamer-web \
  --all-targets --all-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml -p gossamer-web --features dev-tools
./.venv/Scripts/python.exe -m pytest -q
python scripts/audit_cargo.py rust/python-bindings/Cargo.lock
python scripts/audit_cargo.py rust/Cargo.lock
rust-anything app replay
```

Release:

- bump to `0.14.0`;
- regenerate `uv.lock`;
- update changelog and docs;
- tag `v0.14.0` only after all gates pass;
- verify a clean `pip install "gossamer-web[browser]"` and the published wheel’s
  `extract --store --include-images` behavior.

## 7. Test matrix

| Area | Rust unit | Rust integration | CLI / app case | Python oracle |
| --- | :---: | :---: | :---: | :---: |
| `image_refs` parsing | ✓ |  |  | existing |
| `rewrite_image_refs` | ✓ |  |  | existing |
| `embedded_figures` | ✓ |  |  | existing |
| URL/digest dedupe | ✓ | ✓ |  | existing |
| No-image no-folder | ✓ |  | ✓ | existing |
| PDF raster extraction |  | ✓ | ✓ | existing `test_doc_images.py` |
| Vector-only PDF |  | ✓ |  | existing |
| Non-PDF image error | ✓ |  | ✓ | existing |
| JATS no-op |  |  | ✓ | existing |
| SSRF initial/redirect |  | ✓ |  | existing |
| Size/redirect caps |  | ✓ |  | new |
| URL store naming | ✓ |  | ✓ | new parity test |
| MCP schema/manifest |  |  | ✓ | existing registry tests |

Fixture policy:

- Keep the PDF fixture binary and small.
- Generate it from the existing Python helper or check in the minimal bytes.
- Do not put generated files under `tmp_review/` or other untracked scratch
  directories.

## 8. Security checklist

- [ ] Initial URL and every redirect pass the SSRF host policy.
- [ ] DNS/IP pinning behavior matches the page-fetch path.
- [ ] Only `http`/`https`; `file:`, `data:`, and `javascript:` are rejected.
- [ ] Per-image and per-document byte caps.
- [ ] 200-image cap.
- [ ] Timeout per image.
- [ ] Filenames sanitized; no path traversal.
- [ ] Writes cannot follow an attacker-controlled symlink into outside paths.
- [ ] Content type and magic bytes are both considered.
- [ ] SVG is stored as data only, never rendered/executed.
- [ ] PDF extraction catches per-page errors and caps decoded images.
- [ ] Failures do not abort the whole extract.
- [ ] No secret/signed-URL logging.

## 9. Compatibility and migration

- Python `ResourceStore` and `DocumentExtractor` remain unchanged and remain
  the oracle.
- Rust helpers keep their existing public signatures.
- Existing app cases must keep passing; `extract-store-docx` may change only if
  its fixture actually contains image refs.
- The new `skipped` manifest field is additive; old callers ignore it.
- The PDF-only error text must match Python exactly.
- JATS behavior does not change.
- Store paths and filenames are intended to match Python; any deliberate
  deviation requires an ADR and a test.

## 10. Decisions resolved during implementation

1. **Scope:** full Python parity (stored Markdown refs + PDF figures + HTML
   store), not PDF figures only.
2. **HTML inspect store:** exposed as CLI `inspect --store-dir` and MCP
   `inspect_html_page(store_dir=...)`; `structured=true` ignores it.
3. **Markdown refs cap:** the 200-image cap is enforced for both refs and
   embedded figures, reported through the internal `skipped` diagnostics.
4. **Total byte cap:** 64 MiB per document, with 8 MiB per image.
5. **`skipped` shape:** internal `{url|filename, reason}` diagnostics
   (`blocked`, `not_image`, `too_large`, `write_failed`, `too_many`); the
   CLI/MCP manifest keeps the Python shape.
6. **FTP:** accepted by the pure filename decision but rejected by the HTTP(S)
   transport, so it is skipped rather than downloaded.
7. **URL naming:** final-URL path + Content-Type fallback matches Python,
   including arXiv-style `1707.06376v1.pdf` preservation.
8. **Release:** minor `0.14.0`; tag/publish awaits explicit go-ahead.

## 11. Acceptance criteria

The work is complete when all of the following are true:

- [x] `extract --store --include-images` on the image PDF writes
  `<stem>.files/page1_1.png`, appends `## Figures`, and reports
  `embedded == 1`.
- [x] The same input through MCP `extract_document` returns the same manifest
  and files.
- [x] A PDF with no raster images creates no `.files` directory and reports
  zero counts.
- [x] A vector-only PDF reports zero embedded figures.
- [x] A non-PDF with `--include-images` returns the exact Python error.
- [x] `extract --store` rewrites Markdown image refs to local paths and
  reports the actual `referenced`/`files`.
- [x] Failed/blocked images are skipped without failing extraction and do not
  appear as written files.
- [x] Redirects to private addresses are blocked.
- [x] URL-derived store names match Python for extensionless and redirected
  inputs.
- [x] JATS keeps the remote-href no-op note.
- [x] Rust tests, app cases, Python parity tests, fmt, clippy, audit, and replay
  pass.
- [x] README, QUICKREF, ARCHITECTURE, SKILL, MCP schema, and changelog agree
  with the shipped behavior.
- [ ] `gossamer-web` version and `uv.lock` are updated for the release (Phase 7, pending go-ahead).

## 12. File map

Primary:

- `rust/core/src/resourcestore.rs` — executor and public helpers;
- `rust/core/src/frontend/units/extract.rs` — store wiring and PDF guard;
- `rust/core/src/downloader.rs` / `rust/core/src/fetch.rs` — secure binary
  fetch;
- `rust/core/src/mcp_dispatch/mod.rs` — validation/error plumbing;
- `rust/core/src/mcp_schema.json` — contract;
- `rust/core/src/mcp_skill.md` — skill contract;
- `rust/core/src/frontend/units/SKILL.md` — mirrored embedded skill.

Tests and fixtures:

- `rust/core/src/resourcestore.rs` unit tests;
- `rust/core/tests/` resource-store integration tests;
- `rust/fixtures/` image PDF and any local HTTP fixtures;
- `rust/app-cases/extract-*.toml` and `.stdout`;
- Python parity tests under `tests/` (new or extended).

Documentation:

- `rust/DECISIONS.md` — ADR-027;
- `rust/HANDOFF.md`;
- `rust/PORT.md`;
- `rust/REMAINING_PORT_PLAN.md`;
- `CHANGELOG.md`;
- `README.md`, `docs/QUICKREF.md`, `docs/ARCHITECTURE.md`.

## 13. References

- `rust/core/src/resourcestore.rs`
- `rust/core/src/frontend/units/extract.rs:1268-1338`
- `rust/core/src/downloader.rs:273`
- `rust/core/src/mcp_dispatch/mod.rs:90-109`
- `rust/core/src/mcp_schema.json:272-276`
- `gossamer/resource_store.py:116`
- `gossamer/document.py:720`, `:808`, `:851`
- `tests/test_doc_images.py`
- `tests/test_html_store.py`
- `tests/test_resource_store.py`
- `tests/test_p9_doc_store.py`
