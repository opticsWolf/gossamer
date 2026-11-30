# Changelog

Reconstructed from git history on 2026-08-28 (prior to that, release notes
lived in commit messages only). One line per version bump commit; tier/finding
labels (C/S/M/P/T) reference `docs/CODE_REVIEW_2026-08-27.md`.

## [0.14.0] — Rust resource-store parity (2026-11-30)

- **Rust `extract --store` now persists images.** Stored Markdown image refs are
  downloaded through a per-hop SSRF-checked binary fetcher, written into
  `<stem>.files/`, and rewritten to local paths. PDF `--include-images` extracts
  embedded rasters as `page{i}_{j}.png` with the documented `## Figures`
  section. A non-PDF `include_images` request returns the Python-compatible
  error instead of an empty manifest. The manifest reports only files actually
  written; resource failures remain best-effort.
- **Rust `inspect --store-dir` (and MCP `inspect_html_page(store_dir=...)`)
  persists full HTML pages** to `<stem>.md` / `<stem>.files/`. Store names use
  the final URL path and content type, preserving arXiv-style version
  fragments. Limits are 8 MiB per image, 200 images, and 64 MiB total, with a
  30 s timeout; redirects are validated individually.
- Added the `ResourceStore` executor, `fetch_public_binary`, CLI/MCP schema and
  help updates, PDF fixture, integration tests, and ADR-027. Python remains the
  behavioral oracle.

## [0.13.1] — dependency audit hardening (2026-11-30)

- **Dependency audit is now blocking.** CI audits both `rust/python-bindings/Cargo.lock`
  and `rust/Cargo.lock` against OSV; new advisories fail unless they are in
  `scripts/audit_allowlist.json` with an expiry date.
- Upgraded the `dev-tools` archive dependency from `zip` 2.6.1 to 9.9.0,
  removing the ZIP extraction advisories, and patched `cookie` 0.18.2 to
  0.18.3 (private nonce reuse after fork). The `verify-bundled-assets` API
  change is covered by its existing wheel/sdist fixture tests.

## [0.13.0] — hardened browser sidecar and Rust search-provider parity (2026-11-29)

- **Python browser extra switched to the sidecar:** `gossamer-web[browser]`
  now depends on `gossamer-browser>=0.2.3` with platform markers for Linux
  x86_64, Windows x86_64, and macOS arm64. Unsupported platforms keep the
  static fetch path instead of failing the whole extra. The package no longer
  imports the old `browser_oxide` extension.
- **Removed the in-process worker:** `gossamer/browser_isolation.py` is now a
  one-shot JSON client for the `gossamer-browser` executable;
  `gossamer/browser_worker.py` is gone. Discovery follows
  `GOSSAMER_BROWSER_SIDECAR` → interpreter directory → packaged `_bin/` →
  `PATH`; crashes and timeouts still become `BrowserRenderError`.
- **Version handshake:** the sidecar protocol now includes
  `sidecar_version` and the executable supports `--version`. Both the Rust
  parent and the Python client reject binaries older than `0.2.3`, so an old
  `gossamer-browser` on `PATH` cannot silently bypass the SSRF/DOM guards.
- **Installer:** `gossamer-browser-install` downloads the matching GitHub
  release binary for the three supported platforms, verifies the reported
  version, installs it atomically, and supports `--dry-run`, `--force`, and
  `--dest`.
- `BrowserOxideSearchProvider` now renders DuckDuckGo's HTML endpoint through
  the same sidecar and unwraps `uddg=` redirects. Provider registration
  follows sidecar availability.
- **Sidecar 0.2.3:** protocol/version handshake and `--version`; the SSRF
  policy and DOM-sink guards from 0.2.2 are unchanged. WebSocket/SSE remain
  disabled until the upstream engine can route them through the proxy.
- **Rust search-provider parity:** the Rust CLI/MCP now implements
  DuckDuckGo, Google Custom Search, Bing Web Search, Exa, and the
  browser-backed DuckDuckGo HTML engine. Keys resolve from the environment,
  `--keystore`, the configured/default keystore, and inline `gossamer.json`
  keys. Registration order, aliases, retry/quota politeness, failover/merge,
  `GOSSAMER_SEARCH_MERGE`, fallback notes, and the process-local result cache
  match the Python API. `search` and `research` no longer fall back to
  DuckDuckGo when another provider is configured; MCP `web_search` shares one
  engine across calls for `search_only=true`.

## [browser-sidecar 0.2.2] — SSRF-safe browser egress (2026-11-29)

- The sidecar now starts an authenticated loopback HTTP CONNECT proxy and
  makes it the browser's only HTTP/HTTPS egress path. Every target is resolved
  by the proxy, rejected if any DNS answer is non-public, and connected by the
  validated IP; redirects and subresources are re-checked per request.
- Only ports 80 and 443 are allowed. HTTP/3 is forced off. An inherited
  `BROWSER_OXIDE_PROXY` is rejected instead of allowing `browser_oxide` to
  fall back to a direct connection.
- WebSocket, WebTransport, WebRTC, EventSource/SSE, and iframes are disabled
  in the browser runtime because the current engine can bypass an HTTP proxy
  through them. Frame creation is also blocked through DOM insertion sinks
  (`innerHTML`, `insertAdjacentHTML`, `document.write`, `append`, `replace*`,
  and ranges). A hardening probe fails closed if that guard is not active.
- Automatic browser escalation remains default-off (ADR-019); explicit
  `browser` / `browser-first` use is still opt-in.
- Published as GitHub release `browser-sidecar-v0.2.2`, PyPI wheels for the
  three supported platforms, and crates.io `gossamer-browser 0.2.2`.

## [0.12.0] — Rust CLI and MCP binaries in the Python wheel (2026-11-29)

- **Rust runtime cutover:** the `gossamer-web` wheel now bundles the
  compiled `gossamer` CLI and `gossamer-mcp` server in `gossamer/_bin/`
  next to the `gossamer._core` PyO3 extension. `pip install gossamer-web`
  provides all three surfaces without a source checkout or a separate
  Cargo install.
- **Direct Cargo distribution:** `gossamer-web` is published on crates.io;
  `cargo install gossamer-web` installs just the `gossamer` and
  `gossamer-mcp` binaries. `--features dev-tools` adds the repository
  harness commands.
- **Graceful static fallback:** when the optional `gossamer-browser`
  sidecar is absent, the Rust CLI/MCP uses the static fetch path and does
  not fail. Browser rendering remains a separate fast-follow release.
- **Binary resolution precedence:** `GOSSAMER_RUST_BIN` (file or directory)
  → packaged wheel `gossamer/_bin/` → local Cargo `rust/app/target/` build.
  Unix execute bits are restored by the launcher if the installer drops
  them.
- **Release gates:** the release workflow builds the CLI/MCP binaries for
  each target platform before maturin builds the wheel, then installs the
  wheel into a clean virtualenv and verifies `import gossamer`, the CLI,
  the MCP `initialize` handshake, and a static `inspect` request.
- **PyPI is wheel-only:** the sdist is attached to the GitHub release but is
  not uploaded to PyPI, because it cannot carry the platform-specific CLI/MCP
  binaries that the installed console scripts launch.

## [Unreleased] — browser access parity

- Render strategies are now exposed consistently: `use_smart` on
  `web_search` (fetch phase), `inspect_html_page`,
  `batch_inspect_pages`, and `crawl`; CLI `--use-smart` on the same
  commands plus a run-wide `--fetch-mode`; MCP schemas now carry the
  registry's per-parameter descriptions and enums.
- `BrowserOxideSearchProvider` is registered automatically when the
  `gossamer-browser` sidecar is available, so `provider="browser"` actually
  selects the stealth search engine. `research` now unwraps the
  `{"results": ..., "provider_fallback": ...}` envelope instead of
  discarding every result when a recognized provider is unregistered.
- CLI and MCP share `runtime_config.config_from_env`; the CLI now honors
  `GOSSAMER_*` env and `gossamer.json` toolbox options (previously it
  silently ignored them, including `GOSSAMER_FETCH_MODE`).
- Page-cache entries carry a `fetch_strategy` tag. Explicit `browser` or
  `static` requests bypass an entry produced by the other engine, while
  `auto` keeps accepting any entry; `browser-first` reuses its own static
  fallback. Structured HTML cache keys are strategy-scoped.
- Docs: README "JS rendering / stealth browser" section, QUICKREF/SKILL/
  ARCHITECTURE updates, and explicit batch-browser/cache caveats.
- Browser renders run in a short-lived child process (now the standalone
  `gossamer-browser` sidecar; see 0.13.0). A native abort (the `example.com`
  V8-deadline/64 GiB failure) or hang becomes a normal `BrowserRenderError`:
  `browser-first` falls back to static, strict browser failures return an
  error, and the CLI/MCP server stays alive. The stealth search provider uses
  the same sidecar. `GOSSAMER_BROWSER_TIMEOUT` defaults to 45s. Full evidence
  and an upstream issue draft: `docs/browser_oxide_crash.md`. Live browser
  tests now use Hacker News instead of the known-crashing `example.com`.

### Browser sidecar release

- The combined `Release` workflow now packages and publishes the optional
  `gossamer-browser` sidecar as platform wheels for Linux x86_64, Windows
  x86_64, and macOS arm64 on `browser-sidecar-v*` tags, alongside the existing
  GitHub binary assets. The wheel installs a `gossamer-browser` console script
  wrapping the bundled native executable.
- Sidecar `0.2.1` is also published as the crates.io crate
  `gossamer-browser`, with `cargo-binstall` metadata pointing at the
  target-triple GitHub assets. Raw release asset names are now
  `gossamer-browser-{x86_64-unknown-linux-gnu,x86_64-pc-windows-msvc.exe,aarch64-apple-darwin}`;
  the PyPI wheel names are unchanged.

### Rust crate packaging

- `rust/core` is now the single publishable `gossamer-web` package with the
  `gossamer` and `gossamer-mcp` binaries; the former `rust/app` package and
  the four CLI helper crates are folded into it.
- Repository harness commands (`benchmarks`, `audit-cargo`,
  `verify-bundled-assets`) are behind the non-default `dev-tools` feature;
  `skills` remains user-facing.
- `meta_oxide` is embedded as `rust/core/src/meta_oxide` with MIT/Apache-2.0
  notices, removing the path-only vendored dependency. `cargo package` and
  `cargo publish --dry-run -p gossamer-web` both verify the tarball.

## [0.11.1] — JATS route: Tier-1 404 no longer hard-aborts (report 2026-11-09)

- Tier-1 fullTextXML fetch failure (e.g. `MED/{pmid}` 404 for
  PMC-deposited records) now tier-skips to PLOS / PDF fall-through
  instead of returning `{"error": ...}` — the abort skipped Tier 2,
  Tier 3, *and* the PDF path. Verified live on
  `10.1371/journal.pone.0331002` + `10.1371/journal.pmed.0020124`.
