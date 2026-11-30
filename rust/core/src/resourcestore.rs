//! Deterministic resource-store helpers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::fetch::{FetchedBinary, fetch_public_binary};
use crate::{cacheutils::resource_safe_name, urlparts::join_url};

const DEFAULT_TIMEOUT_SECONDS: f64 = 30.0;
const DEFAULT_MAX_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_MAX_IMAGES: usize = 200;
const DEFAULT_MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

const DOC_TEXT_SUFFIXES: &[&str] = &[
    ".pdf", ".docx", ".xlsx", ".pptx", ".doc", ".xls", ".ppt", ".xlsb", ".csv", ".txt", ".md",
    ".json", ".xml", ".rss", ".atom",
];

/// Canonical image suffix from magic bytes, or `None` when unknown.
pub fn detect_ext_from_magic(data: &[u8]) -> Option<&'static str> {
    const MAGIC: [(&[u8], &str); 5] = [
        (b"\x89PNG\r\n\x1a\n", "png"),
        (b"\xff\xd8\xff", "jpg"),
        (b"GIF87a", "gif"),
        (b"GIF89a", "gif"),
        (b"BM", "bmp"),
    ];
    for (magic, ext) in MAGIC {
        if data.starts_with(magic) {
            return Some(ext);
        }
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

/// Filename decision for one downloaded resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredResource {
    /// Canonical on-disk filename.
    pub filename: String,
    /// First 12 hex digits of the SHA-256 digest.
    pub digest: String,
}

fn canonical_image_ext(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "svg" => "svg",
        "tiff" | "tif" => "tiff",
        _ => return None,
    })
}

/// Plans the filename for one fetched image without touching the filesystem.
///
/// Returns `None` for non-image URLs, private URLs, empty/oversized bodies, and
/// unknown image formats, matching `ResourceStore._store_url`.
pub fn store_url_decision(
    url: &str,
    content_type: &str,
    data: &[u8],
    max_bytes: usize,
    seen_filenames: &[String],
) -> Option<StoredResource> {
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ftp://")) {
        return None;
    }
    let allow_private = crate::ssrf::env_allow_private();
    if !allow_private && crate::ssrf::check_url(url, false, None).is_err() {
        return None;
    }
    if data.is_empty() || data.len() > max_bytes {
        return None;
    }
    let detected = crate::cacheutils::resource_ext_from_content_type(content_type)
        .or_else(|| detect_ext_from_magic(data).map(str::to_string))?;
    let ext = canonical_image_ext(&detected)?;
    let digest = crate::miscutils::sha256_bytes(data)[..12].to_string();
    let base = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let stem = base.rfind('.').map(|index| &base[..index]).unwrap_or(base);
    let stem = if stem.is_empty() { "image" } else { stem };
    let mut candidate = resource_safe_name(stem, ext);
    let mut n = 1usize;
    while seen_filenames.iter().any(|name| name == &candidate) {
        candidate = format!("{stem}-{n}-{digest}.{ext}");
        n += 1;
    }
    Some(StoredResource {
        filename: candidate,
        digest,
    })
}

/// Markdown inline image matcher, mirroring the Python regex exactly.
static MD_IMG_ANY_RE: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r#"!\[([^\]]*)\]\(\s*([^)\s"']+)(?:\s+"([^"]*)")?\s*\)"#;
    Regex::new(pattern).unwrap_or_else(|e| panic!("invalid image regex {pattern:?}: {e}"))
});

/// Extract image references with their resolved URLs.
pub fn image_refs(markdown: &str, base_url: &str) -> Vec<Value> {
    MD_IMG_ANY_RE.captures_iter(markdown).map(|caps| {
        let target = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let valid = !(target.starts_with("./") || target.starts_with('#'))
            && !["mailto:", "tel:", "data:", "javascript:"].iter().any(|p| target.starts_with(p));
        let resolved = if !valid {
            Value::Null
        } else if ["http://", "https://", "ftp://"].iter().any(|p| target.starts_with(p)) {
            Value::String(target.to_string())
        } else {
            Value::String(join_url(base_url, target))
        };
        serde_json::json!({
            "whole": caps.get(0).map(|m| m.as_str()).unwrap_or(""),
            "alt": caps.get(1).map(|m| m.as_str()).unwrap_or(""),
            "target": target,
            "title": caps.get(3).map(|m| Value::String(m.as_str().to_string())).unwrap_or(Value::Null),
            "resolved": resolved,
            "resolvable": !resolved.is_null(),
        })
    }).collect()
}

