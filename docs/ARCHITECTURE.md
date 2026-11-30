# gossamer — architecture (v0.14.0)

How the system fits together, why it is split the way it is, and where
each behavior lives. Companion: [Quick reference](./QUICKREF.md) for
commands, [README](../README.md) for the user manual,
[Changelog](../CHANGELOG.md) for per-version history.

> **v0.14.0:** the installed `gossamer` and `gossamer-mcp` commands are Rust
> binaries. The Python modules below remain the supported PyO3 API and parity
> oracle; they are not the implementation behind those commands. Browser
> rendering (Python and Rust) is delegated to the optional
> `gossamer-browser` sidecar.

## 1. Principles

1. **One contract, three surfaces.** MCP tools, CLI commands, and
   `execute_tool(name, args)` are generated/driven from a single
   `TOOL_REGISTRY` (`gossamer/config.py`). A tool exists once; adding a
   fourth surface would be mechanical.
2. **Rust owns the runtime; Python is the API seam.** The pure core owns
   deterministic kernels *and* the production CLI/MCP orchestration. The
   Python package remains a supported thin PyO3 API for library callers;
   it exposes the same kernels without being on the installed CLI path.
3. **JSON strings cross the boundary.** Rust functions take strings
   and return JSON strings. No Python objects cross into Rust and no
   Rust objects leak out. `raw` payloads are re-attached Python-side
   with `json.dumps`, so stored bytes are identical either way.
4. **Parity, not trust.** Every Rust kernel has a differential test
   against its vendored Python oracle plus seeded fuzz. A port is done
   only when the oracle agrees byte-for-byte, including error paths.
5. **Metadata is bonus, never fatal.** Extraction, enrichment, and
   guard verdicts degrade to empty/absent rather than failing the
   call that carries them.

## 2. Surface layer

### MCP server (`gossamer-mcp`, Rust)

The installed stdio server is the Rust binary from `rust/core/src/bin/`.
It owns the tool registry, JSON-RPC transport, and tool dispatch; the
schemas are the same twelve-tool contract exposed by the Python API. The
Python `gossamer/mcp_server.py` implementation remains the compatibility
and parity oracle: `TOOL_REGISTRY` is still the source of truth for the
Python-side schemas. Entry points after `pip install gossamer-web`:
`gossamer-mcp` (plus the legacy `stitch-web-researcher-mcp` alias).

### CLI (`gossamer`, Rust)

The installed CLI is the Rust binary from `rust/core/src/bin/`; its
`argparse`-compatible parser and command bodies live under
`rust/core/src/frontend/`. Subcommands mirror the registry
(`search research categories inspect batch download locate-pdf extract check discover
crawl cache cite skills`) and print the same JSON the MCP tools return.
`--fetch-mode` overrides the baseline and `--use-smart` overrides one call.
The Python `gossamer/cli.py` parser remains the parity oracle, and the
source-tree `bin/gossamer` shim launches the Rust binary with
`GOSSAMER_RUST_BIN` as an override.

### Hybrid wheel layout

`pip install gossamer-web` installs two native surfaces side by side:

```text
gossamer/
├── _core*.pyd|so              PyO3 extension (`import gossamer`)
├── _bin/gossamer[.exe]        standalone CLI
├── _bin/gossamer-mcp[.exe]    standalone MCP server
├── launcher.py                console-script launcher
└── ...                        Python API / bundled skill
```

`gossamer.launcher` resolves binaries in this order: explicit
`GOSSAMER_RUST_BIN` (file or directory), the packaged `_bin` directory, then
a local Cargo `rust/app/target/{release,debug}` build for source checkouts.
The release workflow builds the CLI/MCP binaries before maturin packages the
wheel, then installs the wheel into a clean virtualenv and exercises all
three surfaces.

### Skills (`gossamer/skills/gossamer/SKILL.md`)