- Added Tier 1b: when the search row is not PMC-sourced, retry
  `PMC/{pmcid}` before PLOS. `parse_europepmc_search` now prefers the
  record's own `pmcid` field over fabricating `"PMC" + PMID`
  (the phantom `PMC40880529` 404'd and hid the retry).
- Removed Tier 2 (PMC OA `oa.fcgi`): the endpoint 404s even for
  known-good PMCIDs in all variants (retired). PLOS
  `type=manuscript` confirmed live via GET (HEAD probes 403 —
  bot-wall on HEAD only, not a verdict).
- Note: EuropePMC's `PMC/{pmcid}` endpoint flapped 200→404 during
  verification for a known-good PMCID — transient failures are now
  survivable by construction (PLOS served both repro DOIs).

## [0.11.0] — In-house JATS kernel (bobine dependency removed)

- Ported the JATS converter into `_core` (`src/jats.rs` +
  `src/jats_mml.rs`, from bobine 0.8.0 `jats.rs`/`mml.rs` plus the
  `split_cmds` half of `sanitize.rs`): pure `jats_convert_jats(xml)`
  kernel returning `{markdown, title, n_formulas, n_figures, n_tables}`
  JSON; `roxmltree 0.20` is the only new crate (house deps already
  covered regex/unicode-normalization/serde_json).
- `gossamer/jats.py:convert_jats_bytes` calls the kernel (no temp
  files, no I/O); errors are house `ValueError` (`not a JATS article`
  fall-through preserved). `bobine>=0.7.0` dropped from dependencies;
  all 12 ported Rust unit tests + the handoff census (2/7/2,
  `\tag{Eq 1/2}`, balanced dollars) pin the contract.
- Clippy `-D warnings` clean on the port (`is_multiple_of`,
  `while let`, explicit `\u{200b}`/`\u{2060}` escapes).

## [0.10.3] — Documentation sync (legacy reads)

- QUICKREF `extract_document` row, README Documents bullet, ARCHITECTURE
  stamp (`v0.10.3`) + Documents collaborator row updated for the 0.10.2
  legacy `.doc/.xls/.ppt/.xlsb` route; no code changes.

## [0.10.2] — Legacy office reads via office-oxide 0.1.16

- `documents` extra floor raised to `office-oxide>=0.1.16` (process-abort
  and memory-exhaustion hardening in 0.1.11–0.1.16; verified: all 182
  office/document/structured tests green, `from_bytes`/`to_markdown`
  unchanged). `extract_document` now delivers `.doc/.xls/.ppt/.xlsb`
  (flat text, spreadsheet `tables_as=csv/json` for `.xls/.xlsb`, sheet
  `pages=` for workbooks) instead of conversion hints; `classify_link`,
  `normalize_url` and their Rust kernels agree on the widened set.
  Tests: `tests/test_m16_document_formats.py` gate moved + four vendored
  Apache POI fixtures (`tests/fixtures/legacy-*`).

## [0.10.1] — HuggingFace Hub adapters (models + papers, read-only)

- New opt-in scholarly providers `huggingface` (model search/lookup) and
  `huggingface-papers` (Daily Papers search, search-only): keyless, optional
  `GOSSAMER_HF_TOKEN` (`HF_TOKEN` keystore slot) raises the rate limit.
  Model `fetch` returns the full Hub record plus the model-card body as
  text (`card`, raw README.md on `main`/`master`, capped, `card_truncated`
  flag); gated/private repos keep metadata with an empty card. Papers carry
  `arxiv_id`, and `research_merge` keys merges on it, so Hub papers join
  `arxiv`/`semanticscholar` records; models (informational `arxiv_ids`)
  never merge. Row-building in three Rust kernels
  (`huggingface_parse_search/fetch`, `huggingface_papers_parse_search`)
  with `tests/test_rust_parity_huggingface.py` (204 cases incl. vendored
  live fixtures); offline adapter tests in `tests/test_huggingface.py` +
  one slow live test. Skill/QUICKREF/README/ARCHITECTURE updated.

## [0.10.0] — JATS-first scholarly route (bobine proposal §5)

- `extract_document` gains `prefer_jats=True` (MCP + `extract --prefer-jats /
  --no-prefer-jats`): DOI-resolvable sources try publisher full-text XML
  (EuropePMC → PMC OA → PLOS) via `bobine.convert_jats` before the PDF
  path, with `{url}#jats` caching, `resolved_doi/jats_source/jats_title/
  n_formulas/n_figures/n_tables` provenance, and `store` writing
  `<stem>.xml` + `<stem>.md` (`include_images` is a documented no-op —
  remote hrefs, not saved). `pages=` + JATS-resolvable errors;
  `structured` or spreadsheet `tables_as=json/csv` skips the route.
  Dependency is core (`bobine>=0.7.0`, now on PyPI as 0.7.1 — no models,
  no ONNX Runtime on this path); the import stays lazy so a missing
  install fails with an action, not at import time.
  Tests: `tests/test_jats_route.py` (22 offline:
  routing, fallback order, flag matrix, store, cache, real-conversion
  census incl. `\tag{Eq 1/2}`) + vendored
  `tests/fixtures/jats-chem-olive-2024.xml`; QUICKREF + skill updated.

## [0.9.35] — Tests badge one-off

- The 0.9.34 badge (11110) predates 0.9.33's signature-drift test;
  recalculated from the release-gate run: 11111 passed / 34 skipped.

## [0.9.34] — Documentation sweep (stale claims from the 0.9.26-0.9.33 work)

- README: Tests badge recalculated (11110 passing / 34 skipped — the old
  badge predated the live-gating); the Tools section now mentions the
  CLI-only `gossamer skills list|show|install`; the broken QUICKREF
  anchor (the heading changed in 0.9.32) is replaced with a plain file
  link.
- AGENTS.md: CLI line covers `categories` + `skills`; new Skill bullet
  (bundled in the wheel, `skills://gossamer` resource, `skills install`
  destinations).
- ARCHITECTURE: version stamp synced (was v0.9.24); §2 CLI subcommand
  list gains `skills`; §20 corrected — `meta_oxide` is vendored at
  `vendor/meta_oxide/` (path dependency, fork remote gone), not a git
  rev, and the tag-gated release flow (wheels + sdist +
  `scripts/verify_bundled_assets.py` gate, PyPI trusted publishing) is
  described; docs-rule wording matches the actual `docs/` contents.
- QUICKREF: OpenAlex gotcha now carries the documented 429 taxonomy
  (per-second vs daily-budget `not_enough_credits` with
  `X-RateLimit-Reset`).

## [0.9.33] — Full tool call signatures in the skill (CodeRadar parity)

- New "Tool call signatures" section in the bundled SKILL.md: a Python
  call signature for every one of the 12 registry tools with the exact
  registry defaults, grouped search/read, documents/files, and
  research/citations, plus the caps and exclusivity rules that matter
  (`crawl` max_depth 5 / max_pages 1-50, `pages` vs `store`,
  OpenAlex-only `filter`/`select`/`title`/`author`, scholarly-only
  `providers`, `max_bytes=0` = configured cap). The CLI Access bullet
  gains the defaults line (`--max-results 5`, `--depth 5`, crawl limits).
- New drift gate `test_tool_signatures_match_the_registry`: the written
  signatures are parsed from the skill and must match TOOL_REGISTRY
  exactly — tool set, parameter names, parameter order, and every shown
  default value (a stale default in the doc now fails the suite, not a
  production call).

## [0.9.32] — Complete the CLI help

- Every subcommand, positional, and option now carries a help string
  (`search --search-only/--provider/--depth`, `research --category/
  --provider`, `crawl --excerpts/--search-prior/--seed-urls/--use-smart`,
  `check --mode`, `cache --action`, `extract --structured/--store-dir`,
  `cite --enrich/--no-dedupe`, `skills show NAME`, and the bare
  positionals). All wording is taken from the verified semantics (registry
  descriptions, crawl E1/E2 docs, downloader/check contracts) — no
  invented defaults.
- cli.py module docstring gains `download` / `locate-pdf` / `skills`
  examples; QUICKREF's tool table header and the CLI-only paragraph now
  cover `categories` + `skills` and the `skills://gossamer` MCP resource.

## [0.9.31] — Skill content catches up with the new surface

- The bundled SKILL.md now teaches what 0.9.29 added: the
  `skills://gossamer` MCP resource, the `skills list|show|install` CLI
  subcommand (14 subcommands total), and the documented OpenAlex 429
  taxonomy (per-second vs daily-budget `not_enough_credits` with
  `X-RateLimit-Reset`). The drift test's expected CLI-command set gains
  `skills`, keeping the skill/registry equality checks honest.

## [0.9.30] — Gate the live browser tests (slow + live markers)

- The default suite is deterministic again. The three flaky tests that hit
  the live network with the real browser_oxide engine are now marked
  `slow` (excluded via the default `-m 'not slow'`) and `live`:
  `TestRealBrowserExampleCom` (2 tests in
  `tests/test_m17_fetch_mode_dispatch.py`) and
  `TestToolboxMetadata::test_fetch_smart_page_returns_metadata`
  (`tests/test_meta_oxide.py`). The `real_browser` session fixture skips
  before any request unless `GOSSAMER_LIVE=1` (a session fixture cannot
  depend on the function-scoped `live` fixture, so the gate lives in the
  fixture itself). Run them explicitly with
  `GOSSAMER_LIVE=1 pytest -m slow tests/test_m17_fetch_mode_dispatch.py`.
- Full suite: 11110 passed / 34 skipped in ~30 s (previously ~150 s with
  real-engine launches). Verified pre-existing: the same flake reproduces
  on the unmodified 0.9.28 tree. Root cause is upstream — browser-oxide
  0.1.3 currently aborts natively on example.com (V8 deadline
  terminate_execution followed by a 64 GB allocation failure), which also
  kills the pytest process; live-gated runs need a healthy engine until
  that is fixed.

## [0.9.29] — Ship the agent skill in the wheel (CodeRadar-style packaging)

- `skills/gossamer/SKILL.md` moved into the package
  (`gossamer/skills/gossamer/SKILL.md`) so maturin copies it into the
  wheel — a plain `pip install gossamer-web` now delivers the skill
  (previously it only rode along in the sdist).
- New `gossamer.skills` loader: `importlib.resources` read path, frontmatter
  validation (missing `description` or a name/directory mismatch is a
  packaging bug), and a non-destructive `install()` helper.
- New `gossamer skills list|show|install` CLI commands (plain-text output,
  no toolbox constructed): `list` prints bundled skills + triggers, `show`
  prints the SKILL.md verbatim, `install` copies it into agent discovery
  directories (`~/.claude/skills` + `~/.config/opencode/skills` by default;
  `--project` for project-local, repeatable `--dest`/`--skill`, `--force`
  to overwrite).
- The MCP server now serves the skill as the `skills://gossamer` resource
  and the server instructions point agents at `skills show/install` — an
  MCP-only host can read the full pack without a repo checkout.
- Two honesty gates: `tests/test_skill_drift.py` (every tool/CLI command
  the skill names must exist in the registry/parser; frontmatter; install
  behavior; MCP resource round-trip) and `scripts/verify_bundled_assets.py`
  wired into the release workflow after the wheel and sdist builds.
- README/ARCHITECTURE/plan-doc path references updated.

## [0.9.28] — OpenAlex documented rate-limit contract

- Re-verified 2026-10-25 against the official docs (updated 2026-10-15).
  `OpenAlexAdapter.parse_headers` now reads the documented
  `X-RateLimit-Remaining`/`X-RateLimit-Reset` headers into `RateState` with
  the documented per-second tiers (10 req/s keyless, 30 req/s free key; the
  old "100 req/s" docstring assumption was stale). `X-RateLimit-Limit` is
  the daily credit budget and is deliberately not reported as rps;
  `remaining == 0` marks the state `exhausted`.
- 429 taxonomy per the documented contract: a daily-budget refusal (body
  `error: not_enough_credits`) becomes a typed `ProviderRateLimitError`
  whose retry hint is `X-RateLimit-Reset` (seconds until the daily reset)
  and is not retried; a per-second 429 stays a plain retryable
  `HTTPStatusError` under the shared bounded backoff. The documented error
  contract still has no body-level `retryAfter` field, so none is parsed
  (confirmed absent, not merely unverified).

## [0.9.27] — Live download smoke against a robots-allowed source

- New opt-in live smoke `test_download_live_robots_allowed_source`
  (GOSSAMER_LIVE=1) downloads `https://www.rfc-editor.org/rfc/rfc9110.pdf`
  through the real toolbox path: live robots check (rfc-editor.org allows
  `User-agent: *` on `/rfc/*.pdf`), URL/SSRF validation, streaming, PDF
  signature check, atomic install, no `.part` leftovers. Verified live
  2026-10-25 (2,858,365 bytes, `application/pdf`). Closes the plan item that
  until now only had a robots-disallowed gate verification (W3C sample).

## [0.9.26] — arXiv live-smoke hardening (also ships the google-patents provider committed without a bump at 0.9.25)

- Keyless `google-patents` lookup provider in the `patent` category
  (listed last, after `epo`/`kipris`/`patentsview`/`lens`, so the
  full-text `epo` default is kept): resolves publication numbers
  (`US5000575A`) against the server-rendered `/patent/` detail pages
  (Dublin Core/citation meta + abstract/claims sections, parsed by the
  new `google_patents_parse_fetch` Rust kernel). Deliberately
  lookup-only — Google's `robots.txt` Allows `/patent/` but Disallows
  `/` (search), verified live, so there is no search-page scraper;
  free-text discovery stays on `site:patents.google.com` web search.
  Mocked-shape tests + keyless live smoke test; latest full suite now
  reports 11086 passed / 33 skipped, including tests skipped when the
  optional `browser-oxide` extra is unavailable.
- Docs: `use_smart="browser"` needs the `gossamer-web[browser]` extra
  (README/QUICKREF/SKILL.md) — Windows/macOS only, no Linux wheels,
  so it stays an extra and static fetch remains the default; SKILL.md
  patent routing now lists `lens` + `google-patents`.
- arXiv live smoke (opt-in, one paced request) now skips with a reason on
  any upstream transport failure, not only the typed 406: live
  verification on 2026-10-25 saw the edge fail by not answering at all
  (20 s ReadTimeout after successful connect/TLS) rather than 406-ing.
  Both are upstream IP/edge conditions; the adapter's truthful-UA /
  Atom-Accept request shape and offline behavior are unchanged.

## [0.9.25] — Vendor meta_oxide (fork remote gone)

- The `opticsWolf/meta_oxide` fork remote returns `Repository not found`,
  breaking every fresh `cargo` resolution (CI included). The fork source at
  the pinned rev `a55c09f` is now vendored at `vendor/meta_oxide/`
  (everything but `.git/`, provenance in `vendor/README.md`) and
  `Cargo.toml` uses a path dependency. crates.io 0.1.1 was evaluated and
  rejected: it predates the fork's pyo3-gating fix (won't compile with
  `default-features = false`), the RDFa recursion fix (process-killing
  stack overflow), and output-shaping fixes the parity suites pin.
  Verified with a release `maturin develop` rebuild plus the metaextract
  parity suites and the full suite (11102 passed / 33 skipped, unchanged).

## [0.9.24] — Remove dead helpers left by the Rust ports

- Delete six unreferenced routines found by a CodeRadar call-graph scan:
  `guard._normalize_scopes` (M4), `robots._path_regex` (M9),
  `research_providers._first_desc`/`_strip_tags` (M12),
  `research_providers._join` and `research_categories._display` plus its
  `_PROVIDER_DISPLAY` table (0.6.0 overhaul), and the now-unused `import re`
  in `robots.py`. Parity suites vendor their own `_v_` copies and stay
  green; full suite unchanged at 11102 passed / 33 skipped.

