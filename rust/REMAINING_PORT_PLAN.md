# Remaining Rust port implementation plan

Status: planning document, written 2026-11-25 on `dev_rustify` after `7d6ac4f`.
Source of truth for decisions: `rust/PORT.md`. This document is an execution plan,
not a replacement for `rust/PORT.md`; after each completed unit, update both.

Follow-up plan for image/resource persistence: [RESOURCE_STORE_PLAN.md](RESOURCE_STORE_PLAN.md) — implemented (ADR-027).

## 1. Executive summary

The pure Rust front door is lifted and the recorded app replay is **57/57**, but
that replay only covers a frozen deterministic surface. CodeRadar still shows a
large amount of live orchestration in Python, and the Rust CLI still returns
`gossamer: error: unsupported command shape` for several documented flags.

The next work should follow the core-first order already agreed in `rust/PORT.md`:

1. deterministic kernel in `rust/core`;
2. thin PyO3 compatibility seam where Python callers still need it;
3. recorded parity cases from existing tests plus explicit error-path inputs;
4. `record → build → diff → bench → gate → enable`;
5. Rust CLI or MCP caller wired to the kernel;
6. `rust-guidelines` review, CodeRadar reindex, full pytest, app replay, commit.

The single highest-value gap is **`ResourceAdapter.search`**: CodeRadar ranks it
with **99 dependents**, the largest non-vendor fan-in in the graph. The next
unit should be live provider dispatch, not more isolated helper kernels.

## 2. Evidence collected with CodeRadar

Store was reindexed before analysis:

```text
modules:     665
classes:    1096
functions:  9770
call edges: 17566
```

The annotation on `gossamer/cli.py::main` remains current and points to
`rust/PORT.md`:

```text
annotation:gossamer/cli.py::main:1
```

### 2.1 Highest fan-in non-vendor entities

| Callers | Entity | Current Rust position |
| ---: | --- | --- |
| 99 | `gossamer/search_providers.py::ResourceAdapter.search` | Live dispatch ported to Rust CLI/MCP; Python API remains the oracle |
| 89 | `gossamer/agent_tools.py::WebResearcherToolbox.inspect_html_page` | Static CLI envelope only; transport/cache/browser path still Python |
| 86 | `gossamer/agent_tools.py::WebResearcherToolbox.extract_document` | Local text/XML/errors/store in CLI; binary/paged execution still Python |
| 83 | `gossamer/search_providers.py::ResourceAdapter._enforce_delay` | Deterministic gate and live provider state implemented in Rust |
| 48 | `gossamer/search_providers.py::ResourceAdapter._init_rate_limit` | Per-provider rate policies implemented in Rust; Python API remains the oracle |
| 37 | `gossamer/agent_tools.py::WebResearcherToolbox.batch_inspect_pages` | Static batch envelope only; side effects still Python |
| 29 | `gossamer/agent_tools.py::WebResearcherToolbox.search_web` | Rust CLI/MCP registry supports all providers + cache |
| 19 | `gossamer/agent_tools.py::WebResearcherToolbox.inspect_html_structured` | Not wired in Rust CLI |
| 19 | `gossamer/agent_tools.py::WebResearcherToolbox.research` | Rust CLI uses the same provider registry; page fan-out remains CLI-side |
| 17 | `gossamer/agent_tools.py::WebResearcherToolbox.discover_resources` | CLI body owns HTML/sitemap/feed fetch; toolbox path still Python |
| 13 | `gossamer/agent_tools.py::WebResearcherToolbox.check_sources` | CLI body owns status/content probes |

### 2.2 Complexity risks from CodeRadar

These are the places where a monolithic port would be unsafe. Each must be split
into deterministic kernels before moving the caller.

| Complexity | Lines | Entity |
| ---: | ---: | --- |
| 68 | 554 | `gossamer/crawl.py::Crawler.crawl` |
| 61 | 342 | `gossamer/downloader.py::DownloadService.download_file` |
| 31 | 230 | `gossamer/fetch.py::FetchService.batch_inspect_pages_impl` |
| 29 | 233 | `gossamer/document.py::DocumentExtractor.extract_document` |
| 27 | 183 | `gossamer/open_access.py::OpenAccessLocator.locate` |
| 27 | 161 | `gossamer/document.py::DocumentExtractor._try_jats_route` |
| 25 | 212 | `gossamer/fetch.py::FetchService._inspect_html_page_impl` |

Rust app counterparts with high complexity that should be refactored as they
gain more flags:

| Complexity | Lines | Entity |
| ---: | ---: | --- |
| 50 | 282 | `rust/core/src/frontend/units/extract.rs::run` |
| 37 | 260 | `rust/core/src/frontend/units/crawl.rs::run` |
| 32 | 125 | `rust/core/src/frontend/units/cite.rs::run` |
| 30 | 197 | `rust/core/src/frontend/units/download.rs::run` |
| 24 | 146 | `rust/core/src/frontend/units/discover.rs::run` |