Teaches harnesses routing, budgets, auth, and config/cache locations.
The file lives inside the package so maturin ships it in the wheel;
`gossamer.skills` reads it through `importlib.resources`, the MCP server
serves it as the `skills://gossamer` resource, and `gossamer skills
list|show|install` copies it into Claude Code / OpenCode discovery
directories (non-destructive without `--force`). Two gates keep it
honest: `tests/test_skill_drift.py` (every tool/command the skill names
must exist; frontmatter must be present) and
`scripts/verify_bundled_assets.py` in the release workflow (the built
wheel/sdist must contain the file).

### Tool registry (`gossamer/config.py`)

`ToolSpec(name, description, method, params)` + `ToolParam`
entries. `spec.kwargs(arguments)` fills registry defaults for omitted
optionals. This module also owns URL canonicalization
(`canonical_url`/`normalize_url`: `query=keep/drop/drop-tracking`),
which defines result-identity everywhere (dedupe, cache keys).

## 3. Toolbox + collaborators (Python)

`WebResearcherToolbox` (`agent_tools.py`) is a facade: thin methods
delegating to collaborator objects, all returning JSON strings.

| Collaborator | File | Owns |
|---|---|---|
| Fetch | `fetch.py` | static/browser dispatch, strategy-aware page cache (`fetch_strategy` tag; explicit `use_smart` ignores an incompatible entry), robots gate order (S4: robots before rate-limit so disallowed fetches burn no delay), conditional revalidation (ETag/Last-Modified via `Cache.get_stale`; 304 re-freshens, 200 replaces), fetch telemetry choke point |
| Browser sidecar | `browser_isolation.py` | one-shot `gossamer-browser` child, JSON stdin/stdout, version handshake, timeout/crash → `BrowserRenderError` so `browser-first`/`auto` can fall back; discovery via `GOSSAMER_BROWSER_SIDECAR`/interpreter dir/PATH |
| Search | `search.py` | provider failover/merge, result-level cache, within-provider dedup |
| Crawl | `crawl.py` | priority-frontier BFS over the link graph (§6) |
| Documents | `document.py` | bytes → text via oxide converters (OOXML + legacy `.doc/.xls/.ppt/.xlsb` since office-oxide 0.1.16), `pages=` slicing (PDF + workbooks), `store=` persistence, figure extraction; JATS-first scholarly route (`prefer_jats`, DOI → EuropePMC (+`PMC/{pmcid}` retry) → PLOS → in-house `_core` kernel → `ExtractionResult`, `{url}#jats` cache, `resolved_doi`/`jats_source` provenance; fetch failures tier-skip, never hard-abort) |
| Download | `downloader.py` | robots/SSRF-checked streaming to atomic local files, byte caps, PDF signature validation, caller-supplied sequential mirror attempts, classified failures |
| Open access | `open_access.py` | DOI normalization and OpenAlex OA PDF/landing-page candidate resolution (plus opt-in Unpaywall v2 when `GOSSAMER_UNPAYWALL_EMAIL` is set, OpenAlex-first with provenance); no automatic download |
| JATS helpers | `jats.py` | pure DOI/resolver helpers for the JATS-first route (EuropePMC/PMC-OA/PLOS parsing, tarball picking, byte conversion via the `_core` JATS kernel); all network stays in `document.py` plumbing |
| Discovery | `discovery.py` | feed declarations + bounded `/sitemap.xml` probe |
| Search engines | `search_providers.py` + `rust/core/src/providers/search` | Python API: `SearchProvider` ABC + DDG/Google/Bing/Exa + optional `BrowserOxideSearchProvider`. The Rust CLI/MCP owns the same five transports, key resolution, registration, retry/quota, failover/merge, and process-local result cache (ADR-026); Python remains the oracle/API. |
| Domain adapters | `research_providers.py` | 40 scholarly/legal/patent/financial/geo adapters on one politeness/quota contract; URL/params/keys/rate/retry in Python, row-building in Rust |
| Routing | `research_categories.py` | keyword classifier (Euro terms folded in, no separate category) + provider factories |
| Scholarly merge | `research_merge.py` | explicit DOI/arXiv-ID dedupe with canonical record, conflicts, and per-provider source records |
| HTML meta | `meta_extractor.py` | `_core` kernels first, legacy `meta_oxide` package as last-resort fallback, then empty |
| Structured docs | `structured_parser.py` | Pydantic v2 schemas + `StructuredOxideParser` (PDF/office/HTML) |
| Models | `models.py` | result models, provenance dicts, fetch stats, batch records |
| Tokens | `token_budget.py` | thin accounting over the in-core encodings |
| Cache | `cache.py` | two-tier memory-LRU + disk-TTL (§7) |
| Assets | `resource_store.py` + `rust/core/src/resourcestore.rs` | downloaded + embedded file assets for stored content; Rust CLI/MCP owns the executor and PDF/HTML store paths (ADR-027) |
| Guard | `guard.py` | optional JailGuard ONNX detector (§9) |
| Citations | `citations.py` | BibTeX/CSL-JSON/APA/MLA reconstruction over ported kernels, including local-PDF DOI detection (`from_pdf`) with structured errors for DOI-less files |
| Budgets | `budget.py` | output-budget enforcement with link-budget reservation |
| Sections/links | `sections.py`, `text_links.py` | markdown shaping + `![]()`/bare-URL detection |
| Net safety | `ssrf.py`, `robots.py`, `liveness.py`, `dedup.py` | SSRF allow-listing, robots compliance, reachability probes, result dedupe |
| Secrets/config | `env.py`, `settings.py`, `keystore.py`, `runtime_config.py` | `GOSSAMER_*` (legacy `STITCH_*` honored), keystore, `gossamer.json` (§7); one env→`ToolboxConfig` mapping shared by CLI and MCP |

