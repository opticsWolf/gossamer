# gossamer — quick reference

Command-level companion to [Architecture](./ARCHITECTURE.md). Full manual:
[README](../README.md). Per-version history: [Changelog](../CHANGELOG.md).
Planning history: local `planning/` (unsynced).

## Tools (twelve MCP tools; CLI = MCP 1:1 plus `categories` and `skills`)

| Tool | CLI | Essentials |
|---|---|---|
| `web_search` | `gossamer search QUERY` | `--search-only` (no fetch), `--max-results 5`, `--max-tokens`, `--depth 5`, `--provider`, `--use-smart auto\|browser\|static` (fetch phase) |
| `research_by_category` | `gossamer research QUERY` | `--category`, `--provider`, `--providers` (explicit scholarly merge), `--max-results 5`; OpenAlex-only `--filter` / `--select` / `--title` / `--author`; empty query prints taxonomy |
| `inspect_html_page` | `gossamer inspect URL` | `--query` (focus slice), `--use-smart auto\|browser\|static`, `--offset 0`, `--max-chunks 1`, `--structured`, `--store-dir D` (full page + images to `<stem>.md` / `<stem>.files/`; ignored with `--structured`) |
| `batch_inspect_pages` | `gossamer batch URL…` | same shape per URL, caller order preserved; `--use-smart auto\|browser\|static` (browser = sequential) |
| `download_file` | `gossamer download URL -o PATH` (`--output PATH`) | `--min-bytes 1`, `--max-bytes 0` (configured cap), `--expect-format auto\|pdf`, `--overwrite`, `--resume`, `--try-mirrors URL…` (caller-supplied, sequential, policy-checked); fresh downloads stream to an atomic file, resume appends with Range/If-Range; does not extract |
| `locate_pdf` | `gossamer locate-pdf DOI` | Returns OpenAlex OA candidates (plus Unpaywall v2 when `GOSSAMER_UNPAYWALL_EMAIL` is set) with source/license/version provenance; does not download |
| `extract_document` | `gossamer extract SRC` | `--pages 10-20`, `--structured`, `--tables-as json\|markdown\|csv` (Excel tables incl. legacy `.xls`/`.xlsb`; default json, csv = one `## <sheet>` block per sheet), `--store [--store-dir D] [--include-images]` (PDF figures; needs `--store`), `[--prefer-jats \| --no-prefer-jats]` (default on: DOI-resolvable sources try publisher full-text XML first) |
| `discover_resources` | `gossamer discover URL` | feeds + bounded `/sitemap.xml` probe |
| `crawl` | `gossamer crawl URL` | `--query`, `--max-depth 3`, `--max-pages 15`, `--min-score 0.05`, `--same-host`, `--excerpts`, `--search-prior`, `--seed-urls`, `--use-smart` |
| `manage_cache` | `gossamer cache` | `prune` (default) \| `clear` \| `reset` |
| `export_citations` | `gossamer cite` | `--style bibtex\|csl-json\|apa\|mla`, `--enrich`, `--no-dedupe`, `--from-pdf` (cite local PDFs via detected DOI) |
| `check_sources` | `gossamer check URL…` | `--mode status\|content` |

All commands accept `--cache-dir DIR`, `--config PATH`, `--keystore PATH`,
`--log-level LEVEL`, and `--fetch-mode auto|browser|static`; `-h/--help`
works at every command level. `--fetch-mode` sets the render baseline for the
whole CLI run; `--use-smart` is the per-command override. `auto` is static-first
with a stealth fallback, `browser` is stealth-first (static fallback), and
`static` never renders. A cached page is reused only when its render
strategy satisfies the request; `fetch_method` reports `static`, `browser`,
or `stealth-fallback`.

