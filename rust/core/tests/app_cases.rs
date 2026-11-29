#[test]
fn recorded_cases() {
    let cases = trycmd::TestCases::new();
    cases
        .register_bin(
            "gossamer",
            std::path::Path::new(env!("CARGO_BIN_EXE_gossamer")),
        )
        .case("../app-cases/*.toml")
        .skip("../app-cases/audit-cargo-empty-lock.toml")
        .skip("../app-cases/cache-prune.toml")
        // OS resolver wording differs on Linux; the replay harness normalizes transport prose.
        .skip("../app-cases/example-001-inspect.toml")
        .skip("../app-cases/cache-clear.toml")
        .skip("../app-cases/skills-install-duplicate-skill.toml")
        // `fetched_at` is wall-clock time; the replay harness normalizes it.
        .skip("../app-cases/extract-local-jats.toml")
        .skip("../app-cases/extract-xlsx-csv.toml")
        .skip("../app-cases/extract-xlsx-json.toml")
        .skip("../app-cases/extract-pdf-pages.toml")
        .skip("../app-cases/extract-store-docx.toml")
        .skip("../app-cases/extract-local-docx.toml")
        .skip("../app-cases/extract-local-pdf.toml")
        .skip("../app-cases/skills-show.toml")
        .skip("../app-cases/verify-bundled-assets-bad-whl.toml")
        .skip("../app-cases/verify-bundled-assets-good-targz.toml")
        .skip("../app-cases/verify-bundled-assets-good-whl.toml")
        .skip("../app-cases/verify-bundled-assets-missing-whl.toml")
        .skip("../app-cases/verify-bundled-assets-mixed-unsupported.toml");
    #[cfg(not(feature = "dev-tools"))]
    cases
        .skip("../app-cases/benchmarks-corpus.toml")
        .skip("../app-cases/benchmarks-default.toml")
        .skip("../app-cases/benchmarks-guard.toml")
        .skip("../app-cases/benchmarks-help.toml")
        .skip("../app-cases/benchmarks-unknown-flag.toml");
}