### Render strategy (`use_smart` / `fetch_mode`)

`fetch_mode` (`auto`/`browser`/`static`) is the process baseline from
`GOSSAMER_FETCH_MODE`, `gossamer.json:fetch_mode`, or
`ToolboxConfig(fetch_mode=...)`; `use_smart` is the per-call override.
`_resolve_fetch_strategy` collapses the pair into four strategies:

| Resolved | Meaning |
|---|---|
| `static-only` | Rust static fetch only |
| `browser-only` | stealth browser only; failures propagate |
| `browser-first` | stealth browser first, static on failure |
| `auto` | static first; stealth on failure/non-text |

`web_search` (when it fetches), `inspect_html_page`,
`batch_inspect_pages`, and `crawl` all accept `use_smart`. Browser modes
fetch sequentially in a batch. The page-cache entry stores a
`fetch_strategy` tag: `auto` accepts any entry, `static-only` accepts only a
static render, `browser-only` accepts only a browser render, and
`browser-first` also accepts its own static fallback. An explicit strategy
may therefore re-fetch an already-visited URL whose cached result came from
the other engine. The structured HTML cache key includes the resolved
strategy. Responses report `fetch_method` as `static`, `browser`, or
`stealth-fallback`.

Browser renders are process-isolated: `browser_isolation.py` runs the
standalone `gossamer-browser` sidecar as a one-shot child, enforces
`GOSSAMER_BROWSER_TIMEOUT` (default 45s), and converts a crash/timeout into
`BrowserRenderError`. The sidecar rejects responses without a
`sidecar_version` >= 0.2.3, so an old binary on `PATH` cannot silently drop
the hardened egress policy. The sidecar owns DNS/IP validation, the loopback
CONNECT proxy, and the DOM-sink guards (ADR-024); `browser-first` falls back
to static, and strict browser failures return a normal error. The stealth
search provider uses the same sidecar. Evidence:
`docs/browser_oxide_crash.md`.

## 4. Rust core and Python binding

Production logic lives in `rust/core` (crate `gossamer-web`, lib `gossamer`).
The wheel has two native surfaces: the `rust/python-bindings` PyO3 extension
(lib `_core`, a standalone workspace) and the standalone CLI/MCP executables
built from `rust/core/src/bin/` and `rust/core/src/frontend/`. Every
`#[pyfunction]` in the binding crate converts arguments, calls `gossamer::*`,
and maps errors back to Python exceptions; no algorithm lives in the binding
crate. The former `rust/app` package is folded into `rust/core`. ADR-012
enforces that `rust/core` has no PyO3 dependency or PyO3 types, so the same
core produces both surfaces.

