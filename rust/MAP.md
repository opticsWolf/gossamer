# Rust port map

Goal: standalone pure Rust app with PyO3 thin wrappers for Python compatibility.
Branch: `dev_rustify`. Source of branch: `dev_browser` @ `ab2b18f`.
Session started: 2026-11-22.

## Decisions

See [DECISIONS.md](DECISIONS.md). Current ADRs: 001–013. ADR-012 chooses one pure Rust core
crate with thin PyO3 wrappers; ADR-013 fixes the orchestration cutover order and lift rule.

## Units

| Unit | Wave | LOC | Status | Owner | Next action |
|---|---:|---:|---|---|---|
| `gossamer/skills/` | 0 | 140 | done (2026-11-22) | this session | gate passed; wired to `skills`; 662/662 diff, 21/21 replay |
| `scripts/` | 0 | 150 | done (2026-11-22) | this session | two crates gated; wired to `audit-cargo` and `verify-bundled-assets` |
| `gossamer/` | 1 | 17,931 | done (2026-11-22) | this session | ADR-012 pure-core cutover complete; all `_core` kernels lifted; Python wrappers stay as compatibility surface |
| `benchmarks.py` | 2 | 321 | done (2026-11-22) | this session | all benchmark modes in Rust; timing fields normalized in replay |
| `gossamer/text_links.py` | 1 | 49 | done (2026-11-22) | this session | 211/211; delegates to pure core scanner |

`rust-anything map --write` generates the measured `rust/PORT_MAP.md`; this file is the plan and
the claims. Check them against each other at every checkpoint.

## Checkpoint 0 — wave 0, unit 1 done (2026-11-22)

- `rust/skills-rs`: gate passed (662/662 cases, 268 Rust LOC / 139 Python LOC, 1.9x).
- Bench: overall 1.51x geometric mean; `default_destinations` 8.53x, `install` 1.76x,
  `skill_description` 1.36x, `skill_text` 1.29x; `skill_names` 0.29x (keep original for now).
- `rust/app` front door replay: 21/21 cases passed; fallback rate 85.7% (18/21).
- Still kept in the original: `iter_skills`, `SkillNotFound`, `InstallResult` (see `PORT_MAP.md`).
- Next: claim `scripts/`, then research the dynamic-code blocker for `gossamer/`.

## Checkpoint 0 — wave 0 complete (2026-11-22)

- `rust/audit-cargo-rs`: gate passed, 216/216 cases, 65 Rust LOC / 77 Python LOC (0.8x).
- `rust/verify-bundled-assets-rs`: gate passed, 10/10 cases, 164 Rust LOC / 71 Python LOC (2.3x).
- Two crates were needed because the unit contains two `main` functions.
- `audit-cargo` parses Cargo.lock in Rust; the OSV query still falls back to Python.
- `verify-bundled-assets` checks wheels/sdists in Rust via `check_path`; PyO3 `check` stays faithful
  to the non-Path error contract. Rust unit tests cover the fixtures.
- Added `rust/original_entry.py` shim so replay can reach all three original entry points.
- Review fixes applied: malformed `skills install` args fall back before emitting text;
  `verify-bundled-assets` prevalidates all artifacts before printing; six regression cases added.
- Added a Cargo workspace at `rust/Cargo.toml` with `rust/port-error` for canonical port errors.
  `pyo3/extension-module` is now opt-in for port crates so the app binary can build without it.
- Front door replay: **32/32 cases passed**, fallback rate **68.8%** (22/32).
- Wave 0 is complete. Next: research the dynamic-code blocker for `gossamer/` (ADR-003).

## Checkpoint 1 — wave 1 research done (2026-11-22)

- `rust/research/dynamic-code.md`: the only true dynamic import is the 27-entry adapter factory
  in `research_categories.py`; it maps cleanly to static dispatch. No code generation needed.
- ADR-006 dependency research written for all eight `unknown` dependencies: `browser-oxide`,
  `citeproc`, `ddgs`, `jailguard`, `mcp`, `office-oxide`, `pdf-oxide`, `tiktoken`.
- `rust-anything analyze gossamer/` finds 39 files: 24 ready, 14 caution, 1 blocked. The whole
  package is too large to bridge as one unit; proceed file-by-file, starting with thin `_core`
  wrappers (`text_links.py`, `ssrf.py`, `budget.py`) before stateful/IO-heavy modules.
