# gossamer-web

The pure Rust core, library, and CLI for
[gossamer](https://github.com/opticsWolf/gossamer), a web-research and
document-extraction toolkit.

The crates.io package is named `gossamer-web` because the `gossamer` package
name is already taken. The library crate and installed binaries are still
called `gossamer` and `gossamer-mcp`.

## Install

```bash
cargo install gossamer-web
```

This installs:

- `gossamer` — the command-line front door
- `gossamer-mcp` — the stdio MCP server

The optional `dev-tools` feature adds the repository-only `benchmarks`,
`audit-cargo`, and `verify-bundled-assets` harness commands:

```bash
cargo install gossamer-web --features dev-tools
```

Browser rendering is provided by the separate optional
[`gossamer-browser`](https://github.com/opticsWolf/gossamer/tree/dev_rustify/rust/browser-sidecar)
sidecar. The core library and default CLI do not link a browser engine and
fall back to static fetching.

## Library

```rust
let url = gossamer::urls::normalize_url("example.com");
```

The library has no Python or PyO3 dependency. The Python wheel is a thin
binding over this crate.
