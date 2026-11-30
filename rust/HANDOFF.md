# Handoff — 2026-11-29

## Where the port stands

- Branch: `dev_rustify` in `D:\User\Documents\Rust\gossamer`.
- **Wave 0 is complete.** All three bridgeable entry points are ported, gated, and wired.
- **Wave 1 is complete.** All deterministic `_core` kernels live in the pure core; Python-facing Rust modules are thin adapters.
- **Wave 2 is complete.** All `benchmarks.py` modes are ported and wired; timing fields are normalized in replay.

| Unit / crate | Gate | Diff | Notes |
|---|---|---|---|
| `gossamer/skills/` → `rust/core/src/frontend/units/skills_port.rs` | passed | 662/662 | 268 Rust LOC / 139 Python (1.9x); no helper crate in the package |
| `scripts/audit_cargo.py` → `rust/core/src/frontend/units/audit_cargo_port.rs` | passed | 216/216 | 65 Rust LOC / 77 Python (0.8x); `dev-tools` only |
| `scripts/verify_bundled_assets.py` → `rust/core/src/frontend/units/verify_bundled_assets_port.rs` | passed | 10/10 | 164 Rust LOC / 71 Python (2.3x); `dev-tools` only |
| `gossamer/text_links.py` → `rust/text-links-rs` | passed | 211/211 | 109 Rust LOC / 46 Python (2.4x); not front-door wired |
| `benchmarks.py` → `rust/core/src/frontend/units/benchmarks_port.rs` | passed | 4/4 | all modes in Rust; `dev-tools` only; timing fields normalized in app replay |
| `gossamer/cache.py` → `gossamer::cache` | passed | 3 app cases | caller-supplied time; deterministic cache fixture |
| `gossamer/document.py` → `gossamer::document` | passed | app cases | structured document payloads and URL rejection |
| `research_categories` table → `gossamer::taxonomy` | passed | 1 app case | static pretty-printed taxonomy |
| `gossamer/search.py` → `gossamer::search` | passed | app cases | unknown provider payload and live DDG parsing |
| `gossamer/mcp_server.py` → `gossamer::mcp` | passed | schema fixture | frozen 12-tool list compared by Rust and Python tests |
| `gossamer/cli.py` → `gossamer::cli_help` | passed | 17 fixtures + replay | help, argparse errors, and CLI framing owned by Rust |

Front door replay:

```text
77/77 cases passed
Fallback rate: 0.0% (0/77 cases answered by the original)
```

## Parity hardening (2026-11-28)

- CLI stdout/stderr and MCP stdio now byte-match the Python oracle on Windows,
  including text-stream CRLF translation; non-Windows keeps LF.
- `argparse` parsing is frozen in `cli_args.json`; extras, `--`, abbreviations,
  negative numbers and missing-argument errors follow Python's parser.
- `settings.rs` resolves explicit flag > `GOSSAMER_CONFIG` > `./gossamer.json` >
  `~/.gossamer/config.json` and warns once for unreadable config files.
- `guard.rs` mirrors the off-by-default prompt-injection guard, report block,
  annotate framing, and withheld envelopes for inspect/extract/batch/search.
- Inspect/batch/extract use config `candidate_cap`, `max_links`, content budgets,
  model-aware token counts, markdown link absolutization, and structured-payload
  budget fitting; crawl delegates page fetches to the inspect subprocess.
- Cache stores are cross-language compatible (Python and Rust read each other's
  page and document entries).
- `GOSSAMER_ALLOW_PRIVATE` (and legacy `STITCH_WEB_RESEARCHER_ALLOW_PRIVATE`)
  is honored by every Rust SSRF gate, including prepared URLs, downloads,
  crawl seeds, discovery sitemap probes, and resource storage.
- Inspect, batch, and discover enforce config `max_response_bytes` on page
  fetches and reproduce Python's size-cap errors, including the browser
  fallback error text on `auto`.
- Crawl skips root link expansion at `--max-depth 0`, clamps the frontier to
  Python's 5-depth/50-page caps, matches batch's detailed fetch errors, and
  emits Python's already-visited / robots / in-flight batch warnings.
- Download treats an existing empty file with `--resume` like Python: the
  request runs and a successful response reports `file_exists` without
  replacing the file.
