//! Small blocking JSON client shared by the search APIs.
//!
//! Search endpoints are fixed public HTTPS URLs, so they do not go through the
//! page-fetch SSRF guard. Operator transport overrides (proxy, user agent,
//! default headers, cookies) are still honored, matching the Python `httpx`
//! behavior of the providers being replaced.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Map, Value};

use super::ProviderError;

const DEFAULT_USER_AGENT: &str = "gossamer-search/0.13";

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn json_object(value: Option<Value>) -> Map<String, Value> {
    value
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn custom_headers() -> Map<String, Value> {
    env("GOSSAMER_CUSTOM_HEADERS")
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .map(|value| json_object(Some(value)))
        .unwrap_or_default()
}

fn cookies() -> Map<String, Value> {
    env("GOSSAMER_COOKIES")
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .map(|value| json_object(Some(value)))
        .unwrap_or_default()
}

fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::limited(10));
        let proxy = env("GOSSAMER_HTTP_PROXY")
            .or_else(|| env("HTTPS_PROXY"))
            .or_else(|| env("https_proxy"))
            .or_else(|| env("HTTP_PROXY"))
            .or_else(|| env("http_proxy"));
        if let Some(proxy) = proxy {
            match reqwest::Proxy::all(&proxy) {
                Ok(proxy) => builder = builder.proxy(proxy),
                Err(error) => log::warn!("invalid search proxy {proxy:?}: {error}"),
            }
        }
        let user_agent =
            env("GOSSAMER_USER_AGENT").unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
        builder = builder.user_agent(user_agent);
        let mut headers = HeaderMap::new();
        for (name, value) in custom_headers() {
            let text = value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| value.to_string());
            if let (Ok(name), Ok(value)) = (name.parse::<HeaderName>(), text.parse::<HeaderValue>())
            {
                headers.append(name, value);
            }
        }
        let cookies = cookies();
        if !cookies.is_empty() {
            let text = cookies
                .iter()
                .map(|(name, value)| {
                    format!(
                        "{name}={}",
                        value
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| value.to_string())
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            if let Ok(value) = text.parse::<HeaderValue>() {
                headers.append(reqwest::header::COOKIE, value);
            }
        }
        if !headers.is_empty() {
            builder = builder.default_headers(headers);
        }
        builder
            .build()
            .unwrap_or_else(|error| panic!("cannot build search HTTP client: {error}"))
    })
}

fn retry_after(response: &Response) -> Option<f64> {
    let raw = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?;
    if let Ok(seconds) = raw.trim().parse::<f64>() {
        return Some(seconds.max(0.0));
    }
    let date = httpdate::parse_http_date(raw).ok()?;
    let now = std::time::SystemTime::now();
    Some(
        date.duration_since(now)
            .map(|value| value.as_secs_f64())
            .unwrap_or(0.0),
    )
}

fn read_json(response: Response) -> Result<Value, ProviderError> {
    let status = response.status().as_u16();
    let retry = retry_after(&response);
    let text = response
        .text()
        .map_err(|error| ProviderError::Http(error.to_string()))?;
    if !(200..300).contains(&status) {
        return Err(ProviderError::Status {
            code: status,
            body: text.chars().take(2000).collect(),
            retry_after: retry,
        });
    }
    serde_json::from_str(&text).map_err(|error| ProviderError::Parse(error.to_string()))
}

pub fn get_json(
    url: &str,
    params: &[(&str, String)],
    headers: &[(&str, String)],
    timeout: Duration,
) -> Result<Value, ProviderError> {
    let mut request = client().get(url).timeout(timeout);
    if !params.is_empty() {
        request = request.query(params);
    }
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = request
        .send()
        .map_err(|error| ProviderError::Http(error.to_string()))?;
    read_json(response)
}

pub fn post_json(
    url: &str,
    body: &Value,
    headers: &[(&str, String)],
    timeout: Duration,
) -> Result<Value, ProviderError> {
    let mut request = client().post(url).timeout(timeout).json(body);
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = request
        .send()
        .map_err(|error| ProviderError::Http(error.to_string()))?;
    read_json(response)
}
