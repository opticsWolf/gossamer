# Port map: gossamer

5 of 6 units have a Rust port; no original changed since it was recorded.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `benchmarks.py` | `rust/core/src/frontend/units/benchmarks_port.rs` | `arrow`, `bench_rust_fetch`, `bench_meta_oxide`, `bench_token_budget`, `bench_batch_fetch`, `bench_structured_parser`, `load_guard_corpus`, `bench_guard`, `bench_guard_corpus` | `timed`, `main` | 4 | 4/4 | unchanged |
| `gossamer/skills/` | `rust/core/src/frontend/units/skills_port.rs` | `skill_names`, `skill_text`, `skill_description`, `default_destinations`, `install` | `iter_skills`, `SkillNotFound`, `InstallResult` | 662 | 662/662 | unchanged |
| `gossamer/text_links.py` | `rust/text-links-rs` | `extract_links` | - | 211 | 211/211 | unchanged |
| `scripts/audit_cargo.py` | `rust/core/src/frontend/units/audit_cargo_port.rs` | `load_registry_packages` | `main` | 216 | 216/216 | unchanged |
| `scripts/verify_bundled_assets.py` | `rust/core/src/frontend/units/verify_bundled_assets_port.rs` | `check` | `main` | 10 | 10/10 | unchanged |

## Whole app

| Glue | Runs |
| --- | --- |
| `rust/core/src/frontend/units/audit_cargo.rs` | Rust only |
| `rust/core/src/frontend/units/batch.rs` | Rust only |
| `rust/core/src/frontend/units/benchmarks.rs` | Rust only |
| `rust/core/src/frontend/units/cache.rs` | Rust only |
| `rust/core/src/frontend/units/categories.rs` | Rust only |
| `rust/core/src/frontend/units/check.rs` | Rust only |
| `rust/core/src/frontend/units/cite.rs` | Rust only |
| `rust/core/src/frontend/units/cli.rs` | Rust only |
| `rust/core/src/frontend/units/crawl.rs` | Rust only |
| `rust/core/src/frontend/units/discover.rs` | Rust only |
| `rust/core/src/frontend/units/download.rs` | Rust only |
| `rust/core/src/frontend/units/extract.rs` | Rust only |
| `rust/core/src/frontend/units/inspect.rs` | Rust only |
| `rust/core/src/frontend/units/locate_pdf.rs` | Rust only |
| `rust/core/src/frontend/units/research.rs` | Rust only |
| `rust/core/src/frontend/units/search.rs` | Rust only |
| `rust/core/src/frontend/units/skills.rs` | Rust only |
| `rust/core/src/frontend/units/verify_bundled_assets.rs` | Rust only |

## Not ported yet

In the order `analyze` suggests.

| Unit | Lines | Exports | Readiness |
| --- | ---: | ---: | ---: |
| `rust/` | 24 | 0 | 84 |

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