- Notes: many `gossamer/` modules already delegate to `gossamer._core`; see
  `rust/research/core-wrapper-modules.md`. Reuse those algorithms rather than reimplementing them.
- First file port: `gossamer/text_links.py` -> `rust/text-links-rs`, gate passed, 211/211 cases.
  Not wired into `rust/app` yet: there is no CLI command that calls `extract_links` directly.
- ADR-012 pure core at `rust/core/`: crates.io name `gossamer-web`, internal lib name `gossamer`.
  It now owns all deterministic kernels, including `adapters::{common,patents,finance,misc,legal,scholar}`,
  `textlinks`, `compat`, `urlparts`, `urls`, `dedupe`, `cite`, `fetch`, `guard`, `jats`, `jats_mml`,
  `metaextract`, `robots`, `sections`, `tables`, `cacheutils`, `categories`, `miscutils`, `ssrf`,
  `tokens`, `xmlatom`, and `budget`. Legacy `rust/python-bindings/src/*.rs` modules are thin PyO3 or logging adapters;
  `text-links-rs` delegates to the core scanner.
- `rust/core/tests/no_pyo3.rs` enforces ADR-012: no PyO3 dependency or PyO3 types in core source.
- Verification: core crate 67 unit tests + 2 guard tests + 53 doctests, `text-links-rs` gate
  211/211, wheel rebuild, full `pytest -q -p no:cacheprovider` 11391 passed / 36 skipped,
  app replay 32/32.

## Checkpoint 2 — wave 1 complete (2026-11-22)

- All deterministic `_core` kernels now live in `rust/core/`; `rust/python-bindings/src/*.rs` files are thin
  compatibility surfaces. No PyO3 tokens or interpreter-global business state remain in core.
- Adapter cutover order: `common` → `patents` → `finance` → `misc` → `legal` → `scholar`.
  Each unit uses canonical `AdapterError` values and explicit `Option<u32>` interpreter-version
  inputs where CPython error spellings vary.
- Core invariants: `rust/core/tests/no_pyo3.rs` passes; no unsafe code; immutable regex caches are
  documented as performance-only; panic messages include offending values.
- Verification: 67 unit + 2 guard + 53 doctests, clippy workspace clean, wheel rebuilt,
  full Python suite 11391 passed / 36 skipped, `text-links-rs` gate 211/211, app replay 32/32.
- Fallback remains 68.8% (22/32): expected because the standalone front door does not yet cover
  Python orchestration. Wave 2 / final cutover must drive this to 0%.
- Next: wave 2 (`benchmarks.py`) and then Python orchestration modules (`cache.py`, `document.py`,
  `search.py`, `mcp_server.py`, `cli.py`) under a new checkpoint and ADR if CLI/schema breaks.

## Checkpoint 3 — wave 2 complete (2026-11-22)

- `benchmarks.py` was bridged as `rust/benchmarks-rs`. All benchmark modes are implemented in Rust
  and wired to the front door: default suite, `--guard`, and `--corpus`.
- Wall-clock values are inherently variable, so app replay uses named normalizers for `ms`,
  speedup, and p50/p95 fields. All deterministic values (counts, verdicts, rates, skip reasons)
  are compared exactly. `--help` and unknown flags fall back before Rust writes output.
- `rust/benchmarks-rs` gate passed: 4/4 recorded cases (`arrow`, `load_guard_corpus`,
  `bench_guard_corpus`), no unsafe, no unimplemented kernels, clippy clean.
- Front door replay: **39/39 cases passed**, fallback rate **66.7%** (26/39). App cases include
  all three benchmark modes plus help/unknown-flag fallbacks; guard corpus fixtures are snapshotted
  with `--fresh`.
- Full verification: core/workspace tests, clippy, wheel rebuild, and Python suite
  (11391 passed / 36 skipped) all passed.
- Next: Python orchestration modules (`cache.py`, `document.py`, `search.py`, `mcp_server.py`,
  `cli.py`) under a new ADR if CLI/env/MCP contracts change.

## Checkpoint 4 — orchestration starts: ADR-013 and cache (2026-11-23)

- ADR-013 fixes the cutover order and the lift rule: ADR first, then cache, document, provider
  dispatch, search, MCP, CLI; lift only at 100% replay and 0% fallback.
- `gossamer/cache.py` behavior is now implemented in `gossamer::cache` and wired to the existing
  `cache` front-door command behind `RUST_ANYTHING_UNIT_CACHE`. Caller-supplied time keeps TTL and
  expiry deterministic; disk writes are atomic; `clear` removes only cache-owned files.