### 2.3 Additional issues found by `diagnose --unresolved --low-confidence`

Most unresolved references are expected dynamic external calls or generated
driver code. Two groups are genuine port gaps because they enumerate the state
that is still owned by Python:

- `gossamer/document.py::DocumentExtractor._inspect_html_structured_impl`
  calls Python-side `cache`, `visited`, `in-flight`, robots, rate-limit, URL
  preparation, budget fitting, and guard scanning.
- `gossamer/fetch.py::FetchService.batch_inspect_pages_impl`
  calls Python-side `cache`, `visited`, `in-flight`, robots, rate-limit, URL
  preparation, identity keys, and metadata extraction.

These confirm that structured inspect and batch are not finished by writing
more formatting kernels; the caller-side state machine must be ported too.

### 2.4 Dead-code and clone findings

- `dead-code` is dominated by vendored C#/Java/Python tests and is noise for
  this port.
- One relevant finding: `gossamer/research_providers.py::_service_normalize_research`
  is unreachable. It is a generated seam that was never wired. Clean it up only
  after confirming no recorded case depends on it.
- `find-clones` at 0.85 similarity found vendor test duplication, not meaningful
  application duplication. No clone-driven refactor is planned.

### 2.5 Rust/Python surface counts

```text
functions under rust/python-bindings/src/:         206
functions under rust/core/src/frontend/units/:                96
functions under rust/core/src/:                    820
provider classes in gossamer/research_providers.py: 40
parser kernels already in rust/core/src/adapters/: ~170
```

The provider port should reuse the ~170 parser kernels in `rust/core/src/adapters`
rather than porting 40 provider classes as independent units.

### 2.6 Current Rust CLI unsupported-shape map

Source scan of `rust/core/src/frontend/units/*.rs` found these real contract gaps:

| Command | Unsupported shape |
| --- | --- |
| `inspect` | `--structured` |
| `crawl` | `--search-prior` |
| `download` | `--resume`, `--try-mirrors` |
| `cite` | `--enrich`, `--from-pdf` |
| `research` | scholarly category providers outside the Rust taxonomy/kernel set |
| `extract` | full JATS route |
| `batch` | browser strategy (`--use-smart browser`) |
| `search` | none known |

Most other `return unsupported()` calls are malformed-argument guards; they are
acceptable only if they match Python argparse errors. Any supported documented
flag that still returns the generic unsupported message is a port gap.

## 3. Coverage matrix

| Python surface | Rust today | Missing |
| --- | --- | --- |
| CLI help/errors | Frozen and replayed | none known |
| CLI `check` | Full status/content probe | none known |
| CLI `discover` | HTML/sitemap/feed fetch | full toolbox-side resource discovery |
| CLI `cite` | DOI/URL/JSON formatting | `--enrich`, `--from-pdf` |
| CLI `locate-pdf` | OpenAlex live lookup | full OpenAccessLocator flow |
| CLI `download` | Bounded HTTP, validation, errors | mirrors, resume, streaming/multi-candidate loop |
| CLI `extract` | local text/XML/RSS, PDF/Office, URL errors + SSRF/logging, local/URL store, links, tables-as CSV/JSON, paged PDF/Excel, full JATS route | — |
| CLI `research` | taxonomy + scope providers; web search uses the full registry | scholarly category provider fan-out |
| CLI `crawl` | bounded link graph, seeds, search prior, thesaurus expansion, runtime cache/visited/robots state, live BM25 corpus and document ranking | default-off browser backend |
| CLI `search` | all five providers, keys, failover/merge, aliases, fallback notes, cache | none known |
| CLI `inspect` | static fetch + markdown/links/metadata, structured mode, dispatch failures, paging/query selection, runtime cache/visited/robots/throttle, optional sidecar browser strategies | transport retries |
| CLI `batch` | static batch envelope, documented options, dedupe, 500-link cap, metadata parity, runtime cache/visited/robots/throttle, optional sidecar browser strategies | — |
| CLI `cache` | prune/clear/reset | none known |
| MCP schema/tool bodies | frozen schema + planning/envelope kernels | MCP transport and live tool execution |
| Python library | many deterministic kernels delegated to Rust | live orchestration classes remain |

## 4. Rules that apply to every unit

1. Keep CLI flags, `GOSSAMER_*` env vars, cache layout, and 12 MCP tool schemas
   unchanged unless a new ADR explicitly approves a break.
2. Exact stable outputs: stdout, stderr, exit code, JSON key order, counts,
   verdicts, rates, and error text. Normalize only already-named noise.