CLI-only: `gossamer categories` prints the routing table (not an MCP
tool; the toolbox method `research_categories()` backs it). Also CLI-only:
`gossamer skills list|show|install` manages the bundled agent skill — the
same file the MCP server serves as the `skills://gossamer` resource;
`install` copies it into Claude Code (`~/.claude/skills`) and OpenCode
(`~/.config/opencode/skills`) discovery directories, non-destructively
without `--force`.

`extract --pages` cannot combine with `--store`. `include_images` is PDF-only (JATS route: documented no-op — figures are remote hrefs, not saved). Scholarly `extract` prefers publisher full text (JATS XML via EuropePMC, then PLOS) when resolvable: sections/GFM tables/remote-figure hrefs/fused math (`$…$`, `$$… \tag{N}$$`); `pages=` with a JATS-resolvable source errors (sections, not pages); `structured=true` or spreadsheet `tables_as=json/csv` skips the route. JATS markdown trends shorter than the same paper's PDF extraction (direction, not a number) — the win is correct math. Absence of `jats_source` in provenance means the PDF path served it. `download --resume` continues a partial file with Range/If-Range (servers that ignore Range restart; unsatisfiable ranges preserve the partial file); without `--resume`, unexpected partial-content responses are rejected.

## Cache behavior

`inspect`/`extract` responses carry `cache_hit: true` on cache reads; paging re-reads the cached full text. `search` results are cached per query for the TTL. `check`, `download`, `locate-pdf`, and `cite` are never cached. `cache prune` keeps valid entries, `clear` wipes caches plus visited URLs, `reset` forgets visited URLs only. `pip install gossamer-web` installs the `gossamer` and `gossamer-mcp` commands; source checkouts can use `bin/gossamer` or set `GOSSAMER_RUST_BIN`.

## Providers (keyless unless 🔑)

- **scholarly** → `openalex` (default), `crossref`, `arxiv`, `zenodo`, `semanticscholar`, `huggingface` (models + cards), `huggingface-papers` (search-only) (opt-in)
- **legal** → `courtlistener`, `ecfr`, `federalregister`, `oldp` (DE), `hudoc` (ECtHR), `govinfo`
- **patent** → `epo` 🔑, `kipris` 🔑, `patentsview` 🔑, `lens` 🔑, `google-patents` (keyless number lookup; others fail fast without keys; `lens` aggregates WO/EP/DE/CN/US, trial is non-commercial/academic)
- **financial** → `yahoo`, `frankfurter`, `eurostat`, `bundesbank`, `bis`, `coingecko`, `alphavantage` 🔑
- **geo** → `open-meteo`, `overpass`
- **general** → `duckduckgo` (Rust CLI/MCP and Python API both auto-register Google/Bing/Exa when their keys are set; `browser` = stealth DDG HTML engine, needs the `[browser]` extra)

Keyed failures name the exact variable (`GOSSAMER_EPO_KEY`) — surface it, don't retry.

## Config knobs (defaults)

`cache_dir ./.gossamer_cache` · `cache_ttl_seconds 3600` · `cache_max_bytes 0` (=∞)
· `ddgs_delay/jitter 1.0` · `domain_delay 0.5` · `max_markdown_chars 8000`
· `max_tokens 0` (=∞) · `model_name gpt-4o` · `fetch_mode auto`
(`GOSSAMER_FETCH_MODE` env / `gossamer.json:fetch_mode`; CLI `--fetch-mode`)
· `respect_robots true` · `max_response_bytes 5 MiB` · `liveness_timeout 10s`
· `search_merge false` · `conditional_revalidation true`.
Env-only browser knobs: `GOSSAMER_BROWSER_TIMEOUT 45s` (floor 5s),
`GOSSAMER_BROWSER_PROFILE chrome`, and `GOSSAMER_BROWSER_SIDECAR` (explicit
sidecar path/command). Renders are always out of process.
Env `GOSSAMER_*` beats file; `STITCH_*` legacy honored.

## Paths