## [0.9.23] — Cache-behavior docs and workflow close-out

- Document cache behavior in the skill and Quickref: per-response `cache_hit`
  on page/document reads, TTL search-result caching, uncached
  check/download/lookup/cite tools, and `prune`/`clear`/`reset` semantics.
  Sync CLI synopses for OpenAlex title/author, download resume, and cite
  `--from-pdf`. No PATH shim is shipped; the project-venv invocation remains
  the supported path. This closes the remaining plan workflow items; live
  arXiv/download successes stay upstream-dependent.

## [0.9.22] — Cite-from-PDF via detected DOI

- Add `from_pdf` to `export_citations` and `--from-pdf` to `gossamer cite`.
  Local `.pdf` inputs are detected automatically; the DOI is read from extracted
  text/metadata with a raw-byte fallback, and PDFs without a detectable DOI
  return a structured error instead of a guessed citation.

## [0.9.21] — Unpaywall fallback for DOI-to-OA lookup

- Add an opt-in Unpaywall v2 fallback to `locate_pdf`: OpenAlex runs first, and
  Unpaywall is queried only when `GOSSAMER_UNPAYWALL_EMAIL` is configured and
  OpenAlex yields no usable candidate (or fails). The live endpoint/auth
  contract was verified (real contact required; example.com yields HTTP 422).
  Results preserve OpenAlex-first provenance via `sources`/`provider_errors`.

## [0.9.20] — Safe download resume with Range/If-Range

- Add opt-in `resume` to `download_file` / `gossamer download --resume`. A partial
  destination is continued with `Range: bytes=<offset>-` plus stored `If-Range`
  validators (ETag/Last-Modified sidecar). A 206 with a matching Content-Range
  appends; a 200 restarts atomically; 416 and Content-Range mismatches preserve
  the partial file with structured errors. Without `resume`, 206 is still
  rejected as `partial_response`.

## [0.9.19] — OpenAlex fielded title/author search

- Add verified OpenAlex `title`/`author` controls through the adapter, category
  facade, toolbox/MCP tool, and `gossamer research --title/--author`. They map
  to the live-verified `title.search` and `raw_author_name.search` filters and
  combine with `filter=`; blank values and embedded commas are rejected locally.
  Valid only with `provider='openalex'` and rejected with `providers=`.

## [0.9.18] — Collection and routing documentation

- Add an end-to-end scholarly collection recipe to SKILL/Quickref/README:
  search, status-check, locate OA candidates, download, extract, cite. Clarify
  that `--try-mirrors` uses caller-supplied URLs and still applies robots/SSRF
  checks; do not bypass bot walls.
- Correct `AGENTS.md` patent routing: EPO/KIPRIS/PatentsView/Lens are key-gated;
  Google Patents is a keyless publication-number lookup only, not free-text search.

## [0.9.17] — Compliant caller-supplied PDF mirrors

- Add `fallback_urls` / `--try-mirrors` to `download_file`. Caller-supplied
  OA/repository candidates are tried sequentially; every candidate is checked
  independently against SSRF and robots policy, and attempts/selected source
  are returned with provenance. No mirror discovery or access-control bypass is
  performed automatically.
- If all candidates fail due to bot walls/access denial, return
  `human_action_needed` with each attempted URL and error; otherwise return
  `all_sources_failed`. Add local-server tests for fallback success, challenge
  failure, ordered attempts, and malformed mirror lists.

## [0.9.16] — Explicit scholarly merge by DOI/arXiv ID

- Add opt-in `providers=[...]` to scholarly research and `--providers` to the
  CLI. Multi-provider mode is sequential, never implicit, and currently only
  accepts providers from the scholarly category; it is mutually exclusive
  with a single `provider=`, OpenAlex `filter`, and `select`.
- Normalize DOI forms and arXiv IDs (matching versioned IDs by versionless key)
  and merge only on those strong identifiers. Preserve the first requested
  provider's canonical record, all source records/source names, and conflicting
  values. Records without a strong key remain separate; titles are not fuzzy-merged.
  Partial provider failures retain successful results and return provider errors.
- Add offline tests for DOI and arXiv-ID grouping, source/conflict preservation,
  unkeyed records, invalid provider combinations, partial failure, CLI forwarding,
  and deterministic order.

## [0.9.15] — Semantic Scholar Academic Graph adapter

- Add opt-in `semanticscholar` search/fetch support to the scholarly category;
  OpenAlex remains the default. Use the documented Graph API `/paper/search`
  and `/paper/{paper_id}` endpoints, bounded pagination, explicit paper fields,
  and Rust normalization kernels.
- Add optional `GOSSAMER_SEMANTICSCHOLAR_API_KEY` to the keystore template and
  send it only in the documented `x-api-key` header. Enforce at least one
  request/second. Keyless HTTP 429 responses fail with a message naming the
  setting rather than retrying the shared pool; authenticated retries use the
  common bounded Retry-After policy.
- Add mocked adapter/category/settings/Rust tests and an opt-in live smoke test
  that requires an API key. Update scholarly routing and provider docs.

## [0.9.14] — OpenAlex native filter/select controls

- Add OpenAlex-only `filter` and `select` passthrough to `research_by_category`,
  the toolbox/MCP registry, and `gossamer research --filter/--select`. Reject
  these controls for other providers and reject blank expressions locally.
  Cap OpenAlex `per_page` at the documented maximum of 100. Add offline tests
  for HTTP parameters, request caps, provider routing, and CLI forwarding.
  Fielded search and raw-URL passthrough remain deferred.

## [0.9.13] — DOI-to-open-access locator

- Add `locate_pdf` to the toolbox/MCP registry and `gossamer locate-pdf DOI`
  to the CLI. Normalize bare DOIs, `doi:` values, and DOI resolver URLs, then
  query OpenAlex using its documented DOI filter. Return ranked best-OA and
  other open-access PDF/landing-page candidates with source, license, version,
  and work metadata. This locates but does not download; closed-access and
  not-found works are explicit results, provider failures are errors.
- Add offline tests for DOI forms, filter/auth construction, best-location
  ranking/deduplication, landing-page fallback, closed/no-location/not-found,
  and provider errors. Keep OpenAlex as the scholarly default; Unpaywall and
  repository fallbacks remain follow-ups after their API/terms verification.
- Update the registry to 12 MCP tools and 13 CLI commands (including
  CLI-only `categories`).

## [0.9.12] — Validated standalone file downloads

- Add `download_file` to the toolbox/MCP registry and `gossamer download URL -o PATH`
  to the CLI. Stream to a temporary file under the configured/per-call size
  limit, revalidate redirects against SSRF/robots policy, and atomically install
  only after validation. Preserve existing files unless `--overwrite` is set.
- Infer PDF validation from `.pdf` output or `--expect-format pdf`; enforce `%PDF-`
  magic, `--min-bytes`, and classified HTTP/bot-wall/size/partial/network/local
  errors. Return final URL, content type, status, size, SHA-256, and output path.
  Resume support is deferred; unsolicited HTTP 206 responses are rejected.
- Update CLI/MCP parity to 11 tools (12 CLI commands including `categories`)
  and add local-server tests for success, redirect safety, robots, file clashes,
  PDF validation, HTTP errors, byte caps, and partial responses.

## [0.9.11] — OpenAlex contact and polite-pool request metadata

- Send `GOSSAMER_OPENALEX_EMAIL` as the documented `mailto` request
  parameter and in client-identification headers when configured. Remove the
  fabricated `research@example.org` fallback; no contact is sent unless the
  operator supplies one. Keep the API key optional for casual use and document
  that a free key raises the daily budget. Add request/retry regression tests.

## [0.9.10] — Consistent research-provider errors

- Keep `research` results list-valued on every path; put provider failures in a
  top-level `error` field and preserve engine metadata outside `results`.
  The `research` CLI now exits nonzero for top-level errors while still
  emitting parseable JSON.

## [0.9.9] — Reliable arXiv API requests

- Replace the stale arXiv User-Agent/contact placeholder with an identifiable
  project/version identity and explicitly accept Atom XML. Treat arXiv's empty
  HTTP 406 edge response as a possible temporary rate limit (typed error, no
  immediate retries); keep the opt-in smoke to one paced `id_list` request and
  skip clearly when the upstream edge is rate-limiting the network.

## [0.9.8] — Status-aware Python HTTP retries

- Retry only transient transport errors and HTTP 408/425/429/5xx; permanent
  HTTP and application errors fail immediately. Honor bounded `Retry-After`
  delta/date values and avoid retrying when the requested wait exceeds the cap.
  Add deterministic retry-policy tests.

## [0.9.7] — UTF-8-safe CLI output

- Configure direct CLI stdout/stderr as UTF-8 when supported, preventing
  non-ASCII JSON such as Greek `μ` from failing on Windows code pages.
  Add a subprocess regression test under a strict cp1252 stream.

## [0.9.6] — Lens patent aggregator

- New `lens` provider in the `patent` category (`epo` default, `kipris`,
  `patentsview`, `lens`): global patents via The Lens API
  (`POST api.lens.org/patent/search`, `GET /patent/{lens_id}`) with
  `Authorization: Bearer GOSSAMER_LENS_API_KEY` (request at
  `lens.org/lens/user/subscriptions`; self-serve trial is non-commercial /
  academic, so opt-in, never default). Covers WO/EP/DE/CN/US in one schema
  (DOCDB simple + INPADOC extended families) for CN/DE/WO where OPS family
  data is thin.
- `LensAdapter` (key-gated, fail fast): plain text becomes a `bool should`
  across `title`/`abstract`/`claim`; Lens IDs and bare publication numbers
  become exact `terms` lookups; dicts with `"query"` pass through as the
  full request body. `fetch` GETs by Lens ID with an `ids`-search fallback
  for publication numbers. `GOSSAMER_LENS_BASE` overrides the host (same
  pattern as PatentsView).
- Rust kernels `lens_parse_search/fetch` (`src/adapters/patents.rs`) plus
  mocked-shape regression tests (`tests/test_patent_adapters.py`,
  12 new) and Rust shape pins (`src/adapters/tests.rs`); `LENS_API_KEY`
  added to the keystore template; README/QUICKREF/ARCHITECTURE patent
  tables updated.

## [0.9.5] — CLI/MCP param parity, tables_as, office-oxide 0.1.10 fixes

- CLI gained the missing MCP parameters: `search --max-tokens`,
  `inspect --offset/--max-chunks/--structured`, `crawl --min-score` —
  all ten MCP tools now mirrored param-for-param (defaults match the
  registry exactly).
- SKILL.md: complete 11-command shorthand with flags, corrected keystore
  check command (`python -m gossamer.keystore --check`), dropped the
  `research_categories` tool parenthetical (CLI-only, not an MCP tool).
- README/QUICKREF: tool lists corrected to ten MCP tools + CLI-only
  `categories`; QUICKREF table updated with the new flags.
- `extract_document` gained `tables_as` (`json` | `markdown` | `csv`): spreadsheet
  (XLSX) tables render as a JSON array of `{sheet, headers, rows}`
  objects by default (new default), with pipe-table markdown and
  comma-separated blocks (one `## <sheet>` per sheet) as options. MCP
  param, CLI `--tables-as`, and registry all aligned; cache keys
  distinguish renderings.
- Fixed two dormant office-oxide 0.1.10 API breaks: `from_bytes` now
  requires an explicit format (every DOCX/XLSX/PPTX flat extraction
  failed) and `to_ir_json` returns a serialized JSON string whose tables
  moved under `sections[].elements` (structured XLSX payloads failed).
  Both are covered by new real-bytes tests (`test_xlsx_csv.py`).

## [0.9.3] — Directory rename, review

- Working directory renamed `stitch-web-researcher` → `gossamer`;
  README/harness paths follow. CodeRadar review 2026-09-09:
  no new debt, nothing to fix.

## [0.9.2] — CI matrix green (version-gated parity, pinned interpreters)

- CI matrix green again: ruff clean (78 errors cleared, test
  seams kept as `noqa`), Rust error spellings gated on the running
  interpreter's minor version (`d[slice]`, `re.sub`, `s[str]`,
  `urlsplit` scheme rules — one abi3 binary matches 3.10–3.13),
  hermetic URL corpus (`/root/relative` → unstatable path),
  platform-independent `_sanitize_filename`, mtime-cache test
  fixed (bump after the final write), CI pins current Python
  patches (stale preinstalled interpreters carry old `ipaddress`
  tables), test seams restored (`agent_tools.Path/httpx/
  _init_rust_logging`), `citeproc-py-styles` declared in
  requirements.

## [0.9.1] — Refactor release: adapters/ + lib.rs splits, no behavior change

- Split `src/adapters.rs` (7.5k lines) into `src/adapters/`:
  `common` + `finance`/`legal`/`scholar`/`patents`/`misc` + `tests`.
  Whole-item moves only (`pop_attr` rejoins its sole user BIS;
  stale section banners dropped); `mod.rs` re-exports keep every
  `crate::adapters::*` path stable. No behavior change (full suite
  identical: 10983 passed).
