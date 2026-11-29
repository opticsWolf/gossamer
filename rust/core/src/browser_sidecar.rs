//! Parent-side client for the optional `gossamer-browser` sidecar.
//!
//! The sidecar embeds `browser_oxide`; the CLI never links that crate. A
//! missing sidecar degrades to the existing static path, while a native
//! browser abort only kills the child process.
//!
//! The caller validates the initial URL (the CLI does this through
//! `RuntimeState::prepare_url`). The sidecar owns subresource egress with its
//! SSRF-safe CONNECT proxy (ADR-024); browser escalation remains opt-in until
//! that policy is covered by live integration tests.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const SIDECAR_NAME: &str = "gossamer-browser";
const MIN_SIDECAR_VERSION: &str = "0.2.3";
const DEFAULT_TIMEOUT_SECONDS: f64 = 45.0;
const MIN_TIMEOUT_SECONDS: f64 = 5.0;

/// Successful render returned by the sidecar.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    /// HTML after JavaScript execution.
    pub html: String,
    /// Final URL reported by the browser (falls back to the request URL).
    pub url: String,
}

/// Sidecar failure. The message distinguishes an unavailable optional
/// binary from a real render/crash failure so callers can preserve the
/// legacy "sidecar is not installed" contract.
#[derive(Debug, Clone)]
pub struct SidecarError {
    pub message: String,
}

impl SidecarError {
    fn missing() -> Self {
        Self {
            message: "gossamer-browser sidecar is not installed; install it with `pip install gossamer-browser` (or the gossamer-web[browser] extra), `gossamer-browser-install`, or `cargo binstall gossamer-browser`, or use use_smart='static'".to_string(),
        }
    }

    fn render(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SidecarError {}

fn executable_names() -> Vec<String> {
    #[cfg(windows)]
    {
        vec![format!("{SIDECAR_NAME}.exe"), SIDECAR_NAME.to_string()]
    }
    #[cfg(not(windows))]
    {
        vec![SIDECAR_NAME.to_string()]
    }
}

fn existing_path(path: &Path) -> Option<PathBuf> {
    path.is_file().then(|| path.to_path_buf())
}

fn find_in_path() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        for name in executable_names() {
            if let Some(found) = existing_path(&dir.join(name)) {
                return Some(found);
            }
        }
    }
    None
}

fn find_named_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        if let Some(found) = existing_path(&dir.join(name)) {
            return Some(found);
        }
        #[cfg(windows)]
        if !name.to_ascii_lowercase().ends_with(".exe")
            && let Some(found) = existing_path(&dir.join(format!("{name}.exe")))
        {
            return Some(found);
        }
    }
    None
}

/// Locate the sidecar, honoring `GOSSAMER_BROWSER_SIDECAR`.
///
/// Search order: explicit env path, the directory containing the running
/// executable, then `PATH`. A bare command name in the env var is passed to
/// the OS as-is so users can point at a command on `PATH`.
pub fn sidecar_path() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("GOSSAMER_BROWSER_SIDECAR") {
        let value = raw.to_string_lossy();
        if !value.trim().is_empty() {
            let path = PathBuf::from(value.as_ref());
            if path.is_file() {
                return Some(path);
            }
            if path.components().count() == 1 {
                return find_named_in_path(value.trim());
            }
            return None;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in executable_names() {
            if let Some(found) = existing_path(&dir.join(name)) {
                return Some(found);
            }
        }
    }
    find_in_path()
}

fn configured_timeout() -> Duration {
    let raw = std::env::var("GOSSAMER_BROWSER_TIMEOUT").ok();
    let seconds = raw
        .as_deref()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(DEFAULT_TIMEOUT_SECONDS)
        .max(MIN_TIMEOUT_SECONDS);
    Duration::from_secs_f64(seconds)
}

fn configured_profile() -> String {
    std::env::var("GOSSAMER_BROWSER_PROFILE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "chrome".to_string())
}

fn read_stream<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        let _ = reader.read_to_string(&mut text);
        text
    })
}

fn stderr_tail(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !line.starts_with("note: run with `RUST_BACKTRACE"))
        .collect();
    lines
        .last()
        .map(|line| (*line).to_string())
        .unwrap_or_default()
}

fn parse_status(stdout: &str) -> Option<Value> {
    for line in stdout.lines().rev() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(line)
            && value.is_object()
        {
            return Some(value);
        }
    }
    None
}

fn wait_with_timeout(
    mut child: Child,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "gossamer-browser render timed out after {}s",
                    timeout.as_secs_f64()
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => return Err(format!("could not wait for browser sidecar: {error}")),
        }
    }
}