- Keys: `$GOSSAMER_KEYSTORE` > `gossamer.json:keystore` > `~/.gossamer/keys.json`
- Config: explicit > `$GOSSAMER_CONFIG` > `./gossamer.json` > `~/.gossamer/config.json`
- `python -m gossamer.keystore --init` (0600 template) · `--init-config` · `--check`

## Build & test

```bash
pip install gossamer-web                              # released CLI + MCP + _core
# or, in a source checkout:
pip install -r requirements.txt
maturin develop --release
pytest -q -n auto --ignore=tests/test_live_smoke.py   # hermetic default
cargo test --lib                                       # Rust kernels
GOSSAMER_LIVE=1 pytest tests/test_live_smoke.py        # opt-in drift check
```

## Gotchas

- Long crawls outlast harness timeouts: `max_pages ≤ 15` or raise the budget.
- `store=True` writes `<stem><ext>` + `<stem>.md` under `stored_documents/` (default) and rewrites Markdown image refs into `<stem>.files/`; `inspect URL --store-dir D` does the same for HTML pages.
- Tables render by default; figures need `--store --include-images`; vector-only figures have no bytes.
- Guard is off by default (`GuardConfig(enabled=True)` + `gossamer-web[guard]` extra to arm).
- `use_smart="browser"` / `--fetch-mode browser` needs the `gossamer-web[browser]` extra (Linux x86_64, Windows x86_64, macOS arm64) or the standalone `gossamer-browser` sidecar 0.2.3+; without one browser requests fall back to static (global `browser` mode errors clearly). Browser batches are sequential, so keep them small. An explicit `browser`/`static` request bypasses a cache entry from the other engine; `auto` accepts any.
- Install the sidecar with `pip install gossamer-browser`, `gossamer-browser-install`, or `cargo binstall gossamer-browser`. The Rust CLI/MCP and Python API share it; without it they fall back to static fetching.
- Browser renders are sidecar-isolated: a sidecar crash/hang becomes `BrowserRenderError`; `browser-first` falls back to static; strict browser failures return an error. `GOSSAMER_BROWSER_TIMEOUT` defaults to 45s. See [`browser_oxide_crash.md`](./browser_oxide_crash.md).
- Rust browser egress (sidecar 0.2.3+) is SSRF-guarded: the sidecar resolves and pins every
  target IP, blocks private/loopback/link-local/metadata ranges, allows only
  ports 80/443, disables HTTP/3, and disables
  WebSocket/WebRTC/WebTransport/SSE and iframes. Automatic escalation remains
  default-off.
- `GOSSAMER_RUST_BIN` overrides binary discovery when testing a custom CLI/MCP build. The release wheel bundles both binaries under `gossamer/_bin/`.
- `~/.gossamer/` absent is normal (created only by `keystore --init`).
- OpenAlex is keyless for casual use; optional `GOSSAMER_OPENALEX_KEY` raises the daily budget. `GOSSAMER_OPENALEX_EMAIL` adds an operator-supplied `mailto` contact; no placeholder is sent. OpenAlex 429s are two documented kinds: per-second (wait a moment) or daily budget (`not_enough_credits` — wait for the reset; the typed error carries `X-RateLimit-Reset` seconds).
- Semantic Scholar is opt-in and keyless-capable; its shared pool can 429. Configure `GOSSAMER_SEMANTICSCHOLAR_API_KEY` for an individual one-request-per-second allowance.

## Collection flow

`research QUERY --category scholarly` → `check URL --mode status` → `locate-pdf DOI` (optional) → `download URL -o FILE --expect-format pdf` → `extract DOI` (JATS-first: publisher full text when resolvable) or `extract FILE --no-prefer-jats` → `cite DOI` (or `cite FILE.pdf [--from-pdf]` when the DOI is detected from the file). `--try-mirrors URL…` accepts only explicit caller-supplied OA/repository candidates; robots/SSRF checks apply to each. Review license/access terms before redistribution.