### Core module map

| Module | Kernels |
|---|---|
| `adapters/` | all provider row-builders (`*_parse_search/fetch`): `common`, `finance`, `legal`, `scholar`, `patents`, `misc` |
| `fetch.rs`, `robots.rs`, `ssrf.rs`, `cache.rs` | HTTP transport and policy, robots parser, IP/DNS allow-list, cache tiers |
| `document.rs`, `documents.rs`, `tables.rs`, `jats.rs` + `jats_mml.rs`, `metaextract.rs`, `xmlatom.rs` | document extraction, JATS/MathML, metadata, table grids, ATOM/SDMX traversal |
| `discovery.rs`, `sitemap.rs`, `openaccess.rs`, `downloader.rs`, `resourcestore.rs` | resource discovery, open-access lookup, downloads/resume, asset store |
| `search.rs`, `providers/`, `service/` | search normalization, provider dispatch/parsers, search/crawl/research services |
| `frontend/`, `src/bin/` | CLI command bodies, browser-sidecar client, and the `gossamer` / `gossamer-mcp` binaries |
| `meta_oxide/` | embedded MIT/Apache-2.0 metadata extractor used by `metaextract` |
| `mcp.rs`, `mcp_transport.rs`, `agent.rs`, `runtime.rs` | MCP tool bodies/transport, agent boundaries, runtime state |
| `config.rs`, `cli_args.rs`, `cli_help.rs`, `jsonfmt.rs` | resolved configuration, frozen argparse/help data, Python-compatible JSON |
| `guard.rs`, `cite.rs`, `categories.rs`, `tokens.rs`, `budget.rs`, `sections.rs` | guard scans, citation formatters, routing, token budgets, sectioning |
| `dedupe.rs`, `textlinks.rs`, `urls.rs`, `urlparts.rs`, `cacheutils.rs`, `miscutils.rs` | canonical URLs, link scans, disk keys, size/range helpers |
| `compat.rs`, `stats.rs`, `taxonomy.rs`, `research_merge.rs`, `port.rs`, `browser_policy.rs` | CPython-compatible string semantics and remaining deterministic kernels |

### Binding module map

| Module | Marshaling only |
|---|---|
| `lib.rs` | `#[pymodule] _core` registry and startup runtime-version note |
| `adapters/` | `#[pyfunction]` wrappers for every provider parse/search/fetch row |
| `fetch.rs`, `bridge.rs` | HTTP configuration, page/batch calls, the 10 fetch wrappers |
| `cite.rs` | Python-visible `Record` class and citation field conversion |
| `cache.rs`, `cacheutils.rs`, `categories.rs`, `dedupe.rs`, `budget.rs` | thin argument/result adapters over core |
| `guard.rs`, `jats.rs`, `metaextract.rs`, `miscutils.rs`, `robots.rs`, `sections.rs` | thin argument/result adapters over core |
| `ssrf.rs`, `textlinks.rs`, `tokens.rs`, `urls.rs`, `pycompat.rs` | thin adapters; `pycompat` records the importing interpreter minor version |

### Boundary rules (normative for new ports)

1. **Signatures take/return strings.** JSON in, JSON string out.
   Native ints/floats only for leaf helpers (`human_size`,
   `parse_page_range`); dicts/lists never cross as objects.
2. **Bindings own argument parsing and exception mapping.** JSON is
   parsed in the wrapper; malformed inputs raise the same Python
   exception type and text the legacy helper raised. Fallible work
   itself delegates to core.
3. **Error mapping is exact.** Kernel `Err(String)` values carry a
   `Kind: message` prefix decoded to `AttributeError`/`TypeError`/
   `ValueError`/`KeyError`/`IndexError`/`RuntimeError` with identical
   text, including CPython quirks (`KeyError` slice reprs,
   dict-iteration order effects, eager double-pops).
