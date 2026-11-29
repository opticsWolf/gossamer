//! One-shot `browser_oxide` renderer.
//!
//! The parent `gossamer` process owns the browser policy and timeout. It
//! spawns this binary for a single render so a native browser abort cannot
//! take down the CLI or MCP server.
//!
//! Input (stdin, or a single URL/JSON argument):
//!
//! ```json
//! {"url":"https://example.com","profile":"chrome_148_windows","max_iterations":5}
//! ```
//!
//! Output is one compact JSON object on stdout. The process exits `0` for a
//! rendered page and `1` for a handled render failure; the parent still owns
//! the wall-clock timeout and native-crash handling.
//!
//! The sidecar also owns browser egress: it starts a fail-closed loopback
//! CONNECT proxy, validates every target address, pins DNS, disables HTTP/3,
//! and removes active browser transports that bypass the proxy (WebSocket,
//! EventSource/SSE, and frames). The parent still performs its own initial-URL
//! SSRF check.

use std::io::Read;
use std::process::ExitCode;

use browser_oxide::stealth::StealthProfile;
use browser_oxide::{ChallengeVerdict, Page};
use serde::Deserialize;
use serde_json::{Value, json};

mod ssrf;

use ssrf::SsrfProxy;

/// Installed before page scripts. WebSocket, SSE, and iframe realms can bypass
/// a normal HTTP proxy; gossamer's research lane does not need them.
const BROWSER_HARDENING_SCRIPT: &str = r#"
(() => {
  "use strict";

  for (const name of [
    "WebSocket",
    "WebSocketStream",
    "WebTransport",
    "EventSource",
    "RTCPeerConnection",
    "webkitRTCPeerConnection"
  ]) {
    try {
      Object.defineProperty(globalThis, name, {
        value: undefined,
        writable: false,
        configurable: false
      });
    } catch (_) {}
  }

  const isFrame = (node) =>
    !!node && (node.tagName === "IFRAME" || node.tagName === "FRAME");
  const removeFrames = () => {
    try {
      document.querySelectorAll("iframe,frame").forEach((node) => node.remove());
    } catch (_) {}
  };

  removeFrames();
  try {
    const observer = new MutationObserver(removeFrames);
    globalThis.__gossamerFrameObserver = observer;
    observer.observe(document.documentElement || document, {
      childList: true,
      subtree: true
    });
  } catch (_) {}

  try {
    const appendChild = Node.prototype.appendChild;
    Node.prototype.appendChild = function (node) {
      if (isFrame(node)) return node;
      return appendChild.call(this, node);
    };
    const insertBefore = Node.prototype.insertBefore;
    Node.prototype.insertBefore = function (node, child) {
      if (isFrame(node)) return node;
      return insertBefore.call(this, node, child);
    };
    const createElement = Document.prototype.createElement;

    const guardMarkup = (value) =>
      /<\s*(iframe|frame)(?=[\s>\/])/i.test(String(value));
    const guardNodes = (nodes) => nodes.filter((node) => !isFrame(node));

    // Do not throw from DOM sinks: browser_oxide can retry a script that
    // throws inside a DOM setter until its V8 deadline. Silently dropping the
    // frame insertion is fail-closed and keeps unrelated page code running.
    const patchMarkup = (proto, name) => {
      try {
        const desc = Object.getOwnPropertyDescriptor(proto, name);
        if (!desc || typeof desc.set !== "function") return;
        Object.defineProperty(proto, name, {
          configurable: desc.configurable,
          enumerable: desc.enumerable,
          get: desc.get,
          set(value) {
            if (guardMarkup(value)) return;
            return desc.set.call(this, value);
          }
        });
      } catch (_) {}
    };
    const wrap = (proto, name, check) => {
      try {
        const original = proto[name];
        if (typeof original !== "function") return;
        proto[name] = function (...args) {
          const replacement = check(args);
          if (replacement === false) return undefined;
          return original.apply(this, replacement || args);
        };
      } catch (_) {}
    };

    for (const proto of [
      Element.prototype,
      typeof HTMLElement !== "undefined" ? HTMLElement.prototype : null,
      typeof SVGElement !== "undefined" ? SVGElement.prototype : null
    ]) {
      if (!proto) continue;
      patchMarkup(proto, "innerHTML");
      patchMarkup(proto, "outerHTML");
    }
    if (typeof ShadowRoot !== "undefined") {
      patchMarkup(ShadowRoot.prototype, "innerHTML");
    }

    Document.prototype.createElement = function (name, options) {
      const tag = String(name).toLowerCase();
      if (tag === "iframe" || tag === "frame") {
        return createElement.call(this, "div");
      }
      return createElement.call(this, name, options);
    };
    wrap(Document.prototype, "createElementNS", (args) => {
      const tag = String(args[1]).toLowerCase();
      if (tag === "iframe" || tag === "frame") {
        return [args[0], "div", args[2]];
      }
    });
    wrap(Document.prototype, "write", (args) => {
      return args.some((value) => guardMarkup(value)) ? false : undefined;
    });
    wrap(Document.prototype, "writeln", (args) => {
      return args.some((value) => guardMarkup(value)) ? false : undefined;
    });
    wrap(Element.prototype, "insertAdjacentHTML", (args) => {
      return guardMarkup(args[1]) ? false : undefined;
    });
    wrap(Element.prototype, "insertAdjacentElement", (args) => {
      return isFrame(args[1]) ? false : undefined;
    });
    const replaceChild = Node.prototype.replaceChild;
    Node.prototype.replaceChild = function (newChild, oldChild) {
      if (isFrame(newChild)) return oldChild;
      return replaceChild.call(this, newChild, oldChild);
    };
    for (const proto of [
      Element.prototype,
      Document.prototype,
      typeof DocumentFragment !== "undefined" ? DocumentFragment.prototype : null,
      typeof ShadowRoot !== "undefined" ? ShadowRoot.prototype : null
    ]) {
      if (!proto) continue;
      wrap(proto, "append", (args) => guardNodes(args));
      wrap(proto, "prepend", (args) => guardNodes(args));
      wrap(proto, "replaceChildren", (args) => guardNodes(args));
    }
    wrap(Element.prototype, "before", (args) => guardNodes(args));
    wrap(Element.prototype, "after", (args) => guardNodes(args));
    wrap(Element.prototype, "replaceWith", (args) => guardNodes(args));
    if (typeof Range !== "undefined") {
      wrap(Range.prototype, "createContextualFragment", (args) => {
        return guardMarkup(args[0]) ? [""] : undefined;
      });
      wrap(Range.prototype, "insertNode", (args) => {
        return isFrame(args[0]) ? false : undefined;
      });
    }

    Object.defineProperty(globalThis, "__gossamerIframeGuard", {
      value: true,
      writable: false,
      configurable: false
    });
  } catch (_) {}
})();
"#;