- MCP tool calls delegate to the same CLI bodies, preserving Python's
  compact-vs-pretty payloads and LF text, honoring SSRF/config/env settings,
  forwarding every schema option (use_smart, filters, providers, crawl flags,
  citation flags, fallback mirrors, prefer_jats), and normalizing child CRLF
  back to the LF strings Python's MCP server returns.
- `research "" --filter ...` now emits Python's query-less validation envelope.
- Startup validates `fetch_mode`, `candidate_cap`, `max_concurrency`, and
  `max_response_bytes` with Python's exact messages, so malformed config/env
  fails before any command body runs.
- `search` and `research` reject negative `--max-results` before dispatch with
  `{"error": "max_results must be >= 0"}` and exit 1; zero still follows the
  provider-specific default/unbounded behavior. The same guard is in the
  Python service/tool methods and MCP tool calls.
- The Python MCP server's live `tools/list` is compared field-for-field with
  the frozen Rust fixture, and captured DuckDuckGo HTML fixtures exercise the
  Rust result/redirect/empty-page parser without live network access.

- HTTP transport overrides (`http_proxy`, `user_agent`, `custom_headers`,
  `cookies` from env or `gossamer.json`) now configure the shared Rust client.
- Extract normalizes bare domains/DOIs after the JATS attempt and reproduces
  Python's httpx-style JATS fetch warnings.

Known non-parity deltas: live DuckDuckGo scrape results can differ from the
`ddgs` library (shape/contract checks and static parser fixtures cover this);
structured URL extraction names its temporary PDF deterministically from the
URL rather than a random `NamedTemporaryFile` suffix; and transport-level
connection failures use reqwest's wording instead of httpx's localized
`OSError` text (the `network_error`/`timeout`/`dns_error` classifications still
match; the parity harness normalizes both kinds of noise). Full MCP
`tools/list` serialization can differ in whitespace/key order, so the gate
compares parsed JSON while retaining the frozen fixture as the oracle.

`rust-anything map --write` reports 5 of 6 whole-app units ported. The remaining unit is the
replay shim `rust/original_entry.py`, not something to port. The Python package remains a
supported thin PyO3 API and the behavioral oracle; it is not on the installed CLI/MCP path.
The PyO3 bindings ship in `v0.12.0`; they are not scheduled for removal in this cutover.

## Files that matter now

- Plan/claims: [MAP.md](MAP.md)
- Decisions: [DECISIONS.md](DECISIONS.md) — ADRs 001–026 (ADR-012: pure core + thin PyO3 wrappers; ADR-013: orchestration cutover order and lift rule; ADR-021: one shipping Python binding; ADR-022: one publishable `gossamer-web` crate; ADR-023: CLI/MCP binaries inside the wheel; ADR-026: Rust search-provider transports)
- Workspace: [Cargo.toml](Cargo.toml) and [.cargo/config.toml](.cargo/config.toml)
- Measured state: [PORT_MAP.md](PORT_MAP.md)
- Oracle-only units: [text-links-rs](text-links-rs) and the development shims; not package dependencies
- Pure core + CLI/MCP: [core](core) — crates.io name `gossamer-web`, internal lib `gossamer`, no PyO3;
  binaries in `src/bin/`, command bodies in `src/frontend/`
- Python wheel binding: [python-bindings](python-bindings) — the only `_core` crate, marshaling only.
  The wheel works without the generated `rust/*-rs` oracle shims; pure fallbacks cover the
  shim-only service seams.
- App cases: [app-cases](app-cases) — 77 deterministic CLI/script replay cases
- Fixtures: [fixtures](fixtures) — locks and wheel/sdist artifacts used by record/replay
- Publishing: [PUBLISHING.md](PUBLISHING.md)
- Research: [skills-unit-risks.md](research/skills-unit-risks.md),
  [scripts-unit-risks.md](research/scripts-unit-risks.md),
  [dynamic-code.md](research/dynamic-code.md),
  [core-wrapper-modules.md](research/core-wrapper-modules.md), and one ADR-006 file per
  `unknown` runtime dependency under `research/`

## What is in progress / broken

