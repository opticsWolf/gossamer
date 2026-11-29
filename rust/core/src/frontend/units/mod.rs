//! CLI command dispatch and the shared unsupported-shape exit.

use std::process::ExitCode;

use gossamer::cli_args::Parsed;

#[cfg(feature = "dev-tools")]
mod audit_cargo;
#[cfg(feature = "dev-tools")]
mod audit_cargo_port;
mod batch;
#[cfg(feature = "dev-tools")]
mod benchmarks;
#[cfg(feature = "dev-tools")]
mod benchmarks_port;
mod cache;
mod categories;
mod check;
mod cite;
pub mod cli;
mod crawl;
mod discover;
mod download;
mod extract;
mod guard;
mod inspect;
mod locate_pdf;
mod port_error;
mod research;
mod search;
pub mod settings;
mod skills;
mod skills_port;
#[cfg(feature = "dev-tools")]
mod verify_bundled_assets;
#[cfg(feature = "dev-tools")]
mod verify_bundled_assets_port;

/// Error for a command shape the frozen contract does not implement.
pub fn unsupported() -> ExitCode {
    pyeprintln!("gossamer: error: unsupported command shape");
    ExitCode::from(1)
}

/// Dispatch one parsed invocation.
pub fn dispatch(parsed: &Parsed) -> Option<ExitCode> {
    match parsed.command.as_str() {
        "gossamer" => Some(cli::emit("root-help")),
        "research" => Some(research::run(parsed)),
        "download" => Some(download::run(parsed)),
        "locate-pdf" => Some(locate_pdf::run(parsed)),
        "extract" => Some(extract::run(parsed)),
        "check" => Some(check::run(parsed)),
        "discover" => Some(discover::run(parsed)),
        "crawl" => Some(crawl::run(parsed)),
        "cite" => Some(cite::run(parsed)),
        "search" => Some(search::run(parsed)),
        "categories" => Some(categories::run(parsed)),
        "inspect" => Some(inspect::run(parsed)),
        "batch" => Some(batch::run(parsed)),
        "cache" => Some(cache::run(parsed)),
        "skills" => Some(skills::run(parsed)),
        _ => None,
    }
}

/// Dispatch one of the Rust-only harness commands with raw argv.
pub fn dispatch_extra(command: &str, argv: &[String]) -> Option<ExitCode> {
    #[cfg(feature = "dev-tools")]
    {
        match command {
            "benchmarks" => Some(benchmarks::run(argv)),
            "audit-cargo" => Some(audit_cargo::run(argv)),
            "verify-bundled-assets" => Some(verify_bundled_assets::run(argv)),
            _ => None,
        }
    }
    #[cfg(not(feature = "dev-tools"))]
    {
        let _ = (command, argv);
        None
    }
}

/// True when argv names a Rust-only harness command.
pub fn is_extra_command(name: &str) -> bool {
    #[cfg(feature = "dev-tools")]
    {
        matches!(name, "benchmarks" | "audit-cargo" | "verify-bundled-assets")
    }
    #[cfg(not(feature = "dev-tools"))]
    {
        let _ = name;
        false
    }
}