4. **Truthiness and slicing are Python's.** `is_truthy`, negative
   index clipping, char (never byte) slicing, strip-sets — all in
   `rust/core/src/compat.rs`, never ad hoc.
5. **Python objects stop at the boundary.** Bindings exchange JSON
   strings and native leaves; file I/O, wall-clock time, randomness,
   and network belong to core or the Rust app. Known crossings that
   cannot work: lone surrogates (invalid UTF-8), NaN payloads,
   non-JSON-native ids (arrive `str()`-rendered).
6. **Error spellings follow the running interpreter.** A few CPython
   messages changed across versions (`d[slice]`: `TypeError` through
   3.11, `KeyError` from 3.12; `re.sub` and `s[str]` suffixes from
   3.11; `urlsplit` scheme rules from 3.11). `#[pymodule]` records
   `sys.version_info.minor` once (`pycompat::note_runtime_minor`)
   and the affected kernels gate on it, so one `abi3` binary matches
   3.10–3.13 exactly. Rust unit tests (no interpreter) follow the
   newest spelling.
7. **Environment-dependent behavior is not pinned.** `Path.exists()`
   raises `PermissionError` on unreadable paths (all versions), while
   Rust `exists()` is false-on-error — so an unreadable absolute path
   is "not a URL" (`ValueError`) from `_core` where v0.8.0 Python
   leaked the `PermissionError`. The corpus uses hermetic paths only.
   Likewise the SSRF tables track current CPython IANA data: ancient
   micro-releases (e.g. 3.10.11) disagree on a handful of ranges —
   CI pins current patches (see `ci.yml`; setup-python ships no
   win32 builds past 3.10.11/3.11.9/3.12.10, so those minors run on
   Ubuntu only), upgrade rather than
   report.

## 5. Provider system

Each adapter implements `search(query, max_results)` and
`fetch(record_id)` against `ResourceAdapter`: politeness delay +
jitter per domain, retry with backoff, SSRF-checked URLs, and a
`requires_key` contract — keyed adapters fail fast naming the exact
`GOSSAMER_*` variable instead of burning retries. Fail-fast credential
checks run before any network. Categories (`research_categories.py`)
map free text to a provider list, keyless-first (except lookup-only
providers, which sort last regardless of key); `patent` is
`epo` → `kipris` → `patentsview` → `lens` → `google-patents` (lookup-only, listed last so the full-text `epo` default is kept). Retired fictional endpoints stay
deleted (no guessing); endpoint drift is caught by the opt-in live
smoke suite (`GOSSAMER_LIVE=1 pytest tests/test_live_smoke.py`).

## 6. Crawl scoring

Bounded BFS with a priority frontier popping `score × 0.7^depth`
(ties → discovery order, degrading to plain BFS on flat scores).
`score = 0.7 × cover(label, query) + 0.3 × cover(label, page_topic)`;
the label is anchor text + path tokens + ±50-char surrounding content
words (≤8 tokens); page topics come from full delivered text. Term
weights are BM25 idfs over the live corpus (flat until 3 pages read);
the offline thesaurus (`thesaurus.json`, ~230 terms) expands the
query at half weight (≤2× base). Doc-ish paths ×1.15, transactional
×0.85. Budgets: `max_pages` (15/50), `max_depth` (3/5); boilerplate
and asset URLs skip free; below-`min_score` skips are reported, never
silent. Document links are collected (`{url, anchor, score}`), never
fetched. Every page stays in cache for later full re-reads.

## 7. State: cache, assets, secrets

- **Cache** (`Cache`): tier 1 memory LRU (`cache_memory_entries`,
  default 100) with per-entry timestamps; tier 2 disk (`<blake2b>.cache`
  + `<blake2b>.meta`) with TTL (`cache_ttl_seconds`, default 3600),
  mtime-touch LRU, optional byte cap (`cache_max_bytes`, 0 =
  unlimited) with oldest-first eviction; `get_stale` reads ignoring
  TTL for revalidation; `prune` sweeps expired + enforces the cap +
  drops crash-leftover `*.tmp`; `clear` only removes cache-owned
  suffixes (never the directory — it is user-configurable and
  LLM-invocable). Disk writes are temp-file + `os.replace` (atomic on
  POSIX and Windows). Thread-safe (`_lock` + `_disk_lock`).