- Split `src/lib.rs` (1.6k lines) into `lib.rs` (pymodule registry
  only) + `fetch.rs` (transport/machinery) + `bridge.rs` (the 10
  fetch wrappers). Whole-item moves; cross-file names auto-upgraded
  to `pub(crate)`; the two source-pinning tests now read
  `src/fetch.rs`. No behavior change (full suite identical:
  10983 passed).

## [0.9.0] — Minor milestone: Rust port complete, PyPI unblocked

- Rolls up M1–M24 (pure kernels, all 35 adapter parsers, stateful-
  adjacent helpers, meta-oxide in-core, PDF images flag) with no
  behavior change over 0.8.24. First minor: the Python surface is
  stable (toolbox/MCP/CLI 1:1), `_core` carries the parsing load,
  and the PyPI blocker is gone.
- Clippy-strict clean on Rust 1.98 (`-D warnings`, zero behavior
  change — full parity suite re-run with no output changed).
- reqwest on rustls-tls instead of native-tls: no system OpenSSL
  needed to build or install (Linux manylinux wheels), same
  features otherwise; verified with a live HTTPS fetch.

## [0.8.24] — Document gaps: PDF images flag, tables-by-default

- `extract_document(..., include_images=False)`: PDF-only, requires
  `store=True` (in-band JSON errors otherwise, like store+pages).
  Collects `extract_image_bytes` per page (`page{i}_{j}.png`, capped
  at 200) into `<stem>.files/` via the previously caller-less
  `ResourceStore.extract_embedded` (new `## Figures` section, reported
  under `stored.resources.embedded`). Threaded through toolbox +
  MCP `ToolSpec` + CLI (`extract --store --store-dir
  --include-images`).
- Tables: verified they already render as markdown tables by default
  on both converters (pdf-oxide `to_markdown`, office-oxide sheets)
  — locked in with a fixture test, no flag added. Noted upstream
  behavior: pdf-oxide ignores tiny images below its size floor;
  vector-only figures have no raster bytes.
- Stale comments fixed (`document.py`, `resource_store.py` claimed
  image bytes were unretrievable); `SKILL.md` gains the
  Config/cache section + PDF limits from
  `docs/GOSSAMER_PDF_IMAGE_EXTRACTION.md` (repo + installed copy).

## [0.8.23] — Rust port M23: upstream RDFa fix integrated

- `meta_oxide` fork rev `81bdb53` → `a55c09f`
  (`fix/rdfa-property-typeof-recursion`, pushed to
  `opticsWolf/meta_oxide`): the item root's `NodeId` is threaded
  through RDFa property/value extraction, so a `property`+`typeof`
  element falls back to its text value instead of recursing without
  bound. Adds `ego-tree = "0.6"` over there + 2 regression tests
  (664 passed over there).
- Gossamer side: the `[typeof][property]` section-skip guard is
  removed (it would now drop valid data); cycle fixtures assert the
  fixed output instead of oracle equality (the installed 81bdb53
  bridge still crashes on them, so the fuzz oracle-skip stays).

## [0.8.22] — Rust port M22: meta-oxide as a Rust crate

- New `src/metaextract.rs` on the `meta_oxide` Rust crate (fork rev
  `81bdb53`, `default-features = false` — the fork fixed the
  feature gating so it builds without pyo3; crates.io 0.1.1 does
  not). Section extractors are reached through the crate's C-ABI
  (`ffi::meta_oxide_extract_*`); outputs pass through `sparse()`
  plus per-section normalizers so they match the Python
  `to_py_dict` shape exactly (absent `None`s, no empty vecs,
  single-element microdata/RDFa arrays unwrapped, `type_` back to
  `type`, oembed `Json|Xml` to `json|xml`). `meta_extractor.py`
  now prefers the kernels (legacy package = last-resort fallback),
  and the `meta-oxide @ git+...` line is gone from
  `pyproject.toml` — **PyPI publishing is unblocked**.