#[derive(Debug, Deserialize)]
struct Request {
    url: String,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    max_iterations: Option<u8>,
}

fn default_profile_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "chrome_148_windows"
    }
    #[cfg(target_os = "macos")]
    {
        "chrome_148_macos"
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "chrome_148_linux"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        "chrome_148_windows"
    }
}

fn profile(name: Option<&str>) -> Result<StealthProfile, String> {
    let name = name.unwrap_or(default_profile_name());
    let name = if name == "chrome" {
        default_profile_name()
    } else {
        name
    };
    let profile = match name {
        "chrome_148_windows" => browser_oxide::stealth::presets::chrome_148_windows(),
        "chrome_148_macos" => browser_oxide::stealth::presets::chrome_148_macos(),
        "chrome_148_linux" => browser_oxide::stealth::presets::chrome_148_linux(),
        "chrome_148_ru" => browser_oxide::stealth::presets::chrome_148_ru(),
        "chrome_148_cn" => browser_oxide::stealth::presets::chrome_148_cn(),
        "chrome_148_de" => browser_oxide::stealth::presets::chrome_148_de(),
        "chrome_148_jp" => browser_oxide::stealth::presets::chrome_148_jp(),
        "firefox_135_windows" => browser_oxide::stealth::presets::firefox_135_windows(),
        "firefox_135_macos" => browser_oxide::stealth::presets::firefox_135_macos(),
        "firefox_135_linux" => browser_oxide::stealth::presets::firefox_135_linux(),
        "pixel" | "pixel_9_pro_chrome_148" => {
            browser_oxide::stealth::presets::pixel_9_pro_chrome_148()
        }
        "iphone" | "iphone_15_pro_safari_18" => {
            browser_oxide::stealth::presets::iphone_15_pro_safari_18()
        }
        other => return Err(format!("unknown browser profile: {other}")),
    };
    Ok(profile)
}

fn error_payload(error_type: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": message.into(),
        "error_type": error_type,
    })
}

fn challenge_error(verdict: ChallengeVerdict) -> Value {
    json!({
        "ok": false,
        "error": format!("Anti-bot challenge detected ({})", verdict.as_str()),
        "error_type": "challenge",
        "verdict": verdict.as_str(),
    })
}