- Nothing broken at the wave-0 or wave-1 checkpoints.
- ADR-012 core code was reviewed against `/skill:rust-guidelines` (correctness, docs, FFI-adjacent
  error mapping, libraries/UX, libraries/resilience, project, AI). Fixes applied: `SsrfError` is a
  canonical struct with backtrace (`M-ERRORS-CANONICAL-STRUCTS`); interpreter version is an explicit
  parameter instead of a static (`M-AVOID-STATICS`); const-parse panics include values
  (`M-PANIC-MESSAGE`); public functions have `# Errors`/`# Examples` (`M-CANONICAL-DOCS`).
  A second pass over `urls`/`dedupe`/`robots` added examples to `parse_robots`, `match_rules`, and
  `content_hash` (`M-CANONICAL-DOCS`), and made percent-escape panics include the offending bytes
  (`M-PANIC-MESSAGE`).
- The Rust clone venv now has the `documents` and `mcp` extras installed. Full
  `pytest -q -p no:cacheprovider` passes: 11488 passed / 36 skipped.
- `audit-cargo` parses Cargo.lock in Rust; the OSV HTTP query still falls back to Python. This is
  intentional for wave 0.
- PyO3 `check` remains faithful to the original non-Path error contract. Real archive checking is
  `check_path(&Path)` in Rust, covered by Rust unit tests against `rust/fixtures/`.
- `SkillNotFound`, `InstallResult`, and `iter_skills` are still kept in the original
  (`PORT_MAP.md`). `SkillNotFound` is exposed by the patched PyO3 wrapper, but the generator may
  overwrite that patch.
- Each generated `src/lib.rs` has a manual `port_message` mapping from `ErrorKind` to Python
  exceptions, plus `SkillNotFound` in `skills-rs`. Reapply all of them after `rust-anything refresh`.
- Build from `rust/` with `cargo build -p gossamer-web` (ADR-010/022). Avoid `cargo build --workspace`
  because feature unification can re-enable `pyo3/extension-module`.
- `rust-anything app wire` is obsolete for the shipping package. The four CLI helper crates are
  folded into `rust/core/src/frontend/units/`; the old directories remain only as oracle references.
- `record --from-tests` instrumentation breaks `importlib.resources.files()` for the skills unit
  ("orphan path"); tests pass normally. Generated cases are the proof.
- `record` requires the local venv on `PATH` as `python3`; a `python3.exe` copy exists in `.venv`.
- App cases exclude four unstable live-network doc examples and use `--fresh rust/fixtures`.
- `install` unit cases create small ignored directories in the repo root. Keep them for repeatable
  `diff`, or re-run `record` after cleaning.

## Next unit

Wave 1 is complete. The dynamic-code blocker is resolved in `rust/research/dynamic-code.md`,
all ADR-006 dependency research is done, and ADR-012 fixed the end state: one pure Rust core crate
with thin PyO3 wrappers.

The pure core is established at `rust/core/` (`gossamer-web` published, `gossamer` as internal lib
name). It owns every deterministic kernel, including
`adapters::{common,patents,finance,misc,legal,scholar}`, `textlinks`, `compat`, `urlparts`, `urls`,
`dedupe`, `cite`, `fetch`, `guard`, `jats`, `jats_mml`, `metaextract`, `robots`, `sections`, `tables`,
`cacheutils`, `categories`, `miscutils`, `ssrf`, `tokens`, `xmlatom`, and `budget`. All `rust/python-bindings/src/*.rs`
modules are thin binding, logging, or class-shape adapters. `rust/core/tests/no_pyo3.rs` enforces
ADR-012. Source-level M9/M15 tests now read the core fetch path. The wheel rebuild and full Python
suite pass 11391 passed / 36 skipped. Framework-level `/skill:rust-guidelines` checks were run at
each adapter checkpoint; canonical errors, explicit runtime-version parameters, documented immutable
caches, and value-bearing panic messages are in place.

Wave 2 is complete: `rust/benchmarks-rs` owns all benchmark modes and the front door handles
`benchmarks` (default), `benchmarks --guard`, and `benchmarks --corpus`. Wall-clock values use named
replay normalizers; `--help` and unknown flags fall back before Rust writes output.

ADR-013 is accepted and `cache.py` is the first orchestration unit cut over. The pure core now
owns two-tier cache behavior (memory LRU, disk TTL, atomic writes, scoped clear, prune, stats) and
the front door handles all three `cache --action` modes behind `RUST_ANYTHING_UNIT_CACHE`.