- **Assets** (`ResourceStore`): `extract` downloads `![]()` refs;
  `extract_embedded` writes caller-supplied bytes (PDF figures) and
  appends `## Figures`. Filenames are slugged (`_safe_name`, ≤80
  chars, `asset` fallback).
- **Secrets/config**: env `GOSSAMER_*` > legacy `STITCH_*` > keystore
  (`$GOSSAMER_KEYSTORE` > `gossamer.json:keystore` >
  `~/.gossamer/keys.json`, 0600) > `gossamer.json` `"keys"` >
  default. Config files: explicit > `$GOSSAMER_CONFIG` >
  `./gossamer.json` > `~/.gossamer/config.json`. `--check` never
  prints secrets.

## 8. Budgets and provenance

Every payload passes `budget.py`: `max_markdown_chars` (8000) and
`max_tokens` (0 = unlimited) truncation, with `link_budget_ratio`
(0.25) reserved so follow-up links survive content pressure; later
sources yield first in multi-source responses. Provenance
(`fetched_at`, `http_status`, `final_url`, `content_type`, validators
for revalidation) rides alongside, never inside the LLM payload.
`get_stats()` exposes fetch telemetry (p50/p95/p99 over a bounded
1024-sample window) plus cache and guard counters.

## 9. Guard (optional, off by default)

`GuardConfig(enabled, mode, scopes, threshold, max_chunks)`: the
JailGuard ONNX detector scans untrusted scopes in overlapping
~256-token windows (no seam-hiding), verdicts cached by
`sha256(chunk)`. Modes: `annotate` (default — attach verdict +
`<untrusted-web-content>` wrapper), `redact` (placeholder spans),
`block` (withhold content, never cached). Fails open when the model
is absent (`risk: None`). No import, no latency when disabled.

## 10. Testing

- **Parity suites** (`tests/test_rust_parity_*.py`): oracle vs Rust,
  edge matrices, seeded fuzz, hostile inputs, plus Rust `#[test]`
  shape tests. The suite is the port contract.
- **Behavioral suites**: one file per surface, auto-grouped into
  `area_*` markers by filename (`tests/conftest.py`).
- **Source pins** (`test_m9_http_pool.py`, `test_m15_retry_after.py`):
  assert on the Rust transport source itself (client singleton,
  retry-after branch) — they read `rust/python-bindings/src/fetch.rs` since the `lib.rs`
  split (registry / transport / bridge).
- **Optional oracle deps**: `test_rust_parity_metaextract.py` needs a
  `meta_oxide` build from the embedded module (`rust/core/src/meta_oxide`) and `test_citations.py` needs `citeproc-py` +
  `citeproc-py-styles` (styles are a separate package — without them
  the tests silently take the fallback and fail); both skip
  gracefully when absent (see `requirements.txt`).
- **Live smoke**: opt-in real-request drift detection, key-optional.
- **Hermetic default**: no network, SSRF guard on; full run
  `pytest -q -n auto --ignore=tests/test_live_smoke.py`.

## 11. Document pipeline

`extract_document` accepts a URL or local path. URLs are SSRF-checked,
robots-gated, rate-limited, and downloaded under `max_response_bytes`
(Content-Length early-reject + streaming chunk cap); locals are read
under the same cap. Bytes route by suffix (`classify_link` must stay
in sync): PDF via `pdf_oxide`, office via `office_oxide`, plain text
(CSV/TXT/MD, pretty-printed JSON), XML/RSS/Atom (feeds become entry
lists, other XML falls back to raw text), extension-less URLs via
Content-Type sniffing. Spreadsheet (XLSX) tables default to a JSON
array of ``{sheet, headers, rows}`` (``tables_as="json"``); pipe-table
markdown and CSV blocks are options on the same flag. DOCX/PPTX/PDF
render tables inline as markdown — no flag needed there.