3. Pure core stays PyO3-free. `rust/core/tests/no_pyo3.rs` must keep passing.
4. No `unsafe`, no `unwrap`/`expect`/`panic!` on recoverable errors. Use
   canonical error structs and `#[expect(lint, reason = "...")]`, never
   `#[allow]`.
5. Thin PyO3 wrappers may hold clock, sleep, filesystem I/O, or provider state
   only until the caller itself is ported. No business logic in wrappers.
6. Browser fallback stays off until SSRF/request interception exists. Do not
   import stealth/bypass/CAPTCHA-solving/auto-consent behavior from Bladebro.
7. Live network results are not replay-pinned unless served from a deterministic
   local sink. Deterministic validation/error cases are replay-pinned.
8. After each unit: `rust-guidelines` narrow section review with guideline IDs,
   `coderadar reindex`, full pytest, app replay, `rust/PORT.md` update, commit
   and push.
9. Do not stop between units for confirmation unless a new ADR decision, a
   failing gate, a `trend.stalled` bench, or a contract break is discovered.

## 5. Unit-by-unit implementation plan

---

### U1. Live provider dispatch (`ResourceAdapter.search`)

**Status:** scholarly provider dispatch and fan-out complete 2026-11-25.

**Priority:** highest. **CodeRadar evidence:** 99 dependents; `affected` shows
provider, browser, HuggingFace, live smoke, and fallback tests.

**Goal**

Move the generic provider call lifecycle into Rust while reusing the existing
Rust parser kernels. Keep per-provider transport details data-driven.

**Target shape**

- New pure-core module: `rust/core/src/providers/live.rs`.
- New registry module: `rust/core/src/providers/registry.rs`, or extend
  `rust/core/src/providers/base.rs` if registry grows too large.
- Extend `rust/core/src/service/search.rs` with the public orchestration kernel:
  `search_provider_plan`, `search_provider_result`, `search_failure_envelope`.
- Thin wrapper: extend `rust/adapter-base-rs` or add `rust/provider-live-rs`.
- Python seam: `ResourceAdapter.search` keeps only clock, sleep, and mutable
  `RateState` until U1d; all decisions/planning delegate to Rust.

**Data types to introduce in core**

```text
ProviderCallPlan {
  provider, url, method, headers, query_params, body, timeout_seconds,
  max_results, retry, gate, cache_key
}

ProviderCallOutcome {
  status, headers, body, parsed_records, error, retry_decision, rate_state
}

ProviderFailure {
  code, message, provider, attempted_urls, retryable, human_action_needed
}
```

**Steps**

1. Use CodeRadar `callees` on `ResourceAdapter.search` and `_search_impl` to
   freeze the exact Python lifecycle: URL preparation → auth injection →
   `inject_auth` → quota gate → HTTP call → parser → normalization → fallback
   note → cache/result return.
2. Add deterministic kernels first:
   - `provider_call_plan(...)`: merges base URL, query params, auth headers,
     API key source, timeout, and max results; returns exact ordered maps.
   - `provider_response_classify(status, headers, body_sample)`: uses existing
     `retryable_status`, `rate_state_from_headers`, and bot-wall markers.
   - `provider_failure_envelope(...)`: canonical error shape including
     provider name via `py_repr`, attempted URL list, and fallback notes.
3. Record parity from `tests/test_providers.py`,
   `tests/test_fix_provider_fallback.py`, `tests/test_browser_provider.py`,
   `tests/test_huggingface.py`, and `tests/test_live_smoke.py`; add explicit
   `--inputs` cases for 401/403/406/429/5xx, malformed JSON, empty body,
   challenge body, and missing-key errors.
4. Wire `ResourceAdapter.search` to delegate planning/classification/failure,
   keeping `httpx` calls in Python for the first slice.
5. Add a Rust app `search_provider` internal unit used by both CLI `search`
   and CLI `research`, with provider selection from
   `service::search::resolve_order` and registry validation from
   `service::research::provider_factory_path`.
6. Replace CLI `research` unsupported branch for non-DDG providers once at
   least one non-DDG provider has a recorded case.
7. Follow `coderadar affected` on `ResourceAdapter.search` before each caller
   edit; browser provider tests and provider fallback tests are required gates.

**Completed slice**

- `provider_request_plan` is implemented and gated 39/39; every adapter now
  supplies declarative `AUTH_POLICY` data and no Python `inject_auth` mutation
  bodies remain.
- Bench is 0.08x: this is a correctness kernel, not a speed port.
- CLI `research --providers` now fans out through the Rust provider helpers and
  `research_merge::merge_scholarly_records`; app replay expanded to 59/59.
- `service::search::{failover_results, merged_results}` are gated 25/25 and
  wired as lazy Python seams; provider calls and logging stay caller-side.