- App cases added for `cache --action prune|clear|reset` with a deterministic cache fixture.
- Front door replay: **42/42 cases passed**, fallback rate **61.9%** (26/42).
- Core tests: 69 unit + 2 guard + 53 doctests. Full Python suite: 11391 passed / 36 skipped.
- Next: `gossamer/document.py`.

## Checkpoint 5 — document URL preparation (2026-11-23)

- `gossamer/document.py` URL preparation is implemented in `gossamer::document`: normalization,
  SSRF validation, canonical error class, and the same recoverable JSON records Python returns.
- Front door handles `inspect` and `batch` when every URL is rejected before network I/O.
  Successful fetches and other document paths still fall back until their fixtures exist.
- stderr warning text for blocked non-public URLs is preserved exactly.
- Front door replay: **42/42 cases passed**, fallback rate **57.1%** (24/42).
- Next: provider/research dispatch.

## Checkpoint 6 — research taxonomy (2026-11-23)

- The static `CATEGORIES` table is now generated into `gossamer::taxonomy` and served by the
  `categories` front-door command. Order, descriptions, provider order, and Python
  `json.dumps(indent=2)` formatting are checked in as data.
- Front door replay: **42/42 cases passed**, fallback rate **54.8%** (23/42).
- Next: `gossamer/search.py`.

## Checkpoint 7 — search provider errors (2026-11-23)

- Provider alias resolution and unknown-provider error payloads moved to `gossamer::search`.
- `gossamer search --search-only --provider <unknown>` is handled in Rust; live searches still fall
  back until deterministic provider fixtures exist.
- Front door replay: **43/43 cases passed**, fallback rate **53.5%** (23/43).
- Next: `gossamer/mcp_server.py` schema replay.

## Checkpoint 8 — MCP schema replay (2026-11-23)

- The 12-tool MCP `list_tools()` payload is frozen in `gossamer::mcp` and compared against
  `rust/fixtures/mcp_schema.json` by Rust tests. Names, descriptions, enums, and required fields are
  external contract data.
- Python MCP tests continue to validate the live server against `TOOL_REGISTRY`; no schema changed.
- Core tests: 71 unit + 2 guard + 53 doctests.
- Next: `gossamer/cli.py`, then lift at 100% replay and 0% fallback.

## Checkpoint 9 — CLI contract and replay zero-fallback (2026-11-23)

- Frozen argparse help/error output in `gossamer::cli_help` now covers root help, no-args,
  subcommand help, benchmark/skill argparse errors, and the mixed unsupported-artifact traceback.
- Front-door dispatch handles every recorded case without Python: **43/43 cases passed**,
  fallback rate **0.0%** (0/43). The ADR-013 lift precondition is met.
- Python remains installed as the reference oracle and supported PyO3 API; the installed CLI/MCP path is Rust.
- Next: `rust-anything app lift`, then final verification.

## Checkpoint 10 — lift (2026-11-23)

- `rust-anything app lift .` succeeded. `rust/app` is now a pure Rust binary with no Python
  fallback path or kill switches; generated PyO3 binding files were removed from unit crates.
- Lift checklist: all unit/dependency checks passed; replay 43/43 against the lifted binary,
  fallback rate 0; trycmd cases pass with nine filesystem/snapshot cases skipped because trycmd's
  sandbox does not reproduce `rust-anything app replay` fixtures byte-for-byte.
- `rust/cutover.sh` walks through the remaining user-owned launcher/packaging steps.
- Final verification: workspace tests and clippy clean, root `cargo check` OK, maturin OK, Python
  suite 11391 passed / 36 skipped, `git diff --check` clean apart from LF→CRLF warnings.

## Checkpoint 11 — config resolution (2026-11-23)

- Orchestration units now live in `rust/core` (ADR-014 in `rust/PORT.md` decision 1);
  `rust/<unit>-rs` crates are thin binding harnesses only.
- Unit 1 (`gossamer/env.py` + `gossamer/settings.py`) ported to `gossamer::config`
  and enabled through `rust/config-rs`: 24/24 recorded cases, gate passed,
  bench 0.96x, Python suite 11397 passed / 36 skipped.
- Completed after this checkpoint: `documents` payload schema, `service::fetch`,
  and `service::search`/`providers` (ADR-026).

## Checkpoint 12 — documents payload schema (2026-11-23)