- Two documented refinements: `twitter` uses the with-fallback
  mapping everywhere (as `extract_all` always did), and
  `microformats` uses the combined parser (any `h-*` class, the
  crate's C-API shape; key presence preserved) instead of the 9
  named-field extractors, whose modules are not public API.
- Upstream bug found + guarded: an element bearing BOTH `property`
  and `typeof` sends the RDFa extractor into infinite mutual
  recursion (process-killing stack overflow in the OLD bridge too
  — same native code). The kernel skips the rdfa section when
  `[typeof][property]` matches; `merge`/`compact` never touch rdfa
  shapes, and the existing test only asserts key presence.
- NUL boundary: HTML NULs pre-replaced with U+FFFD (what the HTML
  tokenizer does anyway); a NUL-bearing base becomes NULL.
- Caught by parity: FFI `extract_twitter` already bakes in the
  fallback (plain is Python-only); `parse_html` aborts on
  `Some("")` bases while individuals keep raw URLs (None-retry).

## [0.8.21] — Rust port M21: models/structured_parser pure kernels

- New `src/miscutils.rs`: `models._domain_of` (manual netloc
  extraction — `//`/valid-`scheme://` only, case/userinfo/port
  preserved, empty falls back to input), `models._sha256_hex`
  (`sha2` crate), `structured_parser.classify_link` (query/fragment
  stripped before the extension check — the bug that bit on the
  first test run), `structured_parser.parse_page_range` (1-based
  inclusive ranges, byte-identical `ValueError` texts via
  `py_repr`, own `py_int` so the module stays independent).
  Wrappers keep the original gates/fallbacks (non-`str` inputs use
  the verbatim logic; `_parse_page_range_py` remains as the parity
  oracle). Pydantic models, oxide orchestration, wall-clock
  provenance, and the `urljoin` absolutizer stay Python by design.
- Caught by parity: `url_path` must strip `?`/`#` *before*
  authority-splitting; 23-digit pages fit `i128` on both sides.

## [0.8.20] — Rust port M20: stateful-adjacent pure kernels

- New `src/cacheutils.rs` (`blake2 0.11`): `Cache._disk_key`
  (blake2b-128 hex — fixed-output `Blake2b128`, since truncating a
  full blake2b-512 would give a *different* digest), `Cache._human_size`
  (`nan`/`inf` casing matches Python `.1f`), `resource_store`
  content-type sniffing and `_safe_name` slugger. `Cache` and
  `ResourceStore` objects stay Python (locks, file I/O, wall-clock
  TTL, byte payloads); only the layout helpers port so the on-disk
  format stays readable whichever side wrote it. Wrappers keep the
  original type gates (`encode`/`split`/`re.sub` run first) so exotic
  inputs raise byte-identical errors.
- Caught by parity: Rust `{:.1}` renders `NaN` vs Python `nan`;
  `Blake2bVar` does not exist in blake2 0.11 (use `Blake2b128`);
  parity tests must use `_outcome` for always-raising inputs.

## [0.8.19] — Rust port M19: register/patent/financial-XML kernels

- `src/xmlatom.rs`: namespace-URI resolution for prefixed attribute
  keys (`{uri}local`, ElementTree spelling; implicitly-bound `xml:`
  pre-seeded; `xmlns` declarations excluded) plus
  `descendant_text` (`.//{*}name`); `py_strip_chars` in
  `src/pycompat.rs` (`.strip(" —")`). Wrappers run `ET.fromstring`
  first, so malformed payloads keep raising `ParseError` in Python
  and `raw` stays byte-identical via re-attachment.
- `src/adapters.rs`: eCFR part DFS (zero-stripped two-pass walk,
  reversible-sequence errors) + part/title records (retired
  `_find_part`/`_sections`); Bundesbank generic-data `Obs` walk
  (keep-previous period, root-inclusive pre-order, out-of-check
  limit break; retired `_observations`); BIS structure-specific
  walk (eager TIME/OBS double-pops, `dim_` spread, embedded raw;
  retired `_observations`); EPO exchange-documents (last-doc-id
  wins, descendant names, lang-prefixed titles, charset-stripped
  snippets; retired `_text`/`_row`); KIPRIS items (duplicate-tag
  last-wins, eager get-chains, `ensure_ascii=False` raw; retired
  `_items`/`_item_to_dict`/`_row`).
- Caught by parity: dict children iterating keys in `_sections`,
  the stray `@staticmethod` on `_part`, KIPRIS fail-fast precedence.

## [0.8.18] — Rust port M18: XML feed kernels

- New `src/xmlatom.rs` (on `quick-xml` 0.42): ElementTree-shaped
  subset — namespace-ignoring local names, direct-text-only `.text`
  (grandchild tails invisible), predefined/char entity refs as
  `GeneralRef` events, XML 1.0 EOL normalization, unqualified-only
  attribute gets; plus `py_collapse_ws` in `src/pycompat.rs`.
  Wrappers run `ET.fromstring` first, so malformed feeds keep
  raising `ParseError` in Python and `raw` stays byte-identical
  (`ET.tostring` / verbatim text) via re-attachment.
- `src/adapters.rs`: arXiv Atom search (append-then-break slicing)
  + fetch (`abs/` validity gate, error record) with doi/category
  fallback chains and `_bare_arxiv_id`; PubMed esearch (direct
  `["esearchresult"]` indexing, per-char string idlists) + efetch
  (`MedlineCitation`/`Article` gating, collapsed titles, raw author
  parts).
- Caught by parity: entity refs arriving as separate events (the
  `&amp;` drop), PubMed string idlists iterating chars.

## [0.8.17] — Rust port M17: misc/geo/financial kernels

- `src/adapters.rs`: WorldBank retired-search note + indicator fetch
  (list-shape protocol, `or record_id` fallbacks, dated-pair join);
  FRED official observations + graph-CSV fallback (new
  `py_splitlines` in `src/pycompat.rs` with exact splitlines
  boundaries, shared `_record` builder with `[-10:]`/`[-50:]`
  windows); GitHub repo search + fetch (`str()` ids, url chains);
  Congress member search + fetch (dead `loc` skipped, em-dash
  snippet); NASA NeoWs search + fetch (ca/diam protocols, exact
  field evaluation order, fetch-ignores-ca); Software Heritage
  origin + SWEET-id rows (retired `_origin_row`); Overpass elements
  (6-tag cap, `name or type:id`); Census decoded rows (header
  lowering, dict-key iteration, empty-dict folding, `str()` id
  match, `raw` re-dumped from the rebuilt record).
  New `py_str_value` helper (Python-`str()` rendering incl.
  `1e+300`/`1.5e-07` float exponents); `_json_fallback` shared by
  all fetch fallbacks (`_yahoo_fallback` kept as alias).
- Caught by parity: container `str()` quoting (`['d']` not `[d]`),
  float exponent style, dict `rows[0]` iterating keys, empty-dict
  rows skipping the index filter, `.lower` (not `.get`) method
  names, header iteration (not indexing) errors, NASA ca-before-diam
  order, Census int `rows[0]` subscript errors.

## [0.8.16] — Rust port M16: scholarly JSON kernels

- `src/adapters.rs`: OpenAlex work search + fetch (author-display-name
  folding, `doi or id` url asymmetry, short fetch shape);
  Crossref work search + fetch (`(title or [""])[0]` first-char
  rule, nested-family/name authors, `date-parts` head, abstract
  head-or-list preservation, direct `["message"]` indexing with
  list/str integer-index errors, exact title → author-listcomp →
  published → author-join → snippet evaluation order); OpenLibrary
  doc search (guarded url, strict author/isbn joins, joined-then-
  sliced isbn snippet) + edition/work fetch (three-shape authors,
  falsy-filtered join, unconditional url, `key` fallback);
  DOAJ article search (doi hunt skipping non-dict identifiers,
  raw-`id` doi hits, list-only authors, `str()` fallback names).
  Shared `_json_fallback` helper (with `_yahoo_fallback` kept as an
  alias) for the fetch DOI-fallback protocol.
- Caught by parity: Crossref field evaluation order (title/authors
  before published before the author join), dict/str authorships
  iterating keys/chars in OpenAlex/OpenLibrary, Crossref fetch
  `string indices must be integers` vs list message.

## [0.8.15] — Rust port M15: financial JSON kernels

- `src/adapters.rs`: Eurostat JSON-stat unpacking (dimension index
  inversion with `sorted(index, key=index.get)` ordering incl.
  TimSort-comparison simulation for mixed orders, stride/float-lane
  indexing with the `idx < len` guard, `int()` flat-key parsing,
  strict id joins) with `(record, dims, payload)` triples so the
  wrapper rebuilds native-dim `fields` + `raw`; CoinGecko coin
  search + market fetch (raw-`.upper()`, `?` vs `""` rank defaults,
  top-level falsy → empty); AlphaVantage match search (4-key note
  or-chain, `note or query` title) + OHLCV fetch (note rows marked
  with Null meta).
- Caught by parity: Eurostat id joins raise on non-string codes,
  `.items()` errors name `items` (new `attr_error_attr` helper),
  float indices raise only when the length guard passes, dict
  `sizes` reverse fine, and single-element sorts never compare.
- `EurostatAdapter`/`CoinGeckoAdapter`/`AlphaVantageAdapter`
  search/fetch delegate to Rust and re-attach `raw`; retired
  `_unpack`. Bundesbank/BIS SDMX-ML stays Python pending `quick-xml`.
- Parity proof: `tests/test_rust_parity_adapters.py` (~5800 checks
  incl. seeded fuzz + stubbed-HTTP end-to-end seam tests) + 11 Rust
  unit tests.

## [0.8.14] — Rust port M14: German-legal / register / preprint kernels

- `src/adapters.rs`: OLDP case rows (court-name rendering, `…`
  snippet join with per-snippet `[:200]`, statute fetch branch),
  Federal Register documents (agency lazy to fields time,
  results/documents envelope fallback), BioRxiv papers (server
  threaded into flat fields, DOI/interval shapes share one
  collection kernel), ChemRxiv items (truthiness-filtered author
  join vs unfiltered topics join, dict-key/char iteration,
  data-or-body fetch shapes).
- Caught by parity: OLDP string snippets slice to chars (the shared
  `subscript_hits` helper was wrong there), `agency.get` must not
  raise before the snippet, and non-list ChemRxiv authors render
  whole via `str()` (no `name` lookup).
- `OldpAdapter`/`FederalRegisterAdapter`/`BioRxivAdapter`/
  `ChemRxivAdapter` search/fetch delegate to Rust and re-attach
  `raw`; retired `_court_name`/`_case_row`/`_doc`/`_paper`/`_item`.
  eCFR's multi-HTTP orchestration stays Python for a later pass.
- Parity proof: `tests/test_rust_parity_adapters.py` (~3900 checks
  incl. seeded fuzz + stubbed-HTTP end-to-end seam tests) + 10 Rust
  unit tests.

## [0.8.13] — Rust port M13: legal/patent JSON kernels

- `src/adapters.rs`: CourtListener opinion/cluster rows (tag-strip
  *before* slicing the snippet), GovInfo package rows + summary
  fetch (download-link preference, `str()` published), HUDOC ECtHR
  rows (search applies no result cap), PatentsView rows (nested
  patent_number/title/date defaults, `error` → `RuntimeError`);
  new `RuntimeError` arm in `to_py_err`. All four keep flat `fields`
  (no adapter-namespaced sub-object — unlike the M12 batch).
- Caught by parity: the CL snippet slice sits outside `_strip_tags`,
  HUDOC search iterates results with no truthiness check, and
  `GovInfoAdapter.fetch` reads `.get("download", {})` (missing →
  `{}`) while `_row` uses `or {}`.
- `CourtListenerAdapter`/`GovInfoAdapter`/`HudocAdapter`/
  `PatentsViewAdapter` search/fetch delegate to Rust and re-attach
  `raw`; retired `_row` helpers (EPO/KIPRIS XML adapters untouched).
- Parity proof: `tests/test_rust_parity_adapters.py` (~2900 checks
  incl. seeded fuzz + stubbed-HTTP end-to-end seam tests) + 9 Rust
  unit tests.

## [0.8.12] — Rust port M12: Yahoo / NVD / Zenodo parse kernels

- `src/adapters.rs`: Yahoo quote-search + chart-meta fetch (incl. the
  `record_id` fallback spelling protocol), NVD CVE-id routing +
  vuln-search/fetch rows (CVSS bucket preference, raw-id/title kept
  unrendered, `published` dict slices raise `KeyError`), Zenodo
  hit building (`_names` join-`TypeError` index, `resource_type`
  navigation, `_strip_tags`), plus an `IndexError` arm in `to_py_err`
  and shared `subscript_hits`/`slice_refs` slice helpers.
- Caught by parity: NVD routing must not strip (the wrapper strips),
  Python `$` matches before trailing `\n`, dict `title`-missing
  reads `id`, truthy non-dict `resource_type` is kept, and the pilot
  Open-Meteo path must slice exactly once.
- `NvdAdapter`/`ZenodoAdapter`/`YahooFinanceAdapter` search/fetch
  delegate to Rust and re-attach `raw`; retired `_row`/`_hit`/`_names`.
  Boundary note: non-JSON-native `record_id`s (tuples/sets/objects)
  arrive `str()`-rendered (`_yahoo_fallback`).
- Parity proof: `tests/test_rust_parity_adapters.py` (~1900 checks
  incl. seeded fuzz + stubbed-HTTP end-to-end seam tests) + 8 Rust
  unit tests.

## [0.8.11] — Rust port M11: adapter pilot (parse kernels)

- `src/adapters.rs`: Open-Meteo geocoding/forecast parsing and
  Frankfurter pair-splitting/rate parsing (v2 + map shapes) with
  exact values, defaults, and error paths (incl. `KeyError(slice)`
  and the id/url `0` vs `None` default asymmetry).
- Deliberate split: URL/params/HTTP/keys/rate/retry stay Python, so
  all existing httpx-mock tests pass unchanged; parsing (where the
  historical bugs lived) is Rust. Records cross minus `raw`.
- Parity proof: `tests/test_rust_parity_adapters.py` (136 checks) +
  3 Rust unit tests.

## [0.8.10] — Rust port M10: budget kernels

- `src/budget.rs`: two-pass truncation, JSON-fit testing, links
  reserve split, research shrinking (incl. crash paths + tail drop),
  payload shrinking — with `json.dumps(indent=2, ensure_ascii=True)`
  vs pydantic raw-UTF-8 serialization kept distinct per path.
- `ContentBudget` keeps `_fit_json` (Python build-callback) and
  delegates the rest.
- Parity proof: `tests/test_rust_parity_budget.py` (210 checks incl.
  seeded fuzz) + 4 Rust unit tests.

## [0.8.9] — Rust port M9: robots.txt

- `src/robots.rs`: path extraction, rule compilation (wildcards,
  anchors), group parsing/selection (exact/substring/star, delay
  fallback), longest-match-wins evaluation with faithful
  `splitlines` semantics.
- `RobotsChecker` keeps cache/TTL/threading/fetch; rules cross as
  plain tuples.
- Parity proof: `tests/test_rust_parity_robots.py` (594 checks incl.
  seeded fuzz) + 4 Rust unit tests.

## [0.8.8] — Rust port M8: SSRF guard

- `src/ssrf.rs`: `ssrf_check_url` replicating CPython `ipaddress`
  tables exactly (v4/v6 private lists minus exceptions, v6 reserved
  list, mapped-unwrap delegation, `%zone` scoping, bracket/NFKC
  validation, port-0 defaulting) with identical messages.
- `gossamer/ssrf.py` keeps `SsrfBlockedError`, the env bypass, and
  the wrapper (−100 lines).
- Parity proof: `tests/test_rust_parity_ssrf.py` (every probed IANA
  boundary × schemes/ports/userinfo, exact messages, DNS shapes,
  wrapper type) + 4 Rust unit tests.

## [0.8.7] — Rust port M7: citations

- `src/cite.rs`: `BibliographicRecord` PyO3 class (get/set, kwarg
  constructor), record building over JSON snapshots (incl. the
  propagating AttributeError/TypeError/IndexError/KeyError paths and
  the string-indexed `date-parts` quirks), BibTeX/CSL-JSON(order-
  preserving)/APA/MLA formatters, raw venue/abstract extractors.
  `enrich_with_doi`, `dedupe_records`, `format_citations` and the
  citeproc branch stay Python.
- `gossamer/citations.py` keeps the public surface (incl. private
  `_apa_approx`/`_mla_approx` aliases used by tests).
- Parity proof: `tests/test_rust_parity_citations.py` (vendored v0.8.6
  originals, exact-format strings, error paths, 150-round fuzz) +
  4 Rust unit tests.

## [0.8.6] — Rust port M6: token budgets (tiktoken-rs)

- `src/tokens.rs`: model→encoding resolution (vendored registry +
  local table + prefix + default), BPE counting/truncation/packing
  over six embedded encodings, byte-exact special-token errors.
  `gpt2` resolves by name but counts via the Python fallback
  (`embedded_encodings()` draws the line); char fallback stays Python.
- Parity proof: `tests/test_rust_parity_tokens.py` (live-map
  resolution battery, exact counts/truncations, error messages,
  fallback contract) + 4 Rust unit tests.

## [0.8.5] — Rust port M5: category routing

- `src/categories.rs`: `classify_query` (verbatim keyword tables,
  word-boundary matching, distinct-hit scoring, table-order ties).
  `Category` objects/descriptions/providers/factories stay Python.
- Parity proof: `tests/test_rust_parity_categories.py` (every keyword
  in isolation = table-drift guard, mixed queries, 500 seeded fuzz
  rounds) + 2 Rust unit tests.

## [0.8.4] — Rust port M4: guard kernels

- `src/guard.rs` (+ shared `src/pycompat.rs`): scope/config validation
  with identical messages, overlapping chunking, untrusted-text
  normalization (C* strip + NFKC via `unic-ucd-category`), span
  redaction, untrusted wrapping. ML-backed `JailGuardGuard` and
  orchestration (`evaluate`/`merge_reports`) stay Python.
- Documented boundary: lone surrogates cannot cross PyO3 (invalid
  UTF-8) — Python strips them, Rust raises at conversion.
- Parity proof: `tests/test_rust_parity_guard.py` (vendored v0.8.3
  originals + 500 seeded fuzz rounds over hostile Unicode) + 5 Rust
  unit tests.

## [0.8.3] — Rust port M3: sections + BM25

- `src/sections.rs`: heading splitting (ATX + Setext, lookaheads as
  proven-equivalent post-filters), tokenization, BM25 (bit-identical
  f64), budget selection with char-based slicing and tuple `anchors`.
- `gossamer/sections.py` is now re-exports of the PyO3 classes/functions.
- Parity proof: `tests/test_rust_parity_sections.py` (vendored v0.8.2
  original + seeded markdown fuzz, 477 checks incl. exact float
  equality) + 4 Rust unit tests.

## [0.8.2] — Rust port M2: dedupe matching core

- `src/dedupe.rs`: `dedupe_plan` (DOI/URL/hash key computation +
  first-seen collision loop over pre-extracted fields; Python keeps
  attribute extraction and outcome reassembly with live objects).
- `gossamer/dedup.py` shrunk by 74 lines of dead matching code.
- Parity proof: `tests/test_rust_parity_dedupe.py` (vendored v0.8.1
  original, 12 cases × 8 `by` permutations + 300 seeded fuzz rounds
  over dicts/objects/non-string values) + 4 Rust unit tests.

## [0.8.1] — Rust port M1: URL identity + text-link primitives

- `src/urls.rs`: `normalize_url` / `canonical_url` / `content_hash`
  (operation-for-operation `urllib.parse` parity incl. `;params` drop,
  bracket/NFKC validation, `parse_qsl`/`urlencode` query semantics).
- `src/textlinks.rs`: `text_links_scan` (Unicode-aware stop class,
  trailing-punct strip, `www.` promotion, ordered dedup).
- Python `config` / `dedup` / `text_links` delegate to `_core`.
- Parity proof: `tests/test_rust_parity_urls.py` (vendored v0.8.0
  originals + seeded fuzz, 276 checks) + 8 Rust unit tests + full
  suite green (1599 passed).

## [0.8.0] — direct harness integration

- `gossamer` CLI (`python -m gossamer.cli`, `gossamer` console script):
  `search` / `research` / `categories` / `inspect` / `batch` / `extract` /
  `check`, same JSON as the MCP tools, global `--cache-dir` / `--config` /
  `--keystore` / `--log-level` flags (before or after the subcommand).
- `skills/gossamer/SKILL.md` (routing, budgets, auth) for Claude Code
  (`~/.claude/skills/`) and pi (skills dir); repo-root `AGENTS.md` for
  Codex; README harness matrix (pi / Codex / Claude Code) updated.
- **Breaking**: MCP tool + toolbox method `focused_discovery` renamed to
  `crawl` (same params, same JSON); CLI subcommand consolidated to a
  single `crawl` (aliases dropped). Update saved prompts accordingly.

## [0.7.0] — settings files + patent category

### File configuration & keystore (no code changes)

- `gossamer.json` toolbox options (explicit path > `$GOSSAMER_CONFIG` >
  `./gossamer.json` > `~/.gossamer/config.json`), merged under environment
  variables in `mcp_server` (`ToolboxConfig.from_dict`, nested `guard` dict,
  unknown keys warn + ignore). New knobs also wired: `cache_memory_entries`.
- Keystore for secrets (`gossamer/keystore.py`, `gossamer/settings.py`):
  explicit path > `$GOSSAMER_KEYSTORE` > config `"keystore"` field >
  `~/.gossamer/keys.json`. Resolution order everywhere: explicit arg >
  `GOSSAMER_*` env > legacy `STITCH_*` env > keystore > config `"keys"` >
  default. Short or full key names both work; conventional third-party names
  (`GOOGLE_API_KEY`, …) now also fall through to the keystore.
- `python -m gossamer.keystore --init [--init-config] [--check]`: templates
  (0600) + validation that never prints secrets; world-readable keystores warn.

### Patent category + wave-4 adapters (all key-gated)

- New `patent` category (`epo` default, `kipris`, `patentsview`) + tight
  classifier keywords (bare `pct`/`claims` deliberately excluded).
- `EpoOpsAdapter` (OPS 3.2 OAuth2 + CQL search + EPODOC fetch),
  `KiprisAdapter` (Plus REST `serviceKey`, XML-only), `PatentsViewAdapter`
  (Search API, `X-Api-Key`, `api/v1/*`, `{error,count,total_hits}` envelope).
- JPO and DPMAconnectPlus documented but not implemented (endpoints behind
  account walls / paid contracts — see `docs/PATENT_LANDSCAPE_2026-09-05.md`).
- Key-gated live smoke tests (skip without keys); mocked-shape regression
  tests for all three.

## [0.6.0] — gossamer rename + review implementation

### Rename: `stitch-web-researcher` → `gossamer`

- Distribution, import package, Rust core module (`gossamer._core`), CLI
  (`gossamer-mcp`, with a `stitch-web-researcher-mcp` alias kept), MCP server
  name, and default cache dir (`.gossamer_cache/`) all renamed.
- Env config moved `STITCH_*` → `GOSSAMER_*`. Every reader honors the legacy
  spelling as a fallback (incl. the Rust core's `ALLOW_PRIVATE` /
  `MAX_RESPONSE_BYTES` and the SSRF escape hatch, now `GOSSAMER_ALLOW_PRIVATE`);
  new code must use `GOSSAMER_*`. Central helper: `gossamer.env.getenv`.
- Cargo version re-synced with pyproject (both 0.6.0); the provider
  `User-Agent` now derives from the installed dist version instead of a
  hardcoded string.

### Review fixes (`docs/REVIEW_2026-09-05.md` §H)

- **A.1** `float` params render as `{"type": "number"}` (was array-of-string).
- **A.2** document downloads stream under `max_response_bytes` (Content-Length
  early-reject + chunk cap); local files pre-checked via `stat()`.
- **A.3/A.4** shared `ensure_str_list` input guard: bare strings wrap, `None`
  and wrong types become one JSON error (check_sources, batch, export,
  crawl seeds).
- **A.5** registry `kwargs()` deep-copies mutable defaults per call.
- **A.6** malformed `GOSSAMER_*` numerics warn + fall back (no startup crash).
- **A.7** `pytest-xdist` added to requirements (mandated by `addopts`).
- **A.8** `research()`/`web_search(search_only=False)` honor `provider=` +
  `max_results=`; result envelope gains `provider`.
- **A.9** search-cache hits reset the `dropped_dupes` counter.
- **A.10** `check_sources(mode="content")` is a real GET probe; unknown modes error.
- **B.1** one `canonical_url()` identity for cache/dedup/visited/batch/crawl
  (www/case/port/slash/fragment/tracking-param variants collapse; query
  handling per call site: keep/drop/drop-tracking).
- **B.3** `focused_discovery(..., use_smart=)` (registry + MCP included).
- **B.4** domain adapters are process-wide singletons: politeness/quota state
  persists across calls.
- **B.5** sitemap probes validate (SSRF) + throttle per-domain.
- **B.6** batch engine returns per-URL HTTP provenance (Rust `BatchPage` +
  `FetchMeta`; wire ABI is now 5-tuples, old 4-tuples still accepted); batch
  entries carry real `fetched_at/http_status/final_url/content_type` plus
  Tier-1.2 resume fields.
- **C.1** bounded guard-verdict LRU (4096) and fetch-stat key maps (1024).
- **C.3** classifier is count-based with table-order tie-break (was first-hit).
- **C.4** new knobs: `cache_memory_entries`, `GOSSAMER_MAX_RESPONSE_BYTES`,
  `GOSSAMER_LIVENESS_TIMEOUT`, `GOSSAMER_LOG_LEVEL` (documented).
- **C.5** `offset`-past-EOF returns a `warning` (absent when unset, so the
  `"warning" in payload` contract still means "warned").
- **C.7** lint: zero *new* ruff findings vs 0.5.7 (baseline was already red;
  not yet cleaned).
- **F.1/F.3/F.5** versions re-synced; README tool count + test badge fixed;
  package exports now include `search_category`, `CATEGORIES`, `classify`,
  `check_liveness`, `dedupe`, `content_hash`, `format_citations` and the
  wave-3 adapters.

### Providers: fixes (`docs/LIVE_PROVIDER_TEST_2026-09-05.md` §3)

- FRED (official API + keyless CSV fallback), NASA (`rest/v1` paths),
  NVD (real CVE API 2.0 host/params/parse), Zenodo (InvenioRDM paths),
  Yahoo search (`quotes`/`shortname`), AlphaVantage (`bestMatches`),
  BioRxiv (free text raises an actionable error), CourtListener fetch
  (`/clusters/` + token auth + actionable 401), eCFR (versioner-API rewrite),
  Federal Register (keyless `www.` host, `conditions[term]`, `results` envelope),
  Overpass (kumi.systems mirror), Software Heritage (origin lookup),
  Census (no empty `key=`).
- **Removed:** `EurlexAdapter`, `GermanGovAdapter` (endpoints do not exist).
- `financial` default provider is now keyless-first (`yahoo`).

### Providers: new (`docs/PROVIDER_ALTERNATIVES_2026-09-05.md`)

All verified live before implementation, with mocked-shape regression tests:
`oldp` (Open Legal Data, German/EU case law + statutes), `hudoc` (ECtHR),
`govinfo` (US gov publications, DEMO_KEY), `frankfurter` (FX, v2),
`eurostat` (EU macro, JSON-stat), `bundesbank` (DE/Eurozone SDMX),
`bis` (central-bank SDMX), `coingecko` (crypto). Wired into
`research_by_category` (`legal`: +oldp/hudoc/govinfo; `financial`:
+yahoo/frankfurter/eurostat/bundesbank/bis/coingecko/alphavantage;
`scholarly`: +zenodo; `geo`: +overpass). Euro-centric classifier keywords
folded in (no new top-level category).
- Live smoke suite extended to every keyless adapter (29 tests).

## [Unreleased]

- **`research_by_category`: taxonomy on demand, single tool.** The separate
  `research_categories` MCP tool is removed; `research_by_category` now takes an
  optional `query` and, when called with no query (or an empty/whitespace
  string), returns the live category → provider taxonomy as JSON so the model
  can discover which `provider` id to pass. The tool surface is back to 10 tools.

- **Concise LLM-facing tool descriptions.** Trimmed the `research_by_category`,
  `focused_discovery`, `inspect_html_page`, `web_search`, `export_citations`,
  and `extract_document` descriptions (and their verbose params) to cut the
  per-context tool payload by ~530 tokens (~16%, 3,356 → ~2,830). 
  `describe_categories()` now lists only category names; the full provider
  taxonomy is fetched on demand via a no-query `research_by_category` call.

- **Parallel test runs by default.** `pytest` now runs under pytest-xdist
  (`addopts = "-n auto -m 'not slow'"`); run serially with `-p no:xdist`.

- **Citations: APA (7th) now renders via citeproc-py (official CSL engine).**
  `citations.py` gains an optional CSL rendering path: `to_apa` builds
  CSL-JSON (lowercase `id`; string `container-title`, since citeproc-py's
  plain formatter does a bare `str()` on list fields) and renders it with the
  bundled `apa.csl` style through `CitationStylesBibliography`. When
  citeproc-py is not installed, or the style file is unavailable, it falls
  back to the retained pure-Python approximation, so the module and the
  `export_citations` tool stay fully functional offline. MLA has no style
  shipped with citeproc-py-styles, so it always uses the approximation.
  citeproc-py / citeproc-py-styles are an optional `citations` extra (lazy
  import; BibTeX / CSL-JSON formatters stay pure and tests stay green with
  or without it). Adds `TestCiteprocIntegration` (citeproc path + forced-
  unavailable fallback). Full suite green (1162 passed).

- **`agent_tools.py` composition split (god-class reduction), incremental.**
  The 5100-line `WebResearcherToolbox` facade is split into focused
  collaborators; each phase keeps the class body's behaviour identical and
  the full suite green.
  - **Phase 1** (`config.py`, `models.py`, `fetch.py`, `crawl.py`): moved
    module-level helpers out of `agent_tools.py` and re-exported them so the
    public import surface (`mcp_server.py`, `__init__.py`, tests) is
    unchanged.
  - **Phase 2** (`search.py`): moved the search concern (search/failover,
    merge + dedup, result-level cache, provider resolution, `_finish_search`)
    into `SearchService`. The three public search entry points stay on the
    facade as thin delegations; `SearchService` reads shared state through
    `self._tb` (the toolbox), so a caller that reassigns `tb.providers` is
    seen live instead of via a stale captured copy.

- **Unified API-access interface: `ResourceAdapter`** (new ABC in
  `search_providers.py`). Every data source the harness can ask for -- a web
  search engine, a scholarly index, a legal/financial/geo feed -- now shares
  one contract: politeness (per-call gap + jitter), a hard per-window quota
  (raises the new `QuotaExhaustedError`), auth injection, live header-based
  retuning, and a retry/backoff `search()` wrapper. Callers never see a raw
  429; a quota stop is never retried so the harness can fail over.
  - `SearchProvider` is now a narrowing of `ResourceAdapter`
    (`domain="search"`); the five search engines are unchanged from the
    outside (all existing provider tests still pass).
  - New `research_providers.py` module with two concrete domain adapters built
    on the base: `OpenAlexAdapter` (scholarly, polite-email auth) and
    `OpenMeteoAdapter` (geo, 10 000/day quota). More follow the §4 matrix in
    `docs/research_access_layer_plan.md`.
  - `RateLimit` gains `jitter`, `quota`, `quota_window`; new exports
    `RateState` / `QuotaExhaustedError`.
  - **Per-provider politeness + quota defaults wired into every legacy
    search engine** (previously they all fell through to `RateLimit()`
    with `jitter=0.0` / `quota=None`, so search had no jitter and no
    quota enforcement). Each engine now falls back to its own constant
    when constructed without an explicit delay, encoding the engine's
    real limits: DuckDuckGo/Browser-Oxide `1.0 s + 1.0 s` jitter, no
    quota; Google `0.2 s + 0.1 s` jitter, `100/day`; Bing `0.2 s + 0.1 s`
    jitter, no quota; Exa `0.1 s + 0.05 s` jitter, `1000/month`. An
    explicit `delay`/`RateLimit`/`fetch_delay` still wins; the module
    constants are never mutated by construction.
  - **DuckDuckGo politeness unified to a single default (`1.0 s + 1.0 s`
    jitter) across standalone use and the toolbox default.** The toolbox
    now constructs its auto-default provider as
    `DuckDuckGoProvider(delay=config.ddgs_delay, jitter=config.ddgs_jitter)`
    instead of a flat `delay=1.0`; `ToolboxConfig` gains `ddgs_jitter`
    (default `1.0`) alongside `ddgs_delay`, and `mcp_server.py` exposes it
    via `STITCH_DDGS_JITTER` (default `1.0`). `DuckDuckGoProvider` and the
    base `_init_rate_limit` accept an optional `jitter` that only applies
    when a float `delay` is given; the module-level `_DUCKDUCKGO_RATE_LIMIT`
    constant is unchanged by construction. Search politeness stays fast in
    tests: `search_interval=0` skips the gap (and its jitter) entirely.
- **`ExaProvider` no longer depends on the `exa-py` SDK.** It now calls
  Exa's REST API directly with `httpx` (`POST
  https://api.exa.ai/v1/search`, `Authorization: Bearer`), so Exa works
  out of the box whenever `EXA_API_KEY` is set -- no optional package to
  install. The public contract is unchanged (same `search_type` /
  `search(query, max_results)` shape, same `title`/`url`/`snippet`
  output). The `_exa_available` guard is removed; `get_default_providers`
  now enables Exa purely on `EXA_API_KEY`.
- **Exa provider surface expanded** to mirror the `exa-py` SDK search
  options against the REST API. `ExaProvider.search()` now accepts SDK-style
  keyword arguments forwarded to `POST /v1/search`: `type` (all Exa modes --
  `auto`/`instant`/`fast`/`deep-lite`/`deep`/`deep-reasoning`),
  `contents` (`highlights`/`text`/`summary`/`extras`/`livecrawl`/`maxAgeHours`),
  `include_domains` / `exclude_domains`, `start_published_date` /
  `end_published_date`, `category` (`company`/`publication`/`people`/...),
  `moderation`, `system_prompt`, `output_schema` (structured output),
  `additional_queries` (deep-search variants), `text_filters`,
  `result_filters`. snake_case SDK names translate to the REST camelCase
  fields; an explicit `num_results` overrides `max_results`. Results always
  carry `title`/`url`/`snippet` (toolbox-compatible) plus richer fields
  (`text`, `summary`, `publishedDate`, `author`, `linkingDomains`,
  structured `content`) when the API returns them. The base interface
  (`_search_impl`, `search(query, max_results)`) is unchanged. Tests:
  `tests/test_exa_provider_features.py` (+18).
- **Fetch-path politeness: configurable jitter + crawl-aware throttling.**
  The per-domain fetch gap is now `fetch_interval + uniform(0, fetch_jitter)`
  where `fetch_jitter` is a new `ToolboxConfig.fetch_jitter` (default `1.0`,
  preserving the historical 0.5-1.5 s gap; set `0` to disable). The old
  hardcoded `random.uniform(0.0, 1.0)` is gone. Throttling is now
  crawl-aware: `crawl()` forwards its root host key as `politeness_root` to
  the fetch path, so only same-domain (intra-site) pages are spaced out --
  cross-domain links (each visited at most once) skip politeness entirely,
  keeping the crawl fast without hammering external hosts. Single/batch
  fetches pass `politeness_root=None` and keep the historical per-domain
  behaviour (a first visit to any unseen domain takes no gap). Wired through
  the MCP server as `STITCH_FETCH_JITTER` (default `1.0`). Tests:
  `tests/test_s7_fetch_politeness.py` (+8).

- **Citation reconstruction and export (Plan workstream 1, new `citations.py`).**
  Reconstructs bibliographic records from the result dicts the scholarly
  adapters already return (`doi`, `id`, `title`, `authors`, `published`,
  `raw`) with **no extra network calls**, and renders them as BibTeX,
  CSL-JSON, APA or MLA. The adapters support two shapes -- the unified form
  (`authors` a ", "-joined string, `published` a date string) and Crossref's
  native form (`authors` a list of `{family, given}` dicts, `published` a
  `{date-parts}` dict) -- and `record_from_result()` normalises both.
  `enrich_with_doi()` can optionally make one canonical DOI lookup per
  unique DOI to fill a missing venue/abstract; the adapter is injectable so
  tests stay offline. `format_citations()` accepts adapter result dicts, bare
  DOIs, or URLs, and dedupes by DOI then URL. The new `export_citations`
  MCP tool (`config.py` registry + `agent_tools.py` facade method) takes a
  `list[str]` of DOIs/URLs/JSON-serialized dicts and returns the formatted
  citations as text (a JSON error dict on empty / bad style, never a raise).
  APA/MLA are documented approximations, not a full CSL-STYLE processor.
  Tests: `tests/test_citations.py` (+32).

- **Result dedup + source liveness (Plan workstream 2, new `dedup.py` / `liveness.py`).**
  Shared, offline-testable helpers: `dedup.content_hash()` (SHA-256 of trimmed
  text) and `dedup.dedupe(results, by=("doi","url","hash"))` → `(kept, dropped)`
  with `dropped` a list of `{index, reason, match}`; accepts dicts and
  attribute-objects. `citations.dedupe_records` now delegates to the shared
  helper. `liveness.check_liveness(url, timeout)` probes a URL through the
  existing httpx/SSRF/robots pipeline via injectable deps, returning
  `{url, status, alive, http_status, error?}` (status ∈ ok/unreachable/blocked/error).
  New `check_sources(urls, mode="status")` toolbox tool (SSRF-validated, polite,
  sequential) and a `liveness_timeout` `ToolboxConfig` field. `research()` now
  reports `dropped_dupes`. Tests: `tests/test_dedup_liveness.py` (+26).

- **Category-aware routing: per-provider access (Plan workstream 3).**
  A category now groups one or more providers; `search_category` /
  `research_by_category` take an optional `provider=<id>` to call any of them
  **separately**. There is **no automatic fallback chain** — the model chooses
  the source (avoids N+1 calls by design). New categories `legal`
  (courtlistener/ecfr/federalregister/eurlex/german) and `financial`
  (alphavantage/yahoo); `scholarly` exposes openalex/crossref/arxiv. New
  keyword seeds `_LEGAL` / `_FINANCIAL`; `_ADAPTER_FACTORIES` + `_PROVIDER_DISPLAY`
  register the new adapters; `describe_categories()` auto-updates the LLM
  description. Invalid `provider=` for a category returns an error dict (never
  raises, never contacts a wrong source). Payload gains `available_providers`.
  Tests: `tests/test_research_categories.py` (+6).

## [0.5.0]

- **`research_by_category`: category-aware, provider-specific search tool.**
  A thin overlay on the generic `web_search` toolbox. Given a free-form
  query it classifies the query into a domain *category* and triggers the
  provider best suited to it, so the harness can reach domain sources
  (scholarly / geo) without knowing their names up front.
  - Categories are declared as data in the new `research_categories.py`
    (`scholarly` -> `openalex`, `geo` -> `open-meteo`, `general` ->
    `duckduckgo`); classification is keyword based with word boundaries so
    `late breaking news` does not match the bare token `lat`. The
    `general` category is the implicit fallback.
  - The routing table is the single source of truth: the tool's LLM-facing
    `description` is auto-generated from it (`describe_categories()`), so
    adding a category updates the description with no drift. A domain
    category routes to its adapter called directly (kept out of the default
    search provider list so `web_search`'s behaviour is untouched); the
    engine fallback goes through the normal caching/deduped search path.
  - `research_categories()` introspection helper returns the taxonomy as
    JSON. It is a callable facade method but is deliberately **not**
    registered in `TOOL_REGISTRY`, so it is not part of the MCP surface.
  - Version bump `0.4.13 -> 0.5.0` (Python + Rust core in sync).

## [0.4.13]

- **Phase 6 (`discovery.py`, `budget.py`): extract the final two cohesive
  clusters of the `agent_tools.py` composition split.** This is the last
  composition phase -- the four extracted modules from Phase 1 plus these
  two leave the `WebResearcherToolbox` facade as a thin composition root
  (public entry points, tool dispatch, and `research()` orchestration stay
  on the facade). Each collaborator reads shared state through
  `self._tb` (the toolbox), mirroring `SearchService` / `FetchService` /
  `DocumentExtractor` / `Crawler`.
  - **`discovery.py` -> `ResourceDiscovery`**: moves the site-resource
    discovery cluster (`discover_resources` full implementation,
    `_find_feed_links`, `_probe_sitemaps`, and the `_DISCOVER_*` /
    `_FEED_*` / `_LINK_*` constants) out of the facade. The facade keeps one
    thin `discover_resources` delegation, so the tool registry and public
    surface are unchanged. URL-prep / robots / rate-limit / visited-state
    reads go to `self._tb._prepare_url`, `self._tb._robots_disallows`,
    `self._tb._claim_in_flight`, `self._tb._release_in_flight`,
    `self._tb._rate_limit_domain`, `self._tb._validate_url`, and the fetch
    reads to `self._tb._fetch._fetch_html_with_html` /
    `self._tb._fetch._static_fetch`.
  - **`budget.py` -> `ContentBudget`**: moves the output-content budget
    enforcement (`_truncate`, `_content_budget`, `_shrink_parsed_payload`,
    `_shrink_research`, `_json_fits`, `_fit_json`) out of the facade; it
    reads configuration through `self._tb` (`model_name`, `link_budget_ratio`,
    `max_markdown_chars`, `max_tokens`). Every external caller is
    retargeted: `fetch.py` / `document.py` / `crawl.py` call
    `self._tb._budget.*`, and the facade's own `research()` calls
    `self._budget._fit_json` / `self._budget._shrink_research`. The moved
    clusters gain the imports they lost with the move
    (`json`, `copy`, `re`, `count_tokens`, `truncate_to_tokens`,
    `ParsedDocumentPayload`, `_JSON_FIT_FLOOR`, `urljoin`, `urlparse`).
    Tests that patched moved seams (`tb._FEED_TYPE_PREFIXES`) now read
    `tb._discovery._FEED_TYPE_PREFIXES`.

## [0.4.12]

- **Phase 5 (`crawl.py`): extract the focused-crawl orchestration into a
  `Crawler` collaborator.** Moves the best-first crawl cluster — the
  `_CRAWL_*` scoring constants, `_crawl_tokens`, `_crawl_topic_words`,
  `_crawl_is_document`, `_crawl_anchor_context`, `_crawl_path_prior`,
  `_crawl_term_hits`, `_crawl_excerpt`, `_crawl_expand_query`, `_crawl_score`,
  `_shrink_crawl`, and `crawl()` — out of the `WebResearcherToolbox` facade
  into `crawl.py` (which already held the `_CrawlCorpus` /
  `_load_thesaurus` helpers). The facade keeps one thin delegation (`crawl`)
  so the public import surface and tool dispatch are unchanged. `Crawler`
  reads all shared toolbox state through `self._tb` (the toolbox), mirroring
  `SearchService` / `FetchService` / `DocumentExtractor`: FetchService reads
  go to `self._tb._fetch.*`, and the 6 facade-state reads (`_validate_url`,
  `_fit_json`, `max_tokens`, `max_markdown_chars`, `search_web`,
  `_inspect_html_page_impl`) are retargeted to `self._tb.*`. `_crawl_host_key`
  is a small static helper shared by the kept facade method
  `_rate_limit_domain`, so it stays on the facade and the 4 `crawl()` calls
  are retargeted to `self._tb._crawl_host_key`. The moved cluster gains the
  imports it lost with the move (`re`, `os`, `normalize_url`,
  `DOCUMENT_EXTENSIONS`, `SsrfBlockedError`). Tests that patched moved seams
  (`tb._crawl_score`, `T._crawl_excerpt`, ...) now call `Crawler.*`.

## [0.4.11]

- **Phase 4 (`document.py`): extract the document-extraction + structured-
  inspection concern into a `DocumentExtractor` collaborator.** Moves the
  `_finish_document`, `extract_document`, `_fetch_document_url`,
  `_download_and_extract`, `_extract_document_pages`, `_parse_document_pages`,
  `_extract_local`, `_extract_from_bytes`, `_extract_json_text`,
  `_extract_xml_feed`, `extract_document_structured`,
  `_extract_document_structured_impl`, `_extract_html_tables`,
  `inspect_html_structured`, and `_inspect_html_structured_impl` cluster out of
  the `WebResearcherToolbox` facade into `document.py`. The facade keeps three
  thin delegations (`extract_document`, `extract_document_structured`,
  `inspect_html_structured`) so the public import surface and tool dispatch are
  unchanged. `DocumentExtractor` reads all shared toolbox state through
  `self._tb` (the toolbox), mirroring `SearchService` / `FetchService`: a
  caller that reassigns toolbox attributes is seen live instead of via a stale
  captured copy. The one internal caller of a moved method (`inspect_html_page`
  -> `_inspect_html_structured_impl`) is retargeted to
  `self._doc._inspect_html_structured_impl`; `fetch.py`'s
  `self._tb._extract_html_metadata` stays on the facade. Tests that patched
  moved seams (`tb._extract_local`, `tb._fetch_document_url`,
  `tb._extract_from_bytes`, `agent_tools.extract_tables_from_html`) now patch
  `tb._doc.*` / `document.*`.

## [0.4.10]

- **Per-phase versioning of the `agent_tools.py` composition split.** Each
  composition phase now bumps the patch version by 0.0.1 (Phase 3 = 0.4.10),
  so every extracted collaborator has its own released version. Phase 3
  (`fetch.py`): moves the fetch/inspect concern (fetch strategies, page-level
  two-tier cache, `inspect_html_page` / `batch_inspect_pages`, result
  scanning) into a `FetchService` collaborator, leaving thin facade
  delegations.

## [0.4.9]

- **`use_smart` is now an explicit tri-state render strategy** (was `bool`/
  `None`). New values: `"auto"` (default, follows `fetch_mode` -- static
  first, stealth `browser_oxide` on failure/non-text), `"browser"` (headless
  browser first, static on failure), `"static"` (static-only). The per-call
  default is now `"auto"` (previously `False`), so the `auto` -> stealth
  fallback is active by default through every entry point, including the
  `execute_tool` / MCP path that previously forced static-only. Backed by
  `FetchMode` plus `_coerce_fetch_mode` / `_resolve_fetch_strategy`, which
  collapse `(fetch_mode, use_smart)` into one of four strategies
  (`static-only`, `browser-only`, `browser-first`, `auto`). Passing a bool
  now raises `ValueError` instead of being misread.

- **Crawl now reports `fetch_method` on every page record** (root and
  discovered pages), so a crawler can see which pages needed the stealth
  browser. Previously only `inspect_html_page` / `research` surfaced it.

- **Batch `batch_inspect_pages` `fetch_mode="auto"` now falls back to the
  stealth browser** (was static-only). A page the static Rust engine can't
  render (empty / non-text / JS-rendered body) is re-fetched through the
  Python `browser_oxide` path, exactly like single-page `inspect_html_page`
  and crawl, and the entry's `fetch_method` reports `"stealth-fallback"`
  (or `"static"` for pages the static engine served). The whole batch stays
  static-only for `fetch_mode="static"`, and the page cache is overwritten
  with the method that actually served each page.

- **Tool surface reduced 13 → 7 via clean folds (P8)**. The single
  `TOOL_REGISTRY` now exposes: `web_search` (folds the old `search_web`
  pure-search and `research` orchestration into one tool with a `search_only`
  flag -- `false`/default keeps the old research behavior), `inspect_html_page`
  (new `structured=True` returns the old `inspect_html_structured` payload),
  `batch_inspect_pages`, `extract_document` (new `structured=True` returns the
  old `extract_document_structured` payload), `discover_resources`, `crawl`,
  and `manage_cache` (folds the old `clear_cache` / `prune_cache` /
  `reset_visited` cache tools into one `action`-dispatched tool). The old
  `search_web`, `research`, `extract_document_structured`,
  `inspect_html_structured`, `clear_cache`, `prune_cache`, `reset_visited`
  methods are retained as thin backing methods so existing callers and tests
  keep working; `get_stats` remains a toolbox method but is no longer exposed
  as an MCP/LLM tool.

- **Indirect prompt-injection hardening of delivered content (Pattern 3 + 4).**
  When the optional guard is enabled, every delivered scope is (a) wrapped in
  an explicit `<untrusted-web-content source="url">` marker carrying a
  directive that the enclosed text is data, not instructions (Pattern 3), and
  (b) normalized before the detector scans it: every Unicode `C*` category
  character (zero-width spaces U+200B/U+200C/U+200D, zero-width joiner, BOM,
  bidirectional controls U+202A..U+202E, other `Cf`) except `\n\r\t` is
  stripped, and NFKC normalization resolves compatibility glyphs (fullwidth,
  ligatures, circled). The detector therefore scores exactly what the model
  reads, and redaction offsets stay aligned. NFKC does **not** merge true
  homoglyphs (Cyrillic `а` vs Latin `a`) -- those are ordinary letters, not
  compatibility chars -- and are left to the detector / an allowlist. The
  transform is opt-in: with the guard off (the default) output is
  byte-identical. `guard.normalize_untrusted_text()` is exported for reuse.

## [0.4.8] — semantic crawl: BM25/IDF frontier scoring, thesaurus, richness, ranked documents, discovery seeds

- **BM25/IDF scoring (feature A)**: the crawl frontier's relevance score
  now weights terms by inverse document frequency over the pages fetched
  so far (`_CrawlCorpus`, fed after every successful fetch and before that
  page's links are scored). While fewer than 3 pages have been read all
  weights are flat, so the scorer starts exactly like v0.4.6 and sharpens
  as the crawl reads the site.
- **Anchor context (feature A)**: words within ±50 chars of a link's
  anchor text in the containing page's rendered markdown join the
  candidate's label (capped at 8 tokens, highest-frequency first, cached
  per page per anchor; fail-open when the anchor is not in the body).
- **URL path priors (feature A)**: documentation-ish paths
  (`/docs/`, `/blog/`, `/api/`, …) score ×1.15 and transactional ones
  (`/pricing`, `/careers`, …) ×0.85, applied only in the non-degenerate
  (≥ 3 pages) regime. Table-driven in `_CRAWL_PATH_PRIOR_GROUPS`.
- **Offline thesaurus (feature B)**: `thesaurus.json` (31 clusters,
  ~230 curated topic terms, no ultra-generic tokens) expands the query
  with half-weighted synonyms, capped at 2× the base size, deterministic
  iteration. The query echo reports additions ("deep learning +2").
  Loader fails open to expansion-off on any problem.
- **Richness payload (feature C)**: every page record now carries
  `content_chars` (full delivered size, pre-skim) and `term_hits`
  (query-term occurrences in the full body). Opt-in `excerpts=True`
  adds a keyword-densest 300-char `excerpt` per page (window 300,
  step 100; densest window wins, ties earliest, zero density omitted,
  ellipses mark a window not touching the head or tail).
- **Ranked documents (feature D)**: `documents` is now a rank-ordered
  list of `{url, anchor, score}` records — scored at first sighting
  with the live corpus (depth 0, no decay), floored by `min_score`
  (below-floor entries counted in `documents_below_score` and
  reported in `skipped`); still never fetched.
- **Search prior (feature E1)**: `search_prior=True` (opt-in) runs one
  site-scoped web search (`site:<host> <focus>`, top 5) before the crawl
  and feeds the results into the frontier at depth 1 with a rank bonus
  (+0.1/(rank+1), ties by rank). Results are exempt from `min_score`
  (the engine already ranked them), document results route to
  `documents` like page links, and a failed search is fail-open
  (warning logged, the crawl continues link-graph only). The payload
  echoes `search_prior` and, when on, `search_results` (eligible
  count).
- **Seed URLs (feature E2)**: `seed_urls` (list, default empty) are
  caller/agent-supplied starting URLs — normalised against the root,
  SSRF-checked in full (S1), pushed at depth 0 (their children are
  depth 1), and subject to `min_score`; a below-floor seed is skipped
  with reason `"seed below min score"`, a blocked one as
  `"ssrf blocked"`. Seed fetch failures are normal non-fatal `errors`
  entries that do not consume budget.
- **Cross-modal loop (feature E3)**: the intended agent pattern (no
  mechanism added): crawl → top `documents` → `extract_document` → its
  `links` (v0.4.5 text link detection) → next crawl with `seed_urls`.
- New tests: 16 for A+B, 7 for C+D, 14 for E1–E3 in
  `tests/test_crawl_semantic.py`; legacy no-corpus `_crawl_score` calls
  return bit-for-bit v0.4.6 results.

## [0.4.7] — clean-install fix for the meta-oxide dependency

- `meta-oxide` now resolves to the packaging-fixed fork
  (`git+https://github.com/opticsWolf/meta_oxide.git@81bdb53`, v0.1.2).
  The PyPI releases ship a broken sdist (missing python source), so a
  clean `pip install` of this package failed before this fix. Verified in
  a fresh venv: install + full suite green (860 passed, 1 skipped, 7
  deselected). Note: the PEP 508 direct reference means this project
  cannot be uploaded to PyPI until meta-oxide 0.1.2 is published and the
  dependency is switched back to `meta-oxide>=0.1.2`.
- `browser-oxide` moved to the optional `[browser]` extra: PyPI ships
  macOS/Windows wheels only, so it could never install on Linux; the code
  degrades to the static fetch path when it is absent.

## [0.4.6] — focused crawl

- New tool: `crawl(root_url, query=None, max_depth=3, max_pages=15,
  same_host=False, min_score=0.05)` — bounded BFS over the link graph with a
  relevance-ranked frontier (`score × 0.7^depth`; query coverage +
  containing-page topic coverage); flat scores degrade to plain BFS; failed
  fetches do not consume the page budget; documents collected, never fetched;
  full pages stay in the page cache for in-full re-reads (registry: 13 tools)

## [0.4.5] — text-level link detection

- `extract_links(text)`: stdlib regex detector for URLs written inside
  document text (`http/https` + `www.` promotion, trailing Latin/CJK
  punctuation stripped, deduped, capped at 50); wired into
  `extract_document` (`links`) and `extract_document_structured`
  (`payload.links`)

## [0.4.4] — bugfix plan release

- All nine `docs/IMPLEMENTATION_BUGFIX_PLAN.md` items: URL rejections honor the JSON
  error contract; serialized JSON is never string-cut (M11 shrinkers);
  section selection sees Setext headings; batch 4-tuple ABI parity with
  single-page reads; named Rust type aliases; `normalize_url("report.pdf")`
  no longer promoted to a URL; provider visibility (`available_providers`,
  fallback note); `_risk_name` enum/str normalization; `benchmarks.py --guard`
  with a planted-injection corpus and stub/real backend auto-selection
- `.pdb` untracked and excluded from wheels via `.gitignore` (closes P3)
- Test count 734 → 816

## [0.4.3] — research orchestration (Tier 3.13)

- New tool: `research(topic, depth=5, max_tokens=0)` — search, dedupe,
  fan-out through the normal page pipeline, per-source status + provenance,
  global budget with later sources yielding first; synthesis left to the
  calling agent

## [0.4.2] — sitemap-aware discovery (Tier 3.12)

- New tool: `discover_resources(url)` — feed declarations
  (`<link rel=alternate>`) plus a bounded `/sitemap.xml` probe (index hops
  ≤ 3, ≤ 10 fetches, 500 URLs per sitemap, 1000 total); page left unvisited

## [0.4.1] — HTML table extraction (Tier 3.11)

- `inspect_html_structured` gains `tables` (top-level `<table>` grids,
  capped at 20 tables × 500 rows, cells truncated at 1000 chars) via a new
  Rust binding; raw HTML kept on the static fetch path (5-tuple)

## [0.4.0] — more input formats (Tier 3.10)

- `extract_document` supports 11 formats: PDF, DOCX, XLSX, PPTX, TXT, MD,
  CSV, JSON, XML, RSS/Atom feeds (returned as entry lists)

## [0.3.4] — real async path (Tier 2.9)

- `batch_inspect_pages_async` (Rust `batch_research` fan-out); honest
  documentation that async wrappers are thread-pool offloading, not native
  async I/O

## [0.3.3] — search-result caching (Tier 2.8)

- Provider search results cached and merged across provider fallback

## [0.3.2] — transport overrides (Tier 2.7)

- Proxy, custom headers, and cookie support on the static fetch path
  (config + `STITCH_*` env knobs)

## [0.3.1] — observability (Tier 2.6)

- Fetch telemetry in `get_stats` (per-domain counters, cache hit rate,
  timings) plus a Rust log bridge

## [0.3.0] — disk cache eviction (Tier 2.5)

- Disk cache size cap with LRU eviction; new `prune_cache` tool

## [0.2.3] — prompt-injection guard (§7)

- Optional `[guard]` extra (JailGuard): lazy import, fail-open, annotate vs
  redact modes, chunked scanning with cached verdicts, `STITCH_GUARD_*` env
  knobs, `get_stats()["guard"]`

## [0.2.2] — conditional revalidation (Tier 1.4)

- Stale page-cache entries revalidated with ETag/Last-Modified (304) before
  full re-download

## [0.2.1] — provenance (Tier 1.3)

- `fetched_at`, `http_status`, `final_url`, `content_type`, `content_hash`
  in research payloads

## [0.2.0] — chunked reads (Tier 1.2b)

- `inspect_html_page` paging via `offset` / `max_chunks` (resumable reads of
  over-budget pages)

## [0.1.35] — page-range reads (Tier 1.2a)

- `extract_document` page ranges (PDF pages / XLSX sheets)

## [0.1.34] — relevant sections (Tier 1.1)

- Over-budget pages deliver query-relevant sections instead of
  head-first truncation

## [0.1.33] — M16

- `extract_document` tool description advertises only the formats it can
  deliver

## [0.1.32] — M15

- Retry 429/503 and honor `Retry-After`

## [0.1.31] — M14

- Text-gating decision uses head, middle, and tail samples

## [0.1.30] — M13

- Caller `RateLimit` is copied, never aliased and mutated

## [0.1.29] — M12

- Relative hrefs in delivered markdown are absolutized against the page URL

## [0.1.28] — M11

- Payload budgeting no longer re-tokenizes on every pass; shrink-then-
  serialize instead of cutting serialized JSON

## [0.1.27] — M10

- Batch failures explicit with a tagged `BatchEntry`

## [0.1.26] — M9

- One shared HTTP client across fetches (connection pool reuse)

## [0.1.25] — M7

- Per-process state bounded (LRUs with caps) so long-lived MCP servers do
  not grow without limit

## [0.1.24] — M6

- `asyncio.get_running_loop` replaces deprecated `get_event_loop`

## [0.1.23] — M5

- gpt-4o mapped to the correct tiktoken encoding

## [0.1.22] — M4

- `truncate_to_tokens` fallback cut clamped (never past the last token
  boundary)

## [0.1.21] — M3

- `@retry` on `search_web` was dead code; retry moved into provider search

## [0.1.20] — M2

- Provider aliases actually select providers

## [0.1.19] — M1

- Local file paths are never promoted to URLs

## [0.1.18] — P8

- Unified tool registry + `execute_tool` dispatcher (single source of truth
  for all surfaces)

## [0.1.17] — P7

- Shipped typing surface: `py.typed` + `_core.pyi`

## [0.1.16] — P2

- `pdf_oxide` / `office_oxide` imports made lazy (`documents` extra)

## [0.1.15] — P1

- Real runtime dependencies declared; optional extras split (`mcp`,
  `documents`, `guard`-style)

## [0.1.14] — S4

- robots.txt compliance (Disallow/Allow + Crawl-delay + opt-out)

## [0.1.13] — S7

- MD5 cache-key hashing replaced with blake2b

## [0.1.12] — S6

- `clear_cache` scoped to cache-owned files (no more `rmtree` of the
  configured dir)

## [0.1.11] — S5

- Cache and toolbox made thread-safe (locking, atomic writes, in-flight URL
  guard)

## [0.1.10] — S3

- Response size cap + content-type gate in the Rust core

## [0.1.9] — S2

- Hidden HTML (`display:none`, comments, scripts) stripped before markdown
  conversion

## [0.1.8] — S1

- SSRF guard for LLM-supplied URLs (DNS resolution of every returned
  address, private/internal ranges, `.local`-style suffixes)

## [0.1.7] — C2

- Static fetch path extracts real metadata (`fetch_html_full` keeps the raw
  HTML so meta-oxide runs without a second fetch)

## [0.1.6] — C7

- CI made green and deterministic (clippy type aliases, ruff pin, OS-split
  install steps)

## [0.1.5] — C6

- `batch_inspect_pages` shares the page cache with single-page inspection

## [0.1.4] — C5

- `parse_html` populates `ParsedDocumentPayload.links` (deduped, titled,
  typed, capped)

## [0.1.3] — C4

- Document-cache hits re-apply the token/char budget on read

## [0.1.2] — C3

- URLs marked visited only after a successful fetch; cache served on repeat
  visits; `reset_visited` exposed; clear resets the visited set

## [0.1.1] — C1

- Links quota reserved in the output budget so content-rich pages keep
  follow-up links (`delivered_links`)

## [0.1.0] — initial release

- Hybrid Rust/Python web researcher: Rust async fetch core (PyO3), page
  cache with TTL, multi-provider search (DDG/Google/Bing/Exa), markdown
  extraction with token-aware budgeting, MCP server