- `stats::fetch_stats_record` is gated 7/7 and owns fetch-stat counters,
  bounded latency window, and FIFO key eviction; Python keeps locking/state.
- `document::structured_html_payload` now backs CLI `inspect --structured`;
  exact text parity verified on `https://example.com`, replay 60/60.
- CLI `locate-pdf` now follows the full OpenAlex → Unpaywall fallback with
  env-gated email and exact source/error envelopes; replay remains 60/60.
- `document::pdf_markdown` now leverages `pdf_oxide` for local PDF extraction;
  replay fixture `extract-local-pdf` brings the app to 61/61.
- `document::office_markdown` leverages `office_oxide` for DOCX/XLSX/PPTX and
  legacy Office formats; replay fixture `extract-local-docx` brings app to 62/62.
- `document::office_structured_payload` now backs `extract --structured` for
  local Office files; replay fixture `extract-structured-docx` brings app to 63/63.
- `download --try-mirrors` now runs the Rust candidate loop with replay case
  `download-mirrors-blocked`; app replay is 64/64.
- `download --resume` now owns Range/If-Range, Content-Range validation,
  append/restart paths, and resume state; app replay is 65/65.
- CLI crawl now accepts `--seed-urls` and `--search-prior`; replay case
  `crawl-seed-ssrf` brings app replay to 66/66.
- `gossamer-mcp` now owns JSON-RPC framing and frozen protocol envelopes;
  all 12 tool names dispatch through Rust, with Python-parity fixtures for
  protocol shapes and deterministic tool errors (`tests/test_rust_mcp_transport.py`).
- CLI `cite` now supports `--enrich` (no adapter, best-effort no-op) and
  `--from-pdf` via `document::pdf_markdown` + `cite::find_doi_in_text`.
- CLI `research` now dispatches all legal/patent/financial/geo providers in
  Rust through the existing adapter kernels, with HTTP status checks and
  provider-specific error envelopes. Four live calls matched Python exactly.
- MCP tool bodies now all execute in Rust: `inspect_html_page` directly,
  `web_search` through the Rust DDG parser, and the remaining nine through
  the sibling pure Rust CLI binary with tool-specific JSON formatting.
  Python protocol fixtures cover all 12 names.
- Retry verdicts now flow through Rust as well; gate extended to 39/39 with
  quota, permanent status, transient status, transport, final attempt,
  Retry-After cap, and jitter-cap parity cases.
- CLI `research --provider crossref`, `--provider openalex`,
  `--provider zenodo`, `--provider huggingface`, `--provider huggingface-papers`,
  `--provider semanticscholar`, and `--provider arxiv` are live Rust provider
  dispatches; manual
  live parity verified (exact stdout for Hugging Face; parsed JSON equal with
  only provider response key ordering variation for OpenAlex), not replay-pinned.
- `py_dumps` float formatting now matches Python repr for scientific notation.
- `document::spreadsheet_tables` now renders XLSX/XLS/XLSB as Python-compatible
  `tables_as=csv` or `tables_as=json`; `jsonfmt::py_dumps_pretty` supplies
  `json.dumps(indent=2)` formatting. Replay cases `extract-xlsx-csv` and
  `extract-xlsx-json` bring the app to 68/68.
- `extract --store` now supports URLs and preserves Python-relative store paths;
  document envelopes report links from the pure-core scanner. Replay case
  `extract-store-docx` brings the app to 69/69.
- `document::document_page_range` now backs CLI `extract --pages` for PDF and
  Excel sources with exact page fields and Python error strings. Replay cases
  `extract-pdf-pages` and `extract-pdf-pages-oob` bring the app to 71/71.
- CLI `search --search-only` now resolves all frozen provider aliases and
  emits Python's `provider_fallback` note for recognized-but-unregistered
  engines. Replay case `search-empty-query-known-provider` brings the app to
  72/72.
- CLI `inspect` now maps fetch failures through Python's dispatch verdicts
  for `auto`/`static`/`browser`, including structured-mode labels; all six
  live 404 combinations match the oracle exactly.
- CLI `batch` now accepts all documented options and emits Python-compatible
  metadata for `auto`/`static`/`browser`; duplicate URLs remain deduped.
- CLI `inspect` now computes Python's truncation flag and query-section
  envelope; `inspect` and `batch` both use the 500-link candidate cap.
- `gossamer::runtime` now owns page-cache, visited/in-flight, robots and domain
  throttle state; `inspect`, `batch` and `crawl` are wired to it and cache
  entries are cross-compatible with the Python oracle.
- CLI `extract` now performs local JATS conversion and the EuropePMC/PLOS
  route with Python-compatible cache envelopes and budget truncation.
