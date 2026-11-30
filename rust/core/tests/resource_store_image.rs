//! End-to-end resource-store coverage for the Rust CLI.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "gossamer-cli-resource-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&path);
    path
}

fn gossamer() -> &'static str {
    env!("CARGO_BIN_EXE_gossamer")
}

fn run(args: &[String], allow_private: bool) -> (i32, String, String) {
    let mut command = Command::new(gossamer());
    command.args(args);
    if allow_private {
        command.env("GOSSAMER_ALLOW_PRIVATE", "1");
    }
    let output = command.output().expect("run gossamer");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn parse_stdout(stdout: &str) -> Value {
    serde_json::from_str(stdout.trim()).unwrap_or_else(|error| {
        panic!("stdout is not JSON: {error}\nstdout:\n{stdout}");
    })
}

/// One-shot local HTTP server used by the child process.
fn serve_once(body: Vec<u8>, content_type: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let port = listener.local_addr().expect("test server addr").port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept test request");
        let mut request = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let read = stream.read(&mut buffer).unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream
            .write_all(response.as_bytes())
            .expect("write headers");
        stream.write_all(&body).expect("write body");
        stream.flush().expect("flush response");
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

fn wait_for(handle: thread::JoinHandle<()>) {
    handle.join().expect("join test server");
}

/// Multi-request server for the inspect store path (robots + page + image).
fn serve_http(
    page: Vec<u8>,
    image: Vec<u8>,
    page_type: &'static str,
) -> (String, Arc<AtomicBool>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let port = listener.local_addr().expect("test server addr").port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        while !stop_thread.load(Ordering::Relaxed) {
            let (mut stream, _) = match listener.accept() {
                Ok(value) => value,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                Err(_) => break,
            };
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let request_line = String::from_utf8_lossy(&request);
            let path = request_line
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, content_type, body) = if path == "/logo.png" {
                ("200 OK", "image/png", image.as_slice())
            } else if path == "/robots.txt" {
                ("404 Not Found", "text/plain", b"".as_slice())
            } else {
                ("200 OK", page_type, page.as_slice())
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), stop, handle)
}

fn stop_http(stop: Arc<AtomicBool>, handle: thread::JoinHandle<()>) {
    stop.store(true, Ordering::Relaxed);
    handle.join().expect("join http server");
}

#[test]
fn extract_pdf_writes_embedded_figure() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/image.pdf");
    let out = temp_dir("pdf");
    let cache = temp_dir("pdf-cache");
    let args = vec![
        "extract".to_string(),
        fixture.to_string_lossy().into_owned(),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--include-images".to_string(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, false);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let payload = parse_stdout(&stdout);
    let resources = &payload["stored"]["resources"];
    assert_eq!(resources["embedded"], 1, "{resources}");
    assert_eq!(
        resources["files"],
        serde_json::json!(["image.files/page1_1.png"])
    );
    let image = out.join("image.files/page1_1.png");
    assert!(image.is_file(), "missing {}", image.display());
    let markdown = fs::read_to_string(out.join("image.md")).expect("read markdown");
    assert!(markdown.contains("## Figures"));
    assert!(markdown.contains("./image.files/page1_1.png"));

    // The same invocation must stay idempotent.
    let (code, stdout, stderr) = run(&args, false);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert_eq!(
        parse_stdout(&stdout)["stored"]["resources"]["files"],
        serde_json::json!(["image.files/page1_1.png"])
    );
    let _ = fs::remove_dir_all(out);
    let _ = fs::remove_dir_all(cache);
}

#[test]
fn extract_pdf_without_images_leaves_no_files_directory() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/sample.pdf");
    let out = temp_dir("pdf-no-images");
    let cache = temp_dir("pdf-no-images-cache");
    let args = vec![
        "extract".to_string(),
        fixture.to_string_lossy().into_owned(),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--include-images".to_string(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, false);
    assert_eq!(
        code, 0,
        "stderr: {stderr}
stdout: {stdout}"
    );
    let resources = &parse_stdout(&stdout)["stored"]["resources"];
    assert_eq!(resources["embedded"], 0, "{resources}");
    assert_eq!(resources["files"], serde_json::json!([]));
    assert!(!out.join("sample.files").exists());
    let _ = fs::remove_dir_all(out);
    let _ = fs::remove_dir_all(cache);
}

#[test]
fn extract_non_pdf_with_images_returns_python_error() {
    let dir = temp_dir("non-pdf");
    fs::create_dir_all(&dir).expect("create temp");
    let source = dir.join("notes.txt");
    fs::write(&source, "hello").expect("write source");
    let out = dir.join("out");
    let cache = dir.join("cache");
    let args = vec![
        "extract".to_string(),
        source.to_string_lossy().into_owned(),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--include-images".to_string(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, false);
    assert_eq!(code, 0, "stderr: {stderr}");
    let payload = parse_stdout(&stdout);
    let error = payload["error"].as_str().unwrap_or("");
    assert!(error.contains("only supported for PDF"), "{error}");
    assert!(error.contains(".txt"), "{error}");
    assert!(!out.join("notes.files").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn extract_markdown_downloads_and_rewrites_image_refs() {
    let png = b"\x89PNG\r\n\x1a\nGOSSAMER".to_vec();
    let (base, handle) = serve_once(png, "image/png");
    let dir = temp_dir("markdown");
    fs::create_dir_all(&dir).expect("create temp");
    let source = dir.join("notes.md");
    fs::write(&source, format!("# Notes\n\n![logo]({base}/logo.png)\n")).expect("write markdown");
    let out = dir.join("out");
    let cache = dir.join("cache");
    let args = vec![
        "extract".to_string(),
        source.to_string_lossy().into_owned(),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, true);
    wait_for(handle);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let payload = parse_stdout(&stdout);
    let resources = &payload["stored"]["resources"];
    assert_eq!(resources["referenced"], 1, "{resources}");
    assert_eq!(
        resources["files"],
        serde_json::json!(["notes.files/logo.png"])
    );
    assert!(out.join("notes.files/logo.png").is_file());
    let markdown = fs::read_to_string(out.join("notes.md")).expect("read markdown");
    assert!(markdown.contains("./notes.files/logo.png"), "{markdown}");
    assert!(!markdown.contains(&base), "{markdown}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn extract_without_image_refs_leaves_no_files_directory() {
    let dir = temp_dir("no-refs");
    fs::create_dir_all(&dir).expect("create temp");
    let source = dir.join("notes.md");
    fs::write(&source, "# Notes\n\nNo images.\n").expect("write markdown");
    let out = dir.join("out");
    let cache = dir.join("cache");
    let args = vec![
        "extract".to_string(),
        source.to_string_lossy().into_owned(),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, false);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let payload = parse_stdout(&stdout);
    assert_eq!(payload["stored"]["resources"]["referenced"], 0);
    assert!(!out.join("notes.files").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn extract_extensionless_pdf_url_uses_content_type_and_cache_store() {
    let pdf = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/image.pdf"))
        .expect("read PDF fixture");
    let (base, stop, server) = serve_http(pdf, Vec::new(), "application/pdf");
    let dir = temp_dir("pdf-url");
    let out = dir.join("out");
    let cache = dir.join("cache");
    let args = vec![
        "extract".to_string(),
        format!("{base}/pdf/1707.06376v1"),
        "--store".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--include-images".to_string(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    for _ in 0..2 {
        let (code, stdout, stderr) = run(&args, true);
        assert_eq!(
            code, 0,
            "stderr: {stderr}
stdout: {stdout}"
        );
        let payload = parse_stdout(&stdout);
        let resources = &payload["stored"]["resources"];
        assert_eq!(resources["embedded"], 1, "{payload}");
        assert_eq!(
            resources["files"],
            serde_json::json!(["1707.06376v1.files/page1_1.png"])
        );
        assert!(out.join("1707.06376v1.pdf").is_file());
        assert!(out.join("1707.06376v1.files/page1_1.png").is_file());
    }
    stop_http(stop, server);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn inspect_html_store_writes_markdown_and_images() {
    let page = b"<!doctype html><html><body><h1>Store</h1><p>![logo](/logo.png)</p></body></html>"
        .to_vec();
    let png = b"\x89PNG\r\n\x1a\nSTORE".to_vec();
    let (base, stop, server) = serve_http(page, png, "text/html; charset=utf-8");
    let dir = temp_dir("html");
    let out = dir.join("out");
    let cache = dir.join("cache");
    let args = vec![
        "inspect".to_string(),
        format!("{base}/article"),
        "--use-smart".to_string(),
        "static".to_string(),
        "--store-dir".to_string(),
        out.to_string_lossy().into_owned(),
        "--cache-dir".to_string(),
        cache.to_string_lossy().into_owned(),
    ];
    let (code, stdout, stderr) = run(&args, true);
    stop_http(stop, server);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let payload = parse_stdout(&stdout);
    assert_eq!(payload["stored"], true, "{payload}");
    assert_eq!(payload["resources"]["referenced"], 1, "{payload}");
    assert!(out.join("article.md").is_file());
    assert!(out.join("article.files/logo.png").is_file());
    let markdown = fs::read_to_string(out.join("article.md")).expect("read markdown");
    assert!(markdown.contains("./article.files/logo.png"), "{markdown}");
    let _ = fs::remove_dir_all(dir);
}