/// Rewrite image references using caller-supplied local filenames.
pub fn rewrite_image_refs(refs: &Value, markdown: &str, stem: &str, resolutions: &Value) -> Value {
    let mut rewritten = markdown.to_string();
    let mut skipped: Vec<Value> = Vec::new();
    let mut count = 0usize;
    let mut files: Vec<String> = Vec::new();
    let Some(refs) = refs.as_array() else {
        return serde_json::json!({"markdown": "", "referenced": 0, "files": [], "skipped": []});
    };
    for reference in refs {
        let whole = reference.get("whole").and_then(Value::as_str).unwrap_or("");
        let resolved = reference.get("resolved").cloned().unwrap_or(Value::Null);
        if resolved.is_null() {
            continue;
        }
        let Some(url) = resolved.as_str() else {
            continue;
        };
        let local = resolutions.get(url).cloned().unwrap_or(Value::Null);
        let Some(name) = local.as_str() else {
            skipped.push(serde_json::json!({"url": url, "reason": "skipped"}));
            continue;
        };
        let rel = format!("./{stem}.files/{name}");
        let alt = reference.get("alt").and_then(Value::as_str).unwrap_or("");
        let replacement = match reference.get("title").and_then(Value::as_str) {
            Some(title) if !title.is_empty() => format!("![{alt}]({rel} \"{title}\")"),
            _ => format!("![{alt}]({rel})"),
        };
        if let Some(position) = rewritten.find(whole) {
            rewritten.replace_range(position..position + whole.len(), &replacement);
        }
        count += 1;
        let file = format!("{stem}.files/{name}");
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files.sort();
    serde_json::json!({
        "markdown": rewritten,
        "referenced": count,
        "files": files,
        "skipped": skipped,
    })
}

/// Plan the embedded-figure manifest without touching the filesystem.
pub fn embedded_figures(markdown: &str, stem: &str, images: &[Value]) -> Value {
    let mut injected: Vec<(usize, String)> = Vec::new();
    let mut written: Vec<String> = Vec::new();
    for (index, image) in images.iter().enumerate() {
        let Some(object) = image.as_object() else {
            continue;
        };
        let Some(data) = object.get("data") else {
            continue;
        };
        let bytes = data
            .as_array()
            .or_else(|| data.get("$bytes").and_then(Value::as_array));
        let Some(bytes) = bytes else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let raw: Vec<u8> = bytes
            .iter()
            .filter_map(Value::as_u64)
            .map(|b| b.min(255) as u8)
            .collect();
        let detected = detect_ext_from_magic(&raw).unwrap_or("img").to_string();
        let declared = object
            .get("ext")
            .and_then(Value::as_str)
            .unwrap_or(&detected);
        let ext = match declared.strip_prefix('.').unwrap_or(declared) {
            "jpeg" => "jpg",
            "jpg" => "jpg",
            "png" => "png",
            "gif" => "gif",
            "webp" => "webp",
            "bmp" => "bmp",
            "svg" => "svg",
            "tiff" | "tif" => "tiff",
            other => other,
        };
        let name = object
            .get("filename")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| resource_safe_name(&format!("figure-{}", index + 1), ext));
        if !written.contains(&name) {
            written.push(name.clone());
        }
        injected.push((index + 1, name));
    }
    let mut md = markdown.to_string();
    if !injected.is_empty() {
        md = format!(
            "{}

## Figures

",
            md.trim_end()
        );
        for (index, name) in &injected {
            md.push_str(&format!(
                "![figure {}](./{}.files/{})

",
                index, stem, name
            ));
        }
    }
    let files: Vec<String> = written
        .iter()
        .map(|name| format!("{stem}.files/{name}"))
        .collect();
    serde_json::json!({
        "markdown": md,
        "embedded": injected.len(),
        "files": files,
        "written": written,
    })
}