- Unit 2 moved the deterministic payload helpers into `gossamer::documents`
  and enabled `rust/documents-rs` over `gossamer/structured_parser.py` and
  `gossamer/models.py`: 10/10 recorded cases, gate passed, bench 0.39x.
  Pydantic classes and binary extractors stay in Python.
- The following `service::fetch` unit is also complete; see Checkpoint 13.

## Checkpoint 13 — service::fetch kernels (2026-11-23)

- Unit 3 moved the deterministic FetchService decisions into
  `gossamer::service::fetch` and enabled `rust/fetch-service-rs`: 25/25
  recorded cases, gate passed, bench 0.62x. Network dispatch, browser
  escalation and `batch_inspect_pages_impl` remain in Python.
- `service::search` + `providers`: complete. Rust owns the deterministic
  failover/merge/provider-order kernels and the live DuckDuckGo, Google,
  Bing, Exa, and browser-sidecar transports (ADR-026). Python provider
  classes remain the supported oracle/API.

## Research prerequisites

- Done: `rust/research/dynamic-code.md` — blocker for `gossamer/` (ADR-003).
- Done: one ADR-006 research file each for `jailguard`, `browser-oxide`, `citeproc`, `ddgs`, `mcp`,
  `office-oxide`, `pdf-oxide`, `tiktoken`.
- Partial mappings: record gaps for `bs4` → `quick-xml`/`scraper` and `pydantic` → `serde`/`garde`
  (ADR-007).
- First unit risks: `string-offsets`, `generators`, `importlib.resources` behavior, `exceptions`.

## Out of scope for the Rust binary

- pytest, pytest-asyncio, pytest-xdist — test tooling only (ADR-006).
- DonSeTch/Bladebro-derived features not already in `dev_browser` — review docs only.
- Browser bypass/stealth posture; keep the current isolation and wall semantics.
- Full interactive browser driver (`act`, `state`, `run`, `vision`) — not part of gossamer.

## Open questions

- Minimum supported Rust version and packaging targets beyond Windows 11 / Linux x86_64.
- Exact crate choices for each `unknown` runtime dependency (research-derived; round 2).
- U11 wrapper retirement is not scheduled: `v0.14.0` ships the PyO3 API alongside the Rust CLI/MCP. Any future retirement would require a new ADR.
- Whether `benchmarks.py` becomes a Rust subcommand or stays a standalone binary.

## Checkpoints

Stop after wave 0, wave 1, and wave 2. At each checkpoint update this file, write
`rust/HANDOFF.md`, run `rust-anything map --write`, and report gate, replay, fallback rate, and
remaining risks before continuing.


## Single-crate packaging (2026-11-29)

- `rust/core` is now the whole shipping Rust package `gossamer-web`: library,
  `gossamer` CLI, `gossamer-mcp`, command bodies, and embedded `meta_oxide`.
- `rust/app` is gone as a package. The compatibility helper crates remain only
  as oracle references; the shipping copies live under
  `rust/core/src/frontend/units/`.
- `cargo package -p gossamer-web` verifies a self-contained tarball with no
  path-only dependencies. `dev-tools` gates `benchmarks`, `audit-cargo`, and
  `verify-bundled-assets`; `skills` stays user-facing.
- Replay remains 77/77; full Python suite remains 11488 passed / 36 skipped.

## Checkpoint 14 — resource-store execution (2026-11-30)

- `gossamer::resourcestore::ResourceStore` now executes stored-resource
  persistence instead of returning an empty manifest. It reuses the existing
  pure decisions, adds safe atomic writes, URL/digest dedupe, Markdown
  rewriting, and PDF/HTML figure handling (ADR-027).
- `gossamer::fetch::fetch_public_binary` is the binary transport: shared
  configured client, manual redirects, per-hop SSRF validation, HTTP(S) only,
  and body caps. `downloader::download_bytes` remains for document downloads.
- `extract --store` writes `<stem>.files/` and PDF `page{i}_{j}.png` figures;
  `inspect --store-dir` (and MCP `inspect_html_page(store_dir=...)`) persists
  full HTML pages. Store names use the final URL path and Content-Type.
- Shipped in `gossamer-web 0.14.0` (2026-11-30).
- New coverage: `rust/core/tests/resource_store_image.rs` (7 end-to-end
  cases), resourcestore unit tests, PDF fixture, and Python registry/CLI
  updates. Local app replay is 76/77 because of the pre-existing Windows
  `pdf_oxide` page-range mismatch; all resource-store cases pass.