- `pages="10-20"` selects PDF pages / XLSX sheets through the
  structured parser (per-page blocks); cached under a range-specific
  key; cannot combine with `store=`.
- `structured=True` returns a validated `ParsedDocumentPayload`
  (`DocumentMetadata`, `ExtractedPage[]`, flattened `tables`).
- `store=True` writes `<stem><ext>` (verbatim bytes) + `<stem>.md`
  (full untruncated markdown) under `store_dir` (default
  `stored_documents/`), with `stored.resources` reporting downloaded
  refs; `store=True, include_images=True` (PDF only) additionally
  saves raster figures as `<stem>.files/page{i}_{j}.png` (capped at
  200, vector-only figures skipped) with a `## Figures` section. The Rust
  CLI/MCP uses the same `ResourceStore` contract; `inspect URL --store-dir D`
  persists the full page Markdown and its images, and `extract --store`
  rewrites Markdown image refs via the per-hop SSRF-checked binary fetcher
  (ADR-027).
- Document text runs link detection (bare `www.` promoted, Latin/CJK
  trailing punctuation stripped, deduped, capped at 50) into `links`,
  so reports yield follow-up targets despite no hyperlink annotations.

## 12. Async & threading model

Every blocking toolbox method has an `*_async` twin
(`search_web_async`, `inspect_html_page_async`,
`batch_inspect_pages_async`). "Async" means **thread pool**: each
wrapper offloads the shared blocking implementation to Python's
default executor (`loop.run_in_executor(None, …)`) so the event loop
stays responsive. The underlying network I/O is synchronous — there
is no native async I/O in the fetch/search layer (the Tokio runtime
in `_core` serves the Rust fetch primitives the Python layer drives
synchronously). Shared mutable state is lock-guarded (`Cache` tiers,
`FetchStats`, per-domain rate state, in-flight/visited sets) because
the MCP SDK dispatches tools on worker threads. Use the async twins
inside `asyncio` apps; call sync methods otherwise.

## 13. Observability

`get_stats()` reports a `fetches` section from the single
dispatch choke point: totals, error counts, bytes, p50/p95/p99/max
latency over a bounded 1024-sample sliding window (`fetch_stats_window`),
per-domain and per-error-class breakdowns, plus cache and guard
counters. Rust-side HTTP logging is off (zero cost) until
`GOSSAMER_RUST_LOG=error|warn|info|debug` bridges Rust `log` events
into Python `logging` (one-time init record confirms liveness).

## 14. HTTP transport overrides

For authenticated/proxied sources, the static fetch path bakes
process-level overrides into the lazily-built shared client at first
use (last non-empty value wins — singleton, not per-request):
`http_proxy` / `user_agent` / `custom_headers` / `cookies` (all with
`GOSSAMER_*` env spellings). Invalid values log and are ignored, never
fatal. Robots, politeness delay, and per-host concurrency apply on top.

## 15. Search result caching & merge

Successful searches cache in-memory (bounded, TTL =
`cache_ttl_seconds`) keyed by normalized
`(query, max_results, provider, merge-mode)`; errors never cache and
`clear_cache` wipes it. Within-provider URL dedup is default
(canonical form: scheme case, default ports, fragments, trailing
slash). `search_merge=True` (or `GOSSAMER_SEARCH_MERGE=1`) queries
every provider in priority order and merges + dedupes up to
`max_results` instead of strict first-success failover.

## 16. HTML tables & metadata

`inspect_html_structured` runs raw static HTML through the in-core
`extract_tables_from_html`: top-level tables only, `<th>`-first-row
headers, colspan/rowspan expanded to rectangular grids, markup-free
cells (whitespace collapsed, ≤1000 chars), caption-or-`table-N`
names, ≤20 tables / ≤500 rows per page. Best-effort (failure →
`tables: []`); the browser path exposes no DOM so its tables are
empty; the plain page path is untouched. Page metadata comes from
`meta_extractor`: `extract_all` returns meta/opengraph/twitter/
jsonld/microdata/microformats/dublin_core/rdfa/rel_links/oembed/
manifest sections, merged into `DocumentMetadata` (base values win;
raw sections pass through verbatim).