- `service::crawl` now embeds the Python thesaurus and uses the 40-word topic
  vocabulary; live crawl query echoes, term hits, and page records match.
- CLI `extract` now validates SSRF before URL routing and logs URL failures
  with Python's exact stderr prefix. Replay case `extract-ssrf-url` brings the
  app to 73/73.

**Exit criteria**

- Gate 100%; live smoke tests unchanged; CLI `search --provider <known>` and
  `research --provider <known>` no longer return unsupported for supported
  providers.
- Auth/key injection, rate-state mutation, and failover are either Rust-owned
  or explicitly documented as the next slice.

**Follow-on status:** U1 is complete, including the live Google/Bing/Exa/
browser transports, key resolution, registration, and cache (ADR-026). Python
provider classes remain the supported oracle/API; no provider transport is
still Python-only.

**Risks**

- Provider-specific `inject_auth` behavior differs across 40 classes.
- Live results are nondeterministic; pin only decision kernels and errors.
- Do not change provider aliases or unknown-provider envelopes.

---

### U2. Live fetch transport and structured inspect

**Priority:** second. **Evidence:** `inspect_html_page` 89 dependents;
`inspect_html_structured` 19; `_dispatch_fetch` 7; diagnose shows unresolved
cache/visited/in-flight/robots/rate calls in structured impl.

**Goal**

Extend Rust from static one-shot fetch to the full deterministic fetch state
machine, then wire structured inspect.

**Target shape**

- Extend `rust/core/src/service/fetch.rs` with:
  `fetch_attempt_plan`, `fetch_retry_decision`, `fetch_cache_decision`,
  `structured_inspect_plan`.
- New `rust/core/src/service/fetch_transport.rs` for HTTP status/body
  classification and bounded response handling.
- Extend `rust/core/src/frontend/units/inspect.rs` to support `--structured`.
- Keep browser process calls behind the existing isolation boundary and off by
  default.

**Steps**

1. Port `_fetch_html_dispatch` bookkeeping into a deterministic stats kernel:
   latency bucket, bytes, domain, error class. Existing `FetchStats` stays the
   public payload.
2. Add retry and status kernels using `providers::base::retryable_status` and
   `retry_decision`; pin exact retry counts and delays.
3. Add cache-decision kernel covering strategy compatibility, stale entry
   acceptance, and page-cache key construction; do not move filesystem I/O yet.
4. Add `structured_inspect_plan` that maps a fetched HTML result plus token
   budget into the exact structured payload shape: markdown, links, tables,
   navigation fields, guard fields, budget status.
5. Wire CLI `inspect --structured` through the new plan and remove its
   unsupported branch.
6. Only then consider browser escalation. The first browser slice must keep
   `GOSSAMER_BROWSER_FALLBACK` default off and preserve process isolation.

**Exit criteria**

- `inspect --structured` parity on local fixture and live static URL.
- Retry/cache cases recorded and gated.
- Browser fallback remains disabled by default; no SSRF bypass behavior added.

**Risks**

- Cache and visited state are shared with toolbox methods; partial ports can
  change cache-hit flags.
- Structured payloads include token-budget shrinking, which must remain exact.

---

### U3. Full document extraction execution

**Priority:** third. **Evidence:** `extract_document` 86 dependents, complexity
29; CLI `extract` is the most complex Rust unit (50).

**Goal**

Move the document execution router into Rust while keeping binary decoders
behind narrow adapter interfaces.

**Target shape**

- Extend `rust/core/src/document.rs` with `document_route`, `document_result`,
  `document_error`, `jats_route_decision`.
- New `rust/core/src/document_execution.rs` for local/remote source dispatch
  planning.
- Keep PDF/Office byte decoding behind a trait or explicit kernel boundary;
  do not bundle or auto-download external binaries.

**Steps**

1. Record parity for `_extract_from_bytes`, `_fetch_document_url`,
   `_finish_document`, `_try_jats_route`, `_finish_jats_result`.
2. Add a Rust route kernel that decides: local vs URL, suffix acceptance,
   structured vs flat, JATS vs OA vs direct fetch, store vs pages.
3. Wire CLI `extract` to the route kernel and remove its inline suffix/pages
   validation duplication.
4. Add binary-format errors first (exact unsupported messages), then wire
   decoders that already exist as Rust kernels (`meta_oxide`, `office_oxide`
   research ADRs).
5. Add paged PDF/Excel extraction only after page-range planning is recorded.
6. Add `tables-as csv` and URL `--store` as separate slices.

**Exit criteria**

- CLI `extract` no longer returns unsupported for any documented input shape
  that the Python oracle handles.
- Binary decoder absence produces exact Python error, not a generic failure.

**Risks**

- `DocumentExtractor._inspect_html_structured_impl` shares state with U2; do
  not duplicate its cache/visited logic.
