# gossamer-browser sidecar

Optional one-shot renderer for gossamer's `browser` / `browser-only` fetch
strategies. The binary embeds the `browser_oxide` engine (a from-scratch Rust
browser with V8 and BoringSSL); the main `gossamer` binary never links it.

## Why a sidecar

`browser_oxide` can abort the process on some cold renders. Keeping it in a
separate executable means a native abort only kills the renderer, not the CLI
or MCP server. It also keeps the optional browser dependency out of the main
build and lets each platform ship a prebuilt renderer.

## Build

`browser_oxide` builds from source and needs:

- Rust 1.97+ (the crate declares 1.91)
- NASM (BoringSSL assembly)
- LLVM/libclang (`LIBCLANG_PATH`) for bindgen
- CMake, a C/C++ toolchain
- Linux: `libfreetype-dev` and `libfontconfig-dev` at link time
- macOS arm64: `brew install nasm llvm cmake ninja pkg-config freetype
  fontconfig`, then set `LIBCLANG_PATH=$(brew --prefix llvm)/lib`

```bash
cd rust/browser-sidecar
cargo build --release --locked
```

The crate is deliberately **not** a member of the main `rust/` workspace: its
native dependency tree is large and would make the normal workspace gates
require the browser toolchain. It has its own `Cargo.lock`.

GitHub Actions builds Linux x86_64, Windows x86_64, and macOS arm64.
The combined `Release` workflow (`.github/workflows/release.yml`) handles
`browser-sidecar-v*` tags: it builds the binaries, packages platform wheels,
publishes them to PyPI as `gossamer-browser`, and attaches both the wheels and
raw binaries to the GitHub release. `.github/workflows/browser-sidecar.yml`
keeps branch/manual artifact builds for iteration. Artifacts are retained for
30 days under names such as `gossamer-browser-macos-arm64` and
`gossamer-browser-linux-x86_64`.

Tag pushes are what trigger the release workflow; an existing tag does not
re-run it. Bump the sidecar version and push a fresh `browser-sidecar-v*`
tag after changing the workflow or packaging.

## Rust install

The sidecar is published on crates.io as `gossamer-browser`. A source build
links V8/BoringSSL and needs the native toolchain listed above; `cargo install`
therefore compiles the full engine locally. `cargo-binstall` instead downloads
the prebuilt binary from the matching GitHub release:

```bash
cargo binstall gossamer-browser
# or, with the native toolchain installed:
cargo install gossamer-browser
```

The release assets are named by Rust target triple:

- `gossamer-browser-x86_64-unknown-linux-gnu`
- `gossamer-browser-x86_64-pc-windows-msvc.exe`
- `gossamer-browser-aarch64-apple-darwin`

## PyPI wheel

The sidecar is also published as a platform wheel:

```bash
pip install gossamer-browser
# or download the raw GitHub release binary and verify it:
gossamer-browser-install --dry-run
gossamer-browser-install
```

The wheel installs the `gossamer-browser` console script plus the bundled
native binary. It is the same executable the Rust CLI discovers, so an
activated virtualenv normally puts it on `PATH`; otherwise point
`GOSSAMER_BROWSER_SIDECAR` at the installed script or binary.

Wheel tags are generated for Linux (`manylinux_2_35_x86_64`), Windows
(`win_amd64`), and macOS (`macosx_11_0_arm64`). macOS Intel x86_64 is not
built.

## Protocol

The sidecar reads one JSON object from stdin (or from its first argument) and
writes one compact JSON object to stdout. Diagnostics go to stderr.

Request:

```json
{"url": "https://example.com", "profile": "chrome", "max_iterations": 5}
```

- `url` is required and must be `http` or `https`.
- `profile` accepts `chrome`, `firefox`, `pixel`, `iphone`, or a concrete
  `browser_oxide` preset such as `chrome_148_windows`. Omit it to use the
  platform default.
- `max_iterations` is clamped to `1..=20` (default `5`).

Every response also includes the sidecar's own version. A parent that sees a
missing `sidecar_version` (or one older than `0.2.3`) must reject the
response; this prevents a stale binary on `PATH` from silently using the
pre-SSRF protocol.

Success (`exit 0`):

```json
{"ok": true, "sidecar_version": "0.2.3", "url": "https://example.com/", "title": "Example", "html": "<html>…", "html_chars": 1234, "verdict": "Pass"}
```

Handled failure (`exit 1`):