## 17. Discovery & research orchestration

`discover_resources` fetches once: `<link rel="alternate">` feed
declarations (RSS/Atom/Feed-JSON only, `hreflang` ignored, hrefs
absolutized) plus a bounded `/sitemap.xml` probe (indexes to 3 hops,
≤10 fetches, 500 URLs/sitemap, 1000 total, ordered dedupe,
`truncated` on cap hit). Metadata-level only — the page stays
unvisited. `research(topic, depth, …)` chains plan → dedupe → fan-out:
up to `depth*2` candidates (cap 20), normalized/deduped/SSRF-validated
to ≤ `depth` pages (cap 10), each through the normal pipeline (cache
--; repeated runs are cheap), returning per-source
`url/title/snippet/status` + payload-or-error under the global
budget (later sources yield first). Synthesis stays the agent's job.

## 18. Semantic discovery & link detection

Beyond the §6 frontier: term weights sharpen as the corpus grows
(flat until 3 pages), anchor labels gain ±50-char surrounding content
(≤8 tokens), doc-ish URL paths score ×1.15 vs ×0.85 transactional,
and `thesaurus.json` (~230 terms, 31 clusters, no generic tokens)
expands the query at half weight (≤2× base, deterministic order,
fail-open load). The query echo reports expansions (`"deep learning
+2"`). Document link detection (also §11) covers the Oxide blind
spot on hyperlink annotations.

## 19. Dependencies

| Layer | Package | Role |
|---|---|---|
| Rust | `pyo3 0.27` (abi3) | bindings |
| | `reqwest 0.12` + `tokio` | static fetch primitives |
| | `scraper`, `html2md` | HTML parse → markdown |
| | `serde/serde_json`, `quick-xml`, `roxmltree` | records, feeds, JATS/MathML |
| | `tiktoken-rs` | in-core encodings |
| | `meta_oxide` (embedded module `src/meta_oxide`, MIT OR Apache-2.0) | metadata, in-core |
| | `regex`, `blake2`, misc | scans, hashes, shims |
| Python | `httpx`, `pydantic>=2.7`, `tiktoken`, `ddgs` | providers, schemas, search |
| Oxide | `pdf_oxide`, `office_oxide` (`[documents]`) | document converters |
| Opt | `mcp` (`[mcp]`), `gossamer-browser` (`[browser]`), `jailguard` (`[guard]`) | server, hardened JS rendering + stealth search, guard model |

All MIT/Apache-2.0. No Python direct (git) references remain — the
wheel is PyPI-clean.

## 20. Build & release

`pip install gossamer-web` installs the released wheel: `_core`, the
`gossamer` CLI, and `gossamer-mcp`. `cargo install gossamer-web` installs
just the Rust binaries; `--features dev-tools` adds the repository harness
commands. `maturin develop --release` remains the source-checkout path.
Versions move together (`pyproject.toml`, `rust/core/Cargo.toml`,
`rust/python-bindings/Cargo.toml` + lockfiles) with a `CHANGELOG.md` entry;
every bump is committed and pushed. The `meta_oxide` fork is embedded at
`rust/core/src/meta_oxide/` with its MIT/Apache-2.0 notices, so fresh cargo
resolution and `cargo package` stay self-contained with no Python direct
reference. Releases are tag-gated (`v*.*.*`, tag must equal all three manifests):
the workflow builds the CLI/MCP binaries, stages them in `gossamer/_bin/`,
builds manylinux/macOS/Windows wheels + sdist, gates on the bundled skill
(`scripts/verify_bundled_assets.py`), installs each wheel into a clean venv,
and publishes the wheels to PyPI (trusted publishing, token fallback). The
sdist is GitHub-release-only because it cannot carry platform binaries.
Docs rule:
`docs/` keeps this file, `QUICKREF.md`, and the findings/review
records; working notes live in gitignored `planning/`.