The CLI contract, document URL preparation, taxonomy, search errors, and frozen MCP schema are in
the pure core. Replay is at 100% with 0% fallback; the ADR-013 lift precondition is met.

`rust-anything app lift` has completed. `rust/core` owns the whole CLI with no Python fallback path;
the Python package remains the reference oracle and the supported PyO3 API, but the installed
CLI/MCP commands run Rust. Filesystem/snapshot
cases and timestamp-bearing extract cases are skipped in `rust/core/tests/app_cases.rs`; keep
`rust-anything app replay` in CI for those. `rust/cutover.sh` walks through launcher and packaging
steps that only the user can perform.

## Single-crate packaging (2026-11-29)

- `rust/core` is the only shipping Rust package. It has the `gossamer` library,
  the `gossamer` / `gossamer-mcp` binaries, the CLI command bodies under
  `src/frontend/`, and the embedded MIT/Apache-2.0 `meta_oxide` module under
  `src/meta_oxide/`.
- `rust/app` was folded into this package. The four CLI helper crates
  (`skills-rs`, `audit-cargo-rs`, `benchmarks-rs`, `verify-bundled-assets-rs`)
  are copied into `src/frontend/units/`; `dev-tools` gates the benchmark,
  audit, and release verification commands. `skills` is always available.
- `rust/core/src/meta_oxide/` replaces the standalone vendored crate. Its
  `NOTICE`, `LICENSE-MIT`, and `LICENSE-APACHE` are included in the package.
  `vendor/meta_oxide` was removed as a duplicate.
- `cargo package -p gossamer-web` verifies the tarball, including
  `cargo package`'s rebuild of the extracted crate. The package has no
  path-only dependency.
- `cargo build -p gossamer-web --release` installs the default CLI/MCP. Add
  `--features dev-tools` for the harness commands. Release/CI commands and
  `rust/validate_release.sh` use that feature so replay still covers all 77
  cases.
- `python-bindings/Cargo.lock` resolves the embedded core; the wheel is still
  built by the single binding crate (ADR-021).
- The release wheel stages `gossamer` and `gossamer-mcp` in `gossamer/_bin/`
  before maturin builds it. `gossamer/launcher.py` checks `GOSSAMER_RUST_BIN`,
  then `_bin/`, then `rust/app/target/{release,debug}` for source checkouts.

## Browser sidecar (2026-11-28)

- `rust/browser-sidecar` builds the optional `gossamer-browser` binary around
  `browser_oxide 0.1.3`. It is a standalone crate (own `Cargo.lock`), not a
  main-workspace member, so normal Rust gates do not need NASM/libclang/V8.
- The CLI client (`rust/core/src/frontend/browser_sidecar.rs`) discovers the binary via
  `GOSSAMER_BROWSER_SIDECAR`, the executable directory, or `PATH`; it enforces
  `GOSSAMER_BROWSER_TIMEOUT` and treats a missing renderer as the legacy
  browser-not-installed condition.
- `inspect` and `batch` now use the sidecar for `browser-first` and
  `browser-only`; rendered HTML is processed by the same static extraction
  kernels. Cached browser entries report `fetch_method: "browser"` and remain
  strategy-compatible. Browser structured payloads intentionally have no raw
  DOM tables, matching Python.
- Live check: `https://www.iana.org/help/example-domains` renders with
  `fetch_method: "browser"` and `cache_hit: true` on the second inspect.
  `example.org` still triggers the upstream V8 native abort, but only inside
  the sidecar process.
- GitHub Actions workflow `.github/workflows/browser-sidecar.yml` builds Linux
  x86_64, Windows x86_64, and macOS arm64 artifacts on `dev_rustify` and manual
  dispatch. The combined `Release` workflow handles `browser-sidecar-v*` tags:
  it publishes `gossamer-browser` platform wheels to PyPI and attaches the
  wheels plus raw binaries to the GitHub release. Sidecar releases through `0.2.3` are also
  published on crates.io with `cargo-binstall` metadata; raw assets use Rust
  target-triple names, and `Publish crate` publishes the source crate
  separately after the tag release.