```json
{"ok": false, "sidecar_version": "0.2.3", "error": "Anti-bot challenge detected (EdgeBlock)", "error_type": "challenge", "verdict": "EdgeBlock"}
```

Invalid request (`exit 2`):

```json
{"ok": false, "sidecar_version": "0.2.3", "error": "invalid request JSON: missing field `url`", "error_type": "InvalidRequest"}
```

Security failure (`exit 1`):

```json
{"ok": false, "sidecar_version": "0.2.3", "error": "browser hardening probe failed: false", "error_type": "SecurityError"}
```

`gossamer-browser --version` (or `-V`) prints the bare version and exits 0;
the installer and handshake use it.

A native abort/panic has no JSON payload; the parent sees the non-zero exit
code and stderr tail.

## Parent integration

The CLI locates the renderer in this order:

1. `GOSSAMER_BROWSER_SIDECAR` (an absolute path, or a bare command name on
   `PATH`)
2. the directory containing the running `gossamer` executable
3. `PATH`

Release assets use Rust target-triple names (see above). Rename a downloaded
macOS/Linux asset to `gossamer-browser` (or point `GOSSAMER_BROWSER_SIDECAR` at
it) so the executable-directory lookup and `PATH` lookup find it. The PyPI
wheel already installs the correctly named executable. macOS binaries are
ad-hoc signed in CI but not notarized; if Gatekeeper quarantines a downloaded
copy, remove the quarantine attribute (`xattr -d com.apple.quarantine
gossamer-browser`) or build it locally.

`gossamer-browser-install` supports `--version`, `--dest`, `--force`, and
`--dry-run`; it defaults to `~/.local/bin` (or `%LOCALAPPDATA%\gossamerin`
on Windows). Set `GOSSAMER_BROWSER_INSTALL_DIR` to change that default.

`gossamer-browser-install` supports `--version`, `--dest`, `--force`, and
`--dry-run`; it defaults to `~/.local/bin` (or `%LOCALAPPDATA%/gossamer/bin`
on Windows). Set `GOSSAMER_BROWSER_INSTALL_DIR` to change that default.

Other controls:

- `GOSSAMER_BROWSER_PROFILE` (default `chrome`)
- `GOSSAMER_BROWSER_TIMEOUT` (seconds, default `45`, floor `5`)

The parent also enforces a `0.2.3` minimum: an old sidecar response without
`sidecar_version` is rejected with upgrade instructions. If no renderer is
found, strict browser modes raise an actionable
`gossamer-browser sidecar is not installed` error and `browser-first` falls
back to the static fetch. Browser escalation policy is still default-off per
ADR-019.

## Security boundary

The parent checks the initial URL with the normal SSRF policy before spawning
the sidecar. The sidecar additionally owns browser egress:

- It starts an authenticated HTTP CONNECT proxy on an ephemeral loopback port
  and makes that proxy the browser's only HTTP/HTTPS path.
- Every target is resolved by the proxy, rejected if **any** DNS answer is
  non-public, and connected by the validated IP. The browser never resolves
  the target host itself, so redirects and DNS rebinding are re-checked for
  every request.
- Blocked ranges include loopback, RFC1918, CGNAT, link-local, cloud metadata,
  multicast, unspecified, documentation, benchmark, IPv4-mapped IPv6, IPv6
  ULA/link-local, NAT64, 6to4, Teredo, and ORCHID.
- Only ports 80 and 443 are allowed. HTTP/3 is disabled explicitly.
- The proxy is fail-closed. An inherited `BROWSER_OXIDE_PROXY` is rejected
  rather than allowed to override the policy or fall back to a direct
  connection.
- Pages cannot use WebSocket, WebTransport, WebRTC, EventSource/SSE, or
  iframes. The current engine's WebSocket and SSE implementations bypass a
  normal HTTP proxy, and iframe realms do not inherit the pre-script guard.
  The sidecar removes these paths before page scripts run, blocks frame
  creation through DOM insertion sinks, and fails closed if the hardening
  probe does not confirm the guard.

Gossamer's research lane does not need live WebSocket applications. A future
engine release with proxy-aware WebSocket support can re-enable that transport
under the same policy.

Automatic browser escalation is still default-off per ADR-019. Explicit
`browser` / `browser-first` use is opt-in. The sidecar does not solve CAPTCHAs,
click consent UI, use real browser profiles, or run headful.

