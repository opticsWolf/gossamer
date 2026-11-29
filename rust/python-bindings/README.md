# Python bindings

This is the **only** Python binding shipped in the `gossamer-web` wheel.

- `src/lib.rs` registers the `_core` module.
- Every module here is marshaling only: argument conversion, PyO3 classes, exception
  mapping, and calls into `../core` (`gossamer-web`).
- No algorithm is implemented here. The source of truth is `rust/core`.
- `Cargo.toml` is intentionally a standalone workspace with its own lockfile so
  building the wheel cannot enable `pyo3/extension-module` for the Rust app, and
  the app build does not need the Python toolchain.

Build/install:

```bash
maturin develop --release   # editable development
maturin build --release     # wheel
```

The maturin manifest is `rust/python-bindings/Cargo.toml`, configured in the
repository-root `pyproject.toml`.

The generated `rust/*-rs` crates are **not** part of this package. They are
development-only oracle shims used by the Python parity suite; they are not
packaged in the wheel. The PyO3 bindings themselves are a supported shipping
surface for `import gossamer`.