/// Limits and transport settings for one resource-store operation.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceOptions {
    /// Per-image timeout in seconds.
    pub timeout_seconds: f64,
    /// Per-image byte cap.
    pub max_bytes: usize,
    /// Maximum number of images written per document.
    pub max_images: usize,
    /// Maximum total image bytes written per document.
    pub max_total_bytes: usize,
}

impl Default for ResourceOptions {
    fn default() -> Self {
        Self {
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            max_bytes: DEFAULT_MAX_BYTES,
            max_images: DEFAULT_MAX_IMAGES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
        }
    }
}

/// One raster image extracted from a container (currently a PDF page).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedImage {
    /// Safe basename, including the extension.
    pub filename: String,
    /// Encoded image bytes.
    pub data: Vec<u8>,
}

/// Result of rewriting/storing resources for one document.
#[derive(Debug, Clone)]
pub struct StoreResult {
    /// Markdown after local references/figures were injected.
    pub markdown: String,
    /// `<out_dir>/<stem>.files` path, whether or not it exists.
    pub dir: PathBuf,
    /// Document stem used for the `.files` directory.
    pub stem: String,
    /// Number of Markdown image references rewritten.
    pub referenced: usize,
    /// Number of embedded figures written.
    pub embedded: usize,
    /// Files relative to `out_dir`, using `/` separators.
    pub files: Vec<String>,
    /// Best-effort failures; not included in the CLI/Python manifest.
    pub skipped: Vec<Value>,
}

/// Stateful resource writer used by the Rust CLI and PDF extractor.
///
/// The network is injected through [`Self::extract_with`] so unit tests can
/// exercise the full download/write/rewrite flow without opening sockets.
#[derive(Debug, Clone, Default)]
pub struct ResourceStore {
    options: ResourceOptions,
}

impl ResourceStore {
    /// Creates a store with explicit limits.
    pub fn new(options: ResourceOptions) -> Self {
        Self { options }
    }

    /// Returns the configured limits.
    pub fn options(&self) -> &ResourceOptions {
        &self.options
    }

    /// Downloads Markdown image refs, writes them, and rewrites the Markdown.
    pub fn extract(
        &self,
        markdown: &str,
        base_url: &str,
        out_dir: &Path,
        stem: &str,
    ) -> StoreResult {
        let fetcher = |url: &str, timeout: f64, max: usize| {
            fetch_public_binary(url, timeout, max).map_err(|error| error.to_string())
        };
        self.extract_with(markdown, base_url, out_dir, stem, &fetcher)
    }

    /// Testable variant of [`Self::extract`] with an injected binary fetcher.
    pub fn extract_with(
        &self,
        markdown: &str,
        base_url: &str,
        out_dir: &Path,
        stem: &str,
        fetcher: &dyn Fn(&str, f64, usize) -> Result<FetchedBinary, String>,
    ) -> StoreResult {
        let refs = image_refs(markdown, base_url);
        let mut resolutions: Map<String, Value> = Map::new();
        let mut skipped: Vec<Value> = Vec::new();
        let mut seen_url: HashMap<String, String> = HashMap::new();
        let mut seen_hash: HashMap<String, String> = HashMap::new();
        let mut seen_names: Vec<String> = Vec::new();
        let mut total_bytes = 0usize;

        for reference in &refs {
            let Some(url) = reference.get("resolved").and_then(Value::as_str) else {
                continue;
            };
            if resolutions.contains_key(url) {
                continue;
            }
            if let Some(name) = seen_url.get(url) {
                resolutions.insert(url.to_string(), json!(name));
                continue;
            }
            if seen_hash.len() >= self.options.max_images {
                skipped.push(json!({"url": url, "reason": "too_many"}));
                continue;
            }
            let files_dir = out_dir.join(format!("{stem}.files"));
            let result = self.store_url(
                url,
                &files_dir,
                &mut seen_url,
                &mut seen_hash,
                &mut seen_names,
                &mut total_bytes,
                fetcher,
            );
            match result {
                Ok(name) => {
                    resolutions.insert(url.to_string(), json!(name));
                }
                Err(reason) => {
                    skipped.push(json!({"url": url, "reason": reason}));
                }
            }
        }

        let plan = rewrite_image_refs(
            &Value::Array(refs),
            markdown,
            stem,
            &Value::Object(resolutions),
        );
        let files = plan
            .get("files")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        StoreResult {
            markdown: plan
                .get("markdown")
                .and_then(Value::as_str)
                .unwrap_or(markdown)
                .to_string(),
            dir: out_dir.join(format!("{stem}.files")),
            stem: stem.to_string(),
            referenced: plan.get("referenced").and_then(Value::as_u64).unwrap_or(0) as usize,
            embedded: 0,
            files,
            skipped,
        }
    }