- JATS route has 27 complexity and multiple provenance fields.

---

### U4. Batch inspection side effects

**Priority:** fourth. **Evidence:** `batch_inspect_pages` 37 dependents;
diagnose shows unresolved cache/visited/in-flight/robots/rate calls.

**Goal**

Move batch orchestration state into Rust after U2 provides fetch kernels.

**Target shape**

- Extend `rust/core/src/service/fetch.rs` with `batch_plan`,
  `batch_entry_finalize`, `batch_state_decision`.
- Extend `rust/core/src/frontend/units/batch.rs` to own cache/visited/in-flight state for
  the CLI path.

**Steps**

1. Record `_service_normalize_batch_results` is already done; extend with
   `_service_batch_plan` covering dedupe, URL preparation, robots checks, and
   rate gaps.
2. Replace Python `batch_inspect_pages_impl` side effects with Rust seams, one
   state family at a time: visited → cache → in-flight → robots → rate.
3. Add browser strategy only after U2 browser support exists.
4. Pin exact rejection records for invalid/SSRF URLs; already present in CLI
   but must remain byte-identical.

**Exit criteria**

- Batch cache-hit and visited flags match Python for repeated URLs.
- Browser strategy unsupported branch removed or explicitly documented as
  blocked by U2.

---

### U5. Download advanced modes

**Priority:** fifth. **Evidence:** `DownloadService.download_file` complexity
61 / 342 lines; CLI unsupported for `--resume` and `--try-mirrors`.

**Goal**

Complete the download caller using existing core kernels.

**Target shape**

- Extend `rust/core/src/downloader.rs` with `resume_plan`, `resume_finish`,
  `mirror_attempt_plan`, `mirror_failure_plan`.
- Reuse `candidate_list`, `finalize_candidates`, `http_error`,
  `validate_finished_file`, `download_bytes`.
- Extend `rust/core/src/frontend/units/download.rs` to parse and execute both flags.

**Steps**

1. Parse `--try-mirrors URL [URL ...]` greedily until the next known flag;
   preserve argparse's "expected at least one argument" error text.
2. For each candidate, call the existing single-download Rust path and collect
   attempt envelopes in exact Python order.
3. Terminal errors (`invalid_argument`, `file_exists`) must stop the loop;
   other errors proceed; final envelope comes from `finalize_candidates`.
4. Add resume state kernel: existing partial bytes, Range/If-Range headers,
   status 200 vs 206 handling, append/restart decision, cleanup paths.
5. Record from `tests/test_downloader.py`, including its local HTTP server
   routes for resume and range behavior.
6. Keep live redirect/UA differences out of replay; pin local-server cases.

**Exit criteria**

- `download --try-mirrors` and `download --resume` no longer return unsupported.
- Gate covers success, mirror fallback, terminal error, all-failed, and
  human-action-needed shapes.

---

### U6. MCP transport and live tool bodies

**Priority:** sixth. **Evidence:** 12 frozen tools; `mcp_dispatch` has only
planning/envelope kernels; `gossamer/mcp_server.py::build_server` still owns
server wiring.

**Goal**

Own MCP transport and live tool execution without changing the frozen schema.

**Target shape**

- New pure-core module `rust/core/src/mcp_transport.rs` for request parsing,
  tool dispatch, and response envelopes.
- Extend `rust/core/src/mcp_dispatch/mod.rs` to call the U1–U5 kernels for each
  of the 12 tools.
- Rust app gains an MCP subcommand or server mode only if the existing CLI
  contract already exposes it; otherwise use a separate binary target and keep
  the front door unchanged.

**Steps**

1. Freeze and replay all 12 tool request/response envelopes from
   `rust/fixtures/mcp_schema.json` and `tests/test_p8_tool_registry.py`.
2. Implement generic argument coercion by reusing `ensure_str_list`,
   `tool_arguments`, and `tool_envelope`.
3. Wire each tool body to the corresponding Rust caller: `web_search` → U1,
   `inspect_html_page` → U2, `batch_inspect_pages` → U4, `download_file` → U5,
   `extract_document` → U3, `discover_resources` → CLI discover kernels,
   `crawl` → U7, `manage_cache` → existing cache unit, `research_by_category`
   → U8, `export_citations` → citation kernels, `check_sources` → check unit.
4. Add transport only after body parity; protocol framing is separate from
   business logic.
5. Do not add, remove, rename, or redesign any tool. Schema changes require a
   new ADR.

**Exit criteria**

- All 12 tool bodies execute through Rust with frozen schema and exact envelope
  shape.
- MCP transport replay covers initialize/list-tools/call-tool/error shapes.

---

### U7. Full crawl loop