- Sidecar `0.2.2` (released 2026-11-29) adds the SSRF guard: an authenticated loopback CONNECT
  proxy validates every target address/DNS answer, pins the connect IP, allows
  only ports 80/443, disables HTTP/3, and rejects an inherited
  `BROWSER_OXIDE_PROXY`. WebSocket, WebTransport, WebRTC, EventSource/SSE, and
  iframes are disabled because the current engine bypasses HTTP proxies through
  them; DOM frame-insertion sinks are also blocked, and a hardening probe fails
  closed. Automatic escalation remains default-off (ADR-019/020).
- Sidecar `0.2.3` (released 2026-11-29) adds the protocol version handshake:
  every JSON response carries `sidecar_version` and
  `gossamer-browser --version` prints the bare version. Rust and Python
  parents require `>= 0.2.3` (ADR-025).
- `gossamer-web` 0.14.0 (released 2026-11-30) adds Rust stored-resource
  persistence: `extract --store` rewrites Markdown image refs and saves PDF
  figures, and `inspect --store-dir` stores full HTML pages (ADR-027).
- `gossamer-web` 0.13.1 (released 2026-11-30) carries the dependency-audit
  hardening: `zip` 9.9.0 for `dev-tools`, `cookie` 0.18.3, and a blocking OSV
  audit with an expiring allowlist.
- `gossamer-web` 0.13.0 (released 2026-11-29) moves the Python `[browser]` extra from
  `browser-oxide` to the platform `gossamer-browser` wheel. The old
  `browser_worker.py` is deleted; `browser_isolation.py` is now a one-shot
  JSON client for the same executable the Rust CLI uses. A new
  `gossamer-browser-install` console script covers unsupported platforms and
  non-pip installs.

## Checkpoint rule

Unit 3 of the post-lift port is done: `gossamer::service::fetch` owns the
deterministic FetchService kernels and `rust/fetch-service-rs` is enabled
(25/25 cases, gate passed, 0.62x bench, suite 11498/44 skipped). Transport and
batch orchestration remain Python; browser rendering now goes through the
standalone sidecar.

There is no scheduled post-lift port unit. The old `service::search` +
`providers` checkpoint is complete: Rust now owns all five search-provider
transports (DuckDuckGo, Google, Bing, Exa, browser sidecar) in
`gossamer::providers::search`, plus key resolution, registration order,
merge/failover, and the process-local result cache. The Rust CLI and MCP use
the same registry; Python provider classes remain the supported oracle and
API (ADR-026). No provider HTTP transport remains Python-only.

Unit 2 of the post-lift port is done: `gossamer::documents` owns the payload
helpers and `rust/documents-rs` is enabled (10/10 cases, gate passed, 0.39x
bench, suite 11404/36 skipped). The following `service::fetch` unit is also complete.

Unit 1 of the post-lift port is done: `gossamer::config` owns env/config resolution
and `rust/config-rs` is enabled over `gossamer/env.py` + `gossamer/settings.py`
(24/24 cases, gate passed, 0.96x bench, suite 11397/36 skipped). The following `documents` payload unit is also complete.

Migration (lift) is complete. Waves 0–2, ADR-013, orchestration units, CLI contract, and lift are done. Replay is 43/43 with 0% fallback and no fallback path.

## Skill to load next

Release acceptance for the 0.14.0 tag release is complete: the sidecar 0.2.3
wheel, the parent PyPI wheel/sdist, and the GitHub release assets are
published. The separate crates.io source publish remains a post-tag action.
Advisory triage and the live sidecar security suite are also complete.
Rust image/resource
persistence shipped in this release (ADR-027): `extract --store` writes
Markdown images and PDF figures, and `inspect --store-dir` persists HTML
pages. The implementation plan and verification record are in
[RESOURCE_STORE_PLAN.md](RESOURCE_STORE_PLAN.md). Verification: 7/7
resource-store integration tests, 11498 Python tests passed / 44 skipped, and
app replay 76/77 locally (the one failure is the pre-existing Windows
`pdf_oxide` page-range mismatch). The explicitly deferred
items in `REMAINING_PORT_PLAN.md` remain; there is no scheduled parity unit. `rust/cutover.sh` remains the source-checkout path; the release
workflow performs the equivalent clean-install acceptance gate.