    /// Writes already-extracted embedded images and appends a `## Figures` section.
    pub fn extract_embedded(
        &self,
        markdown: &str,
        out_dir: &Path,
        stem: &str,
        images: &[EmbeddedImage],
    ) -> StoreResult {
        let files_dir = out_dir.join(format!("{stem}.files"));
        let mut skipped = Vec::new();
        let mut written: Vec<String> = Vec::new();
        let mut injected: Vec<String> = Vec::new();
        let mut total_bytes = 0usize;
        for image in images {
            if image.data.is_empty() {
                continue;
            }
            if written.len() >= self.options.max_images {
                skipped.push(json!({"filename": image.filename, "reason": "too_many"}));
                continue;
            }
            if written.iter().any(|name| name == &image.filename) {
                continue;
            }
            if image.data.len() > self.options.max_bytes
                || total_bytes.saturating_add(image.data.len()) > self.options.max_total_bytes
            {
                skipped.push(json!({"filename": image.filename, "reason": "too_large"}));
                continue;
            }
            match write_resource_bytes(&files_dir, &image.filename, &image.data) {
                Ok(()) => {
                    total_bytes = total_bytes.saturating_add(image.data.len());
                    written.push(image.filename.clone());
                    injected.push(image.filename.clone());
                }
                Err(_) => {
                    skipped.push(json!({"filename": image.filename, "reason": "write_failed"}));
                }
            }
        }
        let mut markdown = markdown.to_string();
        if !injected.is_empty() {
            markdown = markdown.trim_end().to_string();
            markdown.push_str("\n\n## Figures\n\n");
            for (index, name) in injected.iter().enumerate() {
                markdown.push_str(&format!(
                    "![figure {}](./{}.files/{})\n\n",
                    index + 1,
                    stem,
                    name
                ));
            }
        }
        let mut files: Vec<String> = written
            .iter()
            .map(|name| format!("{stem}.files/{name}"))
            .collect();
        files.sort();
        files.dedup();
        StoreResult {
            markdown,
            dir: files_dir,
            stem: stem.to_string(),
            referenced: 0,
            embedded: injected.len(),
            files,
            skipped,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn store_url(
        &self,
        url: &str,
        files_dir: &Path,
        seen_url: &mut HashMap<String, String>,
        seen_hash: &mut HashMap<String, String>,
        seen_names: &mut Vec<String>,
        total_bytes: &mut usize,
        fetcher: &dyn Fn(&str, f64, usize) -> Result<FetchedBinary, String>,
    ) -> Result<String, &'static str> {
        if !crate::ssrf::env_allow_private() && crate::ssrf::check_url(url, false, None).is_err() {
            return Err("blocked");
        }
        let fetched = fetcher(url, self.options.timeout_seconds, self.options.max_bytes)
            .map_err(|_| "fetch_failed")?;
        if !(200..300).contains(&fetched.status) {
            return Err("fetch_failed");
        }
        let content_type = fetched.content_type.as_deref().unwrap_or("");
        let decision = store_url_decision(
            url,
            content_type,
            &fetched.bytes,
            self.options.max_bytes,
            seen_names,
        );
        let Some(decision) = decision else {
            return Err("not_image");
        };
        if let Some(existing) = seen_hash.get(&decision.digest) {
            let name = existing.clone();
            seen_url.insert(url.to_string(), name.clone());
            return Ok(name);
        }
        if total_bytes.saturating_add(fetched.bytes.len()) > self.options.max_total_bytes {
            return Err("too_large");
        }
        write_resource_bytes(files_dir, &decision.filename, &fetched.bytes)
            .map_err(|_| "write_failed")?;
        *total_bytes = total_bytes.saturating_add(fetched.bytes.len());
        seen_names.push(decision.filename.clone());
        seen_hash.insert(decision.digest, decision.filename.clone());
        seen_url.insert(url.to_string(), decision.filename.clone());
        Ok(decision.filename)
    }
}

fn content_type_format(content_type: &str) -> Option<&'static str> {
    match content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "application/pdf" => Some("pdf"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => Some("docx"),
        "application/vnd.msword" => Some("doc"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Some("xlsx"),
        "application/vnd.ms-excel" => Some("xls"),
        "application/vnd.ms-excel.sheet.binary.macroenabled.12" => Some("xlsb"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => Some("pptx"),
        "application/vnd.ms-powerpoint" => Some("ppt"),
        _ => None,
    }
}

/// Derive the original/markdown store name using the Python `_store_document` rules.
pub fn document_store_name(
    source: &str,
    is_url: bool,
    final_url: Option<&str>,
    content_type: Option<&str>,
) -> (String, String) {
    let served = final_url
        .filter(|value| !value.is_empty())
        .unwrap_or(source);
    let orig_name = if is_url {
        url::Url::parse(served)
            .ok()
            .map(|url| url.path().rsplit('/').next().unwrap_or("").to_string())
            .unwrap_or_default()
    } else {
        Path::new(source)
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let suffix = Path::new(&orig_name)
        .extension()
        .map(|value| format!(".{}", value.to_string_lossy()))
        .unwrap_or_default();
    let fallback = crate::document::sanitize_filename(source, "document");
    let (stem, suffix) = if DOC_TEXT_SUFFIXES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(&suffix))
    {
        let stem = Path::new(&orig_name)
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or(fallback);
        (stem, suffix)
    } else if is_url {
        let stem = if orig_name.is_empty() {
            fallback
        } else {
            orig_name
        };
        let suffix = content_type_format(content_type.unwrap_or(""))
            .map(|format| format!(".{format}"))
            .unwrap_or_else(|| ".bin".to_string());
        (stem, suffix)
    } else {
        let stem = Path::new(&orig_name)
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or(fallback);
        let suffix = if suffix.is_empty() {
            ".bin".to_string()
        } else {
            suffix
        };
        (stem, suffix)
    };
    (stem, suffix)
}

/// Derive a filesystem-safe stem for a stored HTML page from its URL.
pub fn html_store_stem(url: &str) -> String {
    let path = url::Url::parse(url)
        .ok()
        .map(|value| value.path().to_string())
        .unwrap_or_default();
    let mut name = path.rsplit('/').next().unwrap_or("").to_string();
    if name.is_empty() {
        name = url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
    }
    let stem = Path::new(&name)
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or(name);
    let slug: String = stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches(['-', '.', '_']);
    if slug.is_empty() {
        "page".to_string()
    } else {
        slug.to_string()
    }
}

/// Extract embedded PDF rasters as PNGs, matching Python's `extract_image_bytes`.
pub fn pdf_embedded_images(
    bytes: &[u8],
    max_images: usize,
    max_bytes: usize,
) -> Vec<EmbeddedImage> {
    let document = match pdf_oxide::PdfDocument::from_bytes(bytes.to_vec()) {
        Ok(document) => document,
        Err(error) => {
            log::warn!("PDF image scan failed: {error}");
            return Vec::new();
        }
    };
    let pages = document.page_count().unwrap_or(0);
    let mut images = Vec::new();
    for page in 0..pages {
        let blobs = match document.extract_images(page) {
            Ok(blobs) => blobs,
            Err(error) => {
                log::warn!("PDF image extraction failed on page {}: {error}", page + 1);
                continue;
            }
        };
        for (index, image) in blobs.into_iter().enumerate() {
            if images.len() >= max_images {
                return images;
            }
            let data = match image.to_png_bytes() {
                Ok(data) => data,
                Err(error) => {
                    log::warn!(
                        "PDF image encode failed on page {} image {}: {error}",
                        page + 1,
                        index + 1
                    );
                    continue;
                }
            };
            if data.is_empty() || data.len() > max_bytes {
                continue;
            }
            images.push(EmbeddedImage {
                filename: format!("page{}_{}.png", page + 1, index + 1),
                data,
            });
        }
    }
    images
}

static WRITE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes one resource file with a same-directory temp file and rename.
///
/// Returns an error for unsafe filenames, directory creation failure, or I/O
/// failure. The filename must be a single path component.
pub fn write_resource_bytes(files_dir: &Path, filename: &str, data: &[u8]) -> std::io::Result<()> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename == "."
        || filename == ".."
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "resource filename must be a single safe component",
        ));
    }
    fs::create_dir_all(files_dir)?;
    let target = files_dir.join(filename);
    let temp = files_dir.join(format!(
        ".{filename}.tmp-{}-{}",
        std::process::id(),
        WRITE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&temp, data)?;
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    if let Err(error) = fs::rename(&temp, &target) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "gossamer-resource-test-{tag}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn magic() {
        assert_eq!(detect_ext_from_magic(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(detect_ext_from_magic(b"RIFFxxxxWEBP"), Some("webp"));
        assert_eq!(detect_ext_from_magic(b"xxxx"), None);
    }

    #[test]
    fn store_name_matches_python_rules() {
        assert_eq!(
            document_store_name("notes.md", false, None, None),
            ("notes".to_string(), ".md".to_string())
        );
        assert_eq!(
            document_store_name("notes", false, None, None),
            ("notes".to_string(), ".bin".to_string())
        );
        assert_eq!(
            document_store_name(
                "https://arxiv.org/pdf/1707.06376v1",
                true,
                Some("https://arxiv.org/pdf/1707.06376v1"),
                Some("application/pdf; charset=binary")
            ),
            ("1707.06376v1".to_string(), ".pdf".to_string())
        );
        assert_eq!(
            document_store_name(
                "https://example.com/download?id=1",
                true,
                Some("https://cdn.example.com/final.PDF?x=1"),
                Some("application/pdf")
            ),
            ("final".to_string(), ".PDF".to_string())
        );
    }

    #[test]
    fn html_stem_uses_last_path_segment() {
        assert_eq!(
            html_store_stem("https://example.com/articles/hello-world"),
            "hello-world"
        );
        assert_eq!(html_store_stem("https://example.com/page.html"), "page");
        assert_eq!(html_store_stem("https://example.com/"), "example");
        assert_eq!(html_store_stem("https://example.com/a%20b"), "a-20b");
    }

    #[test]
    fn embedded_writes_and_appends_figures() {
        let dir = temp_dir("embedded");
        let store = ResourceStore::default();
        let result = store.extract_embedded(
            "body",
            &dir,
            "doc",
            &[EmbeddedImage {
                filename: "page1_1.png".to_string(),
                data: b"\x89PNG\r\n\x1a\nbody".to_vec(),
            }],
        );
        assert_eq!(result.embedded, 1);
        assert_eq!(result.files, vec!["doc.files/page1_1.png"]);
        assert!(dir.join("doc.files/page1_1.png").is_file());
        assert!(result.markdown.contains("## Figures"));
        assert!(result.markdown.contains("./doc.files/page1_1.png"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn embedded_without_images_leaves_no_directory() {
        let dir = temp_dir("empty");
        let store = ResourceStore::default();
        let result = store.extract_embedded("body", &dir, "doc", &[]);
        assert_eq!(result.embedded, 0);
        assert!(result.files.is_empty());
        assert!(!dir.join("doc.files").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_path_traversal_filenames() {
        let dir = temp_dir("traversal");
        let error = write_resource_bytes(&dir, "../escape.png", b"x").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        let error = write_resource_bytes(&dir, "a/b.png", b"x").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn pdf_fixture_yields_png_figure() {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/image.pdf"
        ));
        let images = pdf_embedded_images(bytes, 200, 8 * 1024 * 1024);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].filename, "page1_1.png");
        assert!(images[0].data.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