**Priority:** seventh. **Evidence:** `Crawler.crawl` complexity 68; CLI crawl
unsupported for `--search-prior`; seed URLs ignored.

**Goal**

Move the real crawl state machine into Rust after U2/U4 provide fetch and
visited/cache state.

**Target shape**

- New `rust/core/src/service/crawl_loop.rs`.
- Extend `rust/core/src/frontend/units/crawl.rs` to use it.

**Steps**

1. Split `Crawler.crawl` into kernels: root validation, frontier insert,
   frontier scoring, fetch batch, document routing, error recording, and final
   envelope.
2. Reuse all existing crawl kernels in `rust/core/src/service/crawl.rs`.
3. Add search-prior kernel using U1 results.
4. Add seed URL normalization and dedupe using existing URL kernels.
5. Add robots/cache side effects after U2/U4 state is Rust-owned.
6. Pin deterministic local-server crawl cases; do not replay live web crawls.

**Exit criteria**

- CLI crawl supports documented flags and matches Python on local fixture.
- No unsupported branch for supported crawl flags.

---

### U8. Research provider fan-out

**Priority:** eighth. **Evidence:** `WebResearcherToolbox.research` 19 dependents
/ 156 lines; `search_category` complexity 21; 40 provider classes.

**Goal**

Replace the DuckDuckGo-only CLI research path with full provider fan-out built
on U1 and existing parser kernels.

**Steps**

1. Move category/provider selection into `rust/core/src/service/research.rs`.
2. Add provider fan-out planner: provider order, per-provider max results,
   dedupe, merge, and error aggregation.
3. Wire `research --provider` and `--providers` to U1 dispatch.
4. Reuse `research_merge::merge_scholarly_records`, `normalize_records`,
   `provider_order`, and `research_plan`.
5. Add recorded cases for category taxonomy, unknown provider, empty results,
   partial provider failure, and all-provider failure.
6. Keep live provider responses out of replay unless served locally.

**Exit criteria**

- CLI `research` no longer returns unsupported for known providers.
- Error envelopes and provider notes match Python exactly.

---

### U9. Resource store, open access, and citations integration

**Status:** done 2026-11-27.

- `resourcestore::store_url_decision` owns SSRF/size/suffix/magic/digest/filename
  decisions; Python `ResourceStore` delegates `_store_url` and `_write_bytes`.
- `openaccess::locate_result` owns the full locator envelope, fallback, merge,
  error, and status branches; Python keeps only injected provider calls.
- Citation enrichment keeps `cite::enrichment_plan`; adapter calls stay caller-side.

### U10. Final cutover and wrapper retirement

**Status:** done 2026-11-27 for the production launcher; the PyO3 API is
retained as a supported shipping surface.

- Installed `gossamer` / `gossamer-mcp` scripts and `bin/` shims launch Rust
  binaries through `gossamer.launcher`. ADR-017 records the contract.
- ADR-018 records the decision not to add a `text-links` CLI command.
- ADR-016 fixes the MSRV at Rust 1.97; Linux CI validates the pure app.
- PyO3 wrappers are a supported API and the parity oracle, off the shipped
  CLI/MCP path. Harness crates remain oracle references. U11 is a future
  decision, not a scheduled removal.

### U11. PyO3 oracle/compatibility wrapper retirement

**Status:** not scheduled. `v0.14.0` ships the PyO3 bindings as a supported
API alongside the Rust CLI/MCP; retirement would require a future ADR and is
not a functional port gap.

**Current state:**

- 24 PyO3 crates.
- 22 Python modules with generated Rust delegation blocks.
- 24 `python/*/__init__.py` compatibility shims.
- The production launcher already uses the Rust binary.
- Python wrappers remain for the parity oracle and Python library compatibility.

#### When to clean up

Do not remove them until all of these are true:

1. The pure Rust app has passed production acceptance.
2. The Python package is formally declared oracle-only, not a supported runtime API.
3. The `test_rust_parity_*` suite has been migrated to Rust CLI tests or
   intentionally retired.
4. No external consumer depends on the Python library API.
5. At least one stable release has shipped without the Python fallback path.

#### How to retire, if that is the decision

1. Remove generated `rust-anything` blocks from `gossamer/*.py`.
2. Delete the PyO3 crates and `python/` shims, or move them to an archive branch.
3. Remove `pyo3`, `maturin`, and extension-building packaging from
   `pyproject.toml`.
4. Rewrite parity tests to invoke `gossamer.exe` / `gossamer-mcp.exe`.
5. Keep the pure Python source only if it remains a supported reference
   implementation; otherwise archive it too.
6. Run full pytest, replay, and `cutover.sh --check`.

#### If they are kept

Treat them as oracle infrastructure:

- Add a regeneration check that preserves `_service_*` names and
  `port_message` mappings.