fn version_tuple(value: &str) -> Option<(u64, u64, u64)> {
    let core = value.split(['-', '+']).next().unwrap_or(value);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn ensure_sidecar_version(payload: &Value) -> Result<(), SidecarError> {
    let Some(version) = payload.get("sidecar_version").and_then(Value::as_str) else {
        return Err(SidecarError::render(format!(
            "gossamer-browser is too old; upgrade to >={MIN_SIDECAR_VERSION} (pip install -U gossamer-browser or cargo binstall gossamer-browser)"
        )));
    };
    let Some(found) = version_tuple(version) else {
        return Err(SidecarError::render(format!(
            "gossamer-browser reported an invalid version {version:?}; upgrade to >={MIN_SIDECAR_VERSION}"
        )));
    };
    let Some(required) = version_tuple(MIN_SIDECAR_VERSION) else {
        return Err(SidecarError::render(
            "invalid built-in sidecar version requirement",
        ));
    };
    if found < required {
        return Err(SidecarError::render(format!(
            "gossamer-browser {version} is too old; upgrade to >={MIN_SIDECAR_VERSION} (pip install -U gossamer-browser or cargo binstall gossamer-browser)"
        )));
    }
    Ok(())
}

/// Render `url` through the sidecar with the default iteration budget.
///
/// # Errors
///
/// Returns [`SidecarError`] with `missing = true` when no sidecar is found,
/// or a render/crash/timeout message otherwise.
pub fn render(url: &str) -> Result<RenderedPage, SidecarError> {
    render_with_max_iterations(url, 5)
}

/// Render `url` through the sidecar with an explicit iteration budget.
///
/// # Errors
///
/// Returns [`SidecarError`] with `missing = true` when no sidecar is found,
/// or a render/crash/timeout message otherwise.
pub fn render_with_max_iterations(
    url: &str,
    max_iterations: u32,
) -> Result<RenderedPage, SidecarError> {
    let Some(binary) = sidecar_path() else {
        return Err(SidecarError::missing());
    };
    let request = serde_json::json!({
        "url": url,
        "profile": configured_profile(),
        "max_iterations": max_iterations,
    });
    let mut command = Command::new(&binary);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| SidecarError::missing())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(request.to_string().as_bytes());
    }
    let stdout = child
        .stdout
        .take()
        .map(read_stream)
        .ok_or_else(|| SidecarError::render("browser sidecar stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .map(read_stream)
        .ok_or_else(|| SidecarError::render("browser sidecar stderr unavailable"))?;

    let timeout = configured_timeout();
    let status = match wait_with_timeout(child, timeout) {
        Ok(status) => status,
        Err(message) => {
            let _ = stdout.join();
            let stderr_text = stderr.join().unwrap_or_default();
            let tail = stderr_tail(&stderr_text);
            return Err(SidecarError::render(if tail.is_empty() {
                message
            } else {
                format!("{message}: {tail}")
            }));
        }
    };
    let stdout_text = stdout.join().unwrap_or_default();
    let stderr_text = stderr.join().unwrap_or_default();
    let payload = parse_status(&stdout_text);
    if let Some(payload) = payload {
        ensure_sidecar_version(&payload)?;
        let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(false);
        if !ok {
            let message = payload
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("gossamer-browser render failed");
            return Err(SidecarError::render(message));
        }
        let html = payload
            .get("html")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if html.is_empty() {
            return Err(SidecarError::render(format!(
                "gossamer-browser returned no HTML for {url}"
            )));
        }
        return Ok(RenderedPage {
            html,
            url: payload
                .get("url")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or(url)
                .to_string(),
        });
    }
    if !status.success() {
        let tail = stderr_tail(&stderr_text);
        let detail = if tail.is_empty() {
            String::new()
        } else {
            format!(": {tail}")
        };
        return Err(SidecarError::render(format!(
            "gossamer-browser worker crashed for {url} (exit {}){}",
            status.code().unwrap_or(-1),
            detail
        )));
    }
    let tail = stderr_tail(&stderr_text);
    Err(SidecarError::render(if tail.is_empty() {
        format!("gossamer-browser worker returned no status for {url}")
    } else {
        format!("gossamer-browser worker returned no status for {url}: {tail}")
    }))
}

#[cfg(test)]
mod tests {
    use super::{ensure_sidecar_version, parse_status, stderr_tail, version_tuple};

    #[test]
    fn parses_the_last_json_status_line() {
        let stdout = "noise\n{\"ok\":true,\"html\":\"<p>x</p>\"}\n";
        let value = parse_status(stdout).expect("status");
        assert_eq!(value["ok"], true);
        assert_eq!(value["html"], "<p>x</p>");
    }

    #[test]
    fn ignores_non_object_json_lines() {
        assert!(parse_status("[1,2]\nnot json\n").is_none());
    }

    #[test]
    fn keeps_the_last_useful_stderr_line() {
        let stderr = "note: run with `RUST_BACKTRACE=1`\nmemory allocation failed\n";
        assert_eq!(stderr_tail(stderr), "memory allocation failed");
    }
    #[test]
    fn parses_numeric_versions() {
        assert_eq!(version_tuple("0.2.2"), Some((0, 2, 2)));
        assert_eq!(version_tuple("1.2"), Some((1, 2, 0)));
        assert_eq!(version_tuple("0.2.2-beta.1"), Some((0, 2, 2)));
        assert_eq!(version_tuple("not-a-version"), None);
    }

    #[test]
    fn requires_the_hardened_sidecar_protocol() {
        let old = serde_json::json!({"ok": true, "html": "x"});
        assert!(ensure_sidecar_version(&old).is_err());

        let too_old = serde_json::json!({"ok": true, "sidecar_version": "0.2.1"});
        assert!(ensure_sidecar_version(&too_old).is_err());

        let current = serde_json::json!({"ok": true, "sidecar_version": "0.2.3"});
        assert!(ensure_sidecar_version(&current).is_ok());

        let newer = serde_json::json!({"ok": true, "sidecar_version": "0.3.0"});
        assert!(ensure_sidecar_version(&newer).is_ok());
    }
}
