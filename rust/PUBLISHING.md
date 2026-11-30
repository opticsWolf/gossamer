# Publishing the Rust crate

The Rust side ships as one primary crate, `gossamer-web`, because the
`gossamer` package name is already taken on crates.io. The package contains:

- the `gossamer` library;
- the `gossamer` CLI binary;
- the `gossamer-mcp` binary;
- the embedded, MIT/Apache-2.0 `meta_oxide` fork used by the pure core;
- the bundled skill text and deterministic fixtures needed by its tests.

The PyPI wheel `gossamer-web` is a hybrid artifact: it contains the PyO3
`gossamer._core` extension plus the compiled `gossamer` and `gossamer-mcp`
binaries under `gossamer/_bin/`. The release workflow builds those binaries
before maturin packages the wheel, then installs the wheel in a clean venv
and exercises the Python API, CLI, and MCP server. The sdist is attached to
the GitHub release but is intentionally **not** published to PyPI: it cannot
carry platform-specific binaries, so its console scripts would have nothing
to launch.

The optional `gossamer-browser` sidecar is a separate crate under
`rust/browser-sidecar` and is not linked into this package. It has its own
`Cargo.lock` because its BoringSSL/V8/Skia build needs additional native
toolchains. The sidecar is also published on crates.io as
`gossamer-browser`; its `cargo-binstall` metadata points at the prebuilt
target-triple assets on the GitHub release.

## Feature set

`gossamer-web` defaults to the user-facing library, CLI, MCP server, and skills
command. Repository-only harness commands are behind `dev-tools`:

```bash
cargo install gossamer-web
cargo install gossamer-web --features dev-tools
```

`dev-tools` enables `benchmarks`, `audit-cargo`, and
`verify-bundled-assets`. Those commands are not needed to use gossamer.

## Dependency audit

CI audits both lock files against OSV and fails on any advisory that is not
explicitly allowlisted:

```bash
python scripts/audit_cargo.py rust/python-bindings/Cargo.lock
python scripts/audit_cargo.py rust/Cargo.lock
```

`scripts/audit_allowlist.json` records the package, advisory IDs, reason, and
a review expiry for each accepted transitive advisory. The script exits `2`
when the allowlist has expired, so the list cannot silently rot. Re-run both
commands before a release; remove entries as dependencies are upgraded.

## Before publishing

```bash
cd rust
cargo fmt --all -- --check
cargo test -p gossamer-web --features dev-tools
cargo clippy -p gossamer-web --all-targets --all-features -- -D warnings
cargo package -p gossamer-web --allow-dirty   # verifies the tarball builds
cargo publish --dry-run -p gossamer-web --allow-dirty
```

Then publish from the workspace root:

```bash
cargo publish -p gossamer-web
```

For the Python wheel, stage the release binaries first (the release workflow
does this automatically):

```bash
cd rust
cargo build --release --locked -p gossamer-web --bin gossamer --bin gossamer-mcp
mkdir -p ../gossamer/_bin
cp target/release/gossamer ../gossamer/_bin/
cp target/release/gossamer-mcp ../gossamer/_bin/
cd ..
maturin build --release --out dist
python -m venv /tmp/gossamer-accept
/tmp/gossamer-accept/bin/pip install dist/*.whl
/tmp/gossamer-accept/bin/gossamer --help
```

The package has no path-only dependencies. `meta_oxide` is embedded at
`rust/core/src/meta_oxide/`; the original vendored standalone copy was removed
when the module was folded into the package. Its attribution and licenses are
in `rust/core/src/meta_oxide/NOTICE`, `LICENSE-MIT`, and `LICENSE-APACHE`.

## Installed commands

After `pip install gossamer-web`:

```bash
gossamer --help
gossamer-mcp
python -c "import gossamer; print(gossamer.__version__)"
```

After `cargo install gossamer-web`, the same CLI/MCP commands are available
without the Python package:

```bash
gossamer --help
gossamer-mcp
```

For browser rendering, install the separate `gossamer-browser` sidecar with
`cargo binstall` (prebuilt target-triple asset), `cargo install` (source
build), or the platform wheel/release artifact described in the sidecar
README. The main crate always degrades to the static fetch path when no
sidecar is present.


## Browser sidecar release

The combined **Release** workflow (`.github/workflows/release.yml`) also
publishes the optional `gossamer-browser` sidecar wheel on
`browser-sidecar-v*` tags:

```bash
git tag browser-sidecar-v0.2.3
git push origin browser-sidecar-v0.2.3
```

The tag must equal `rust/browser-sidecar/Cargo.toml`. This release is also the
minimum accepted by `gossamer-web` 0.14.0's Python extra and by the Rust
parent handshake, so publish it before the 0.14.0 wheel. The workflow builds
Linux x86_64, Windows x86_64, and macOS arm64, then publishes the wheels to
PyPI and attaches both wheels and raw binaries to the GitHub release. Raw
assets use Rust target-triple names (`gossamer-browser-x86_64-unknown-linux-gnu`,
`gossamer-browser-x86_64-pc-windows-msvc.exe`, and
`gossamer-browser-aarch64-apple-darwin`) so `cargo-binstall` can find them.
The separate `.github/workflows/browser-sidecar.yml` workflow only keeps
branch/manual artifact builds.

PyPI trusted publishing must be configured for the `gossamer-browser` project
with workflow name `Release` (and environment `pypi` if that is configured on
the project). If trusted publishing is unavailable, the workflow falls back to
`PYPI_API_TOKEN`.

The wheel installs a `gossamer-browser` console script wrapping the bundled
native executable. The Rust CLI and Python client look for that name on
`PATH` or next to the running executable. Verify the protocol before
publishing the parent:

```bash
gossamer-browser --version                 # 0.2.3
printf '%s' '{"url":"https://example.com"}' | gossamer-browser | head -c 200
# response includes "sidecar_version":"0.2.3"
```

Tag pushes are what trigger the release workflow; an existing tag does not
re-run it. Bump the sidecar version and push a fresh `browser-sidecar-v*`
tag after changing the workflow or packaging.

The source crate is published separately because crates.io publication cannot
be undone:

```bash
cd rust/browser-sidecar
cargo publish --locked
```

Or run the `Publish crate` workflow with `package: gossamer-browser`, which
installs the native browser toolchain before `cargo publish` verifies the
crate. The release workflow deliberately does not publish the crate: a failed
crates.io verification must not block the wheel/GitHub assets.