- Forbid new business logic in wrappers.
- Document that they are not on the production path.
- Run the oracle suite in CI.

**Recommendation:** defer removal; add a regeneration guard now. Removing them
today would weaken the parity oracle without improving the shipped app.

---

## 6. Recommended execution order

```text
U1 live provider dispatch
  → U2 fetch transport + structured inspect
    → U3 document execution
      → U4 batch side effects
        → U5 download advanced modes
          → U6 MCP transport/tool bodies
            → U7 full crawl loop
              → U8 research fan-out
                → U9 resource/OA/citations integration
                  → U10 final cutover
                    → production acceptance
                      → U11 wrapper-retirement decision (conditional)
```

U11 is post-acceptance cleanup; it does not block U10 or feature parity.

Rationale: U1 is highest fan-in and unblocks CLI search/research and MCP.
U2 unblocks structured inspect and batch. U3 depends on U2 for fetched HTML.
U6 should wait until tool bodies have Rust callers. U7 waits on visited/cache
state. Cutover waits until no documented Python feature is missing.

## 7. Per-unit working checklist

For every unit above:

- [x] CodeRadar `affected` reviewed before touching callers.
- [x] Gate command recorded: `rust-anything record <crate> --from-tests -- <runner>`.
- [x] Explicit invalid-input cases added with `record --inputs` when the gate
      reports unreached error paths.
- [x] `rust-anything build` succeeds.
- [x] `rust-anything diff/gate/enable` applied per shipped unit; kill switches documented.
- [x] `rust-guidelines` narrow section review, citing guideline IDs.
- [x] `coderadar reindex` after code changes.
- [x] Full pytest green (11,486 passed / 36 skipped).
- [x] `rust-anything app replay` at 77/77.
- [x] `rust/PORT.md` and this plan updated.
- [x] `git diff --check`, commit, push.

## 8. Verification command set

Run from `D:/User/Documents/Rust/gossamer`:

```bash
# Rust verification
cd rust
cargo fmt --all
cargo test -p gossamer-web
cargo clippy --workspace --all-targets -- -D warnings
cd ..

# Python oracle
.venv/Scripts/python.exe -m pytest -q -p no:cacheprovider

# App replay
rust-anything app replay . --build "rust/app/target/debug/gossamer.exe"

# Graph refresh
C:/Users/Main/.venv/Scripts/coderadar.exe reindex
C:/Users/Main/.venv/Scripts/coderadar.exe annotations-on gossamer/cli.py::main

# Final hygiene
git diff --check
```

## 9. ADR triggers

A new ADR is required if any of these changes:

- CLI flag or subcommand surface changes.
- Any `GOSSAMER_*` env var name/default changes.
- MCP tool names, descriptions, enums, or required fields change.
- Cache directory layout or key format changes.
- Browser fallback becomes default-on before SSRF/request interception exists.
- `text-links-rs` gains a new CLI command.

## 10. Known non-goals for this plan

- No DonSeTch code, text, tests, docs, assets, or marker tables copied.
- No Bladebro dependency, bundling, auto-download, or stealth/bypass posture.
- No CAPTCHA solving, auto-consent clicking, real-profile browser lanes, or
  headful-by-default browser behavior.
- No live provider responses pinned into replay without a deterministic sink.
- No schema/CLI contract break without an ADR.

## 11. Appendix: CodeRadar commands used

```bash
C:/Users/Main/.venv/Scripts/coderadar.exe reindex
C:/Users/Main/.venv/Scripts/coderadar.exe annotations-on gossamer/cli.py::main
C:/Users/Main/.venv/Scripts/coderadar.exe callees gossamer/cli.py::main
C:/Users/Main/.venv/Scripts/coderadar.exe affected gossamer/search_providers.py::ResourceAdapter.search --max-depth 2
C:/Users/Main/.venv/Scripts/coderadar.exe affected gossamer/agent_tools.py::WebResearcherToolbox.inspect_html_structured --max-depth 2
C:/Users/Main/.venv/Scripts/coderadar.exe diagnose --unresolved --low-confidence
C:/Users/Main/.venv/Scripts/coderadar.exe dead-code --min-confidence 0.7 --max-findings 30
C:/Users/Main/.venv/Scripts/coderadar.exe find-clones --min-lines 12 --min-similarity 0.85 --max-groups 20
C:/Users/Main/.venv/Scripts/coderadar.exe query 'functions select id, name, caller_count, line_count where caller_count >= 8 and not file_path starts_with "tests" and not file_path starts_with "vendor" order by caller_count desc limit 40' --format json
C:/Users/Main/.venv/Scripts/coderadar.exe query 'functions select id, name, complexity, line_count where file_path starts_with "gossamer/" and complexity >= 20 order by complexity desc limit 30' --format json
```
