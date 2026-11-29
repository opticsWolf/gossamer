# Publishing the Rust crate

The Rust side ships as one primary crate, `gossamer-web`, because the
`gossamer` package name is already taken on crates.io. The package contains:

- the `gossamer` library;
- the `gossamer` CLI binary;
- the `gossamer-mcp` binary;
- the embedded, MIT/Apache-2.0 `meta_oxide` fork used by the pure core;
- the bundled skill text and deterministic fixtures needed by its tests.

The optional `gossamer-browser` sidecar is a separate crate under
`rust/browser-sidecar` and is not linked into this package. It has its own
`Cargo.lock` because its BoringSSL/V8/Skia build needs additional native
toolchains.

## Feature set

`gossamer-web` defaults to the user-facing library, CLI, MCP server, and skills
command. Repository-only harness commands are behind `dev-tools`:

```bash
cargo install gossamer-web
cargo install gossamer-web --features dev-tools
```

`dev-tools` enables `benchmarks`, `audit-cargo`, and
`verify-bundled-assets`. Those commands are not needed to use gossamer.

## Before publishing

```bash
cd rust
cargo fmt --all -- --check
cargo test -p gossamer-web --features dev-tools
cargo clippy -p gossamer-web --all-targets --all-features -- -D warnings
cargo package -p gossamer-web --allow-dirty   # verifies the tarball builds
```

Then publish from the workspace root:

```bash
cargo publish -p gossamer-web
```

The package has no path-only dependencies. `meta_oxide` is embedded at
`rust/core/src/meta_oxide/`; the original vendored standalone copy was removed
when the module was folded into the package. Its attribution and licenses are
in `rust/core/src/meta_oxide/NOTICE`, `LICENSE-MIT`, and `LICENSE-APACHE`.

## Installed commands

After `cargo install gossamer-web`:

```bash
gossamer --help
gossamer-mcp
```

`cargo install` cannot download a prebuilt sidecar. For browser rendering,
build/install `gossamer-browser` separately from `rust/browser-sidecar` or use
the platform wheel/release artifact described in the sidecar README. The main
crate always degrades to the static fetch path when no sidecar is present.