fn validate_url(raw: &str) -> Result<(), String> {
    let url = url::Url::parse(raw).map_err(|error| format!("invalid URL: {error}"))?;
    match url.scheme() {
        "http" | "https" => Ok(()),
        scheme => Err(format!("unsupported URL scheme: {scheme}")),
    }
}

fn render(request: Request) -> (Value, u8) {
    if let Err(error) = validate_url(&request.url) {
        return (error_payload("InvalidUrl", error), 1);
    }
    let profile = match profile(request.profile.as_deref()) {
        Ok(profile) => profile,
        Err(error) => return (error_payload("InvalidProfile", error), 1),
    };
    let iterations = request.max_iterations.unwrap_or(5).clamp(1, 20);

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            return (
                error_payload(
                    "RuntimeError",
                    format!("could not create browser runtime: {error}"),
                ),
                1,
            );
        }
    };
    let local = tokio::task::LocalSet::new();
    let result = local.block_on(&runtime, async move {
        let proxy = match SsrfProxy::start() {
            Ok(proxy) => proxy,
            Err(error) => return (error_payload("SecurityError", error), 1),
        };
        let mut profile = profile;
        profile.proxy = Some(proxy.url().to_string());
        profile.allow_http3 = false;

        let mut page = match Page::navigate_with_init(
            &request.url,
            profile,
            iterations,
            vec![BROWSER_HARDENING_SCRIPT.to_string()],
        )
        .await
        {
            Ok(page) => page,
            Err(error) => {
                return (error_payload("BrowserRenderError", error.to_string()), 1);
            }
        };

        match page.evaluate(
            "typeof globalThis.WebSocket === 'undefined' && typeof globalThis.WebTransport === 'undefined' && typeof globalThis.EventSource === 'undefined' && typeof globalThis.RTCPeerConnection === 'undefined' && document.querySelectorAll('iframe,frame').length === 0 && globalThis.__gossamerIframeGuard === true",
        ) {
            Ok(value) if value.trim() == "true" => {}
            Ok(value) => {
                return (
                    error_payload(
                        "SecurityError",
                        format!("browser hardening probe failed: {value}"),
                    ),
                    1,
                );
            }
            Err(error) => {
                return (
                    error_payload(
                        "SecurityError",
                        format!("browser hardening probe could not run: {error}"),
                    ),
                    1,
                );
            }
        }

        let verdict = page.challenge_verdict();
        if verdict.is_challenge() {
            return (challenge_error(verdict), 1);
        }
        let final_url = page.url().to_string();
        let title = page.title();
        let html = page.content();
        if html.is_empty() {
            return (
                error_payload(
                    "EmptyRender",
                    format!("gossamer-browser returned no HTML for {}", request.url),
                ),
                1,
            );
        }
        let html_chars = html.chars().count();
        (
            json!({
                "ok": true,
                "url": final_url,
                "title": title,
                "html": html,
                "html_chars": html_chars,
                "verdict": verdict.as_str(),
            }),
            0,
        )
    });
    result
}

fn with_sidecar_version(mut payload: Value) -> Value {
    if let Value::Object(ref mut object) = payload {
        object.insert(
            "sidecar_version".to_string(),
            Value::String(env!("CARGO_PKG_VERSION").to_string()),
        );
    }
    payload
}

fn read_request() -> Result<Request, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = match args.first() {
        Some(arg) if arg.trim_start().starts_with('{') => arg.clone(),
        Some(url) => json!({"url": url}).to_string(),
        None => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| format!("could not read stdin: {error}"))?;
            text
        }
    };
    serde_json::from_str(&input).map_err(|error| format!("invalid request JSON: {error}"))
}

fn main() -> ExitCode {
    if std::env::args()
        .nth(1)
        .is_some_and(|arg| arg == "--version" || arg == "-V")
    {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let (payload, code) = match read_request() {
        Ok(request) => render(request),
        Err(error) => (error_payload("InvalidRequest", error), 2),
    };
    let payload = with_sidecar_version(payload);
    match serde_json::to_string(&payload) {
        Ok(text) => {
            println!("{text}");
            ExitCode::from(code)
        }
        Err(error) => {
            eprintln!("gossamer-browser: could not serialize response: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::with_sidecar_version;
    use serde_json::json;

    #[test]
    fn every_payload_carries_the_sidecar_version() {
        let payload = with_sidecar_version(json!({"ok": true}));
        assert_eq!(payload["sidecar_version"], json!(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn non_object_payloads_are_left_alone() {
        assert_eq!(with_sidecar_version(json!(null)), json!(null));
    }
}
