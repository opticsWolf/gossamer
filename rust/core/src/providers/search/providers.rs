//! Concrete search-provider transports.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::http;
use super::{ProviderError, ProviderRuntime, RatePolicy};
use crate::search::{duckduckgo_results, duckduckgo_search_url};

const GOOGLE_URL: &str = "https://www.googleapis.com/customsearch/v1";
const BING_URL: &str = "https://api.bing.microsoft.com/v7.0/search";
const EXA_URL: &str = "https://api.exa.ai/v1/search";

fn string_field(item: &Value, key: &str) -> String {
    match item.get(key) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    }
}

fn value_or_empty(item: &Value, key: &str) -> Value {
    item.get(key).cloned().unwrap_or_else(|| json!(""))
}

#[cfg(test)]
fn fixture(fixture: &Option<Vec<Value>>, max_results: usize) -> Option<Vec<Value>> {
    fixture.as_ref().map(|results| {
        results
            .iter()
            .take(max_results)
            .cloned()
            .collect::<Vec<_>>()
    })
}

/// DuckDuckGo's HTML endpoint, matching the Python default provider.
#[derive(Debug, Clone)]
pub struct DuckDuckGoProvider {
    runtime: ProviderRuntime,
    #[cfg(test)]
    fixture: Option<Vec<Value>>,
}

impl DuckDuckGoProvider {
    pub fn new() -> Self {
        Self {
            runtime: ProviderRuntime::new("duckduckgo", RatePolicy::DUCKDUCKGO),
            #[cfg(test)]
            fixture: None,
        }
    }

    #[cfg(test)]
    pub fn fake(results: Vec<Value>) -> Self {
        Self {
            runtime: ProviderRuntime::new("duckduckgo", RatePolicy::DUCKDUCKGO),
            fixture: Some(results),
        }
    }

    pub(super) fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        #[cfg(test)]
        if let Some(results) = fixture(&self.fixture, max_results) {
            return Ok(results);
        }
        if query.trim().is_empty() {
            eprintln!("DuckDuckGo search failed: query is mandatory.");
            return Err(ProviderError::Query("query is mandatory.".to_string()));
        }
        self.runtime.admit()?;
        let url = duckduckgo_search_url(query);
        match crate::discovery::fetch_text(&url, 20.0) {
            Ok((html, _)) => Ok(duckduckgo_results(&html, max_results)),
            Err(error) => {
                eprintln!("DuckDuckGo search failed: {error}");
                Err(ProviderError::Unavailable(error))
            }
        }
    }
}

impl Default for DuckDuckGoProvider {
    fn default() -> Self {
        Self::new()
    }
}

/// Google Custom Search JSON API.
#[derive(Debug, Clone)]
pub struct GoogleProvider {
    runtime: ProviderRuntime,
    api_key: String,
    cx: String,
    endpoint: String,
    #[cfg(test)]
    fixture: Option<Vec<Value>>,
}

impl GoogleProvider {
    pub fn new(api_key: String, cx: String) -> Self {
        Self {
            runtime: ProviderRuntime::new("google", RatePolicy::GOOGLE),
            api_key,
            cx,
            endpoint: GOOGLE_URL.to_string(),
            #[cfg(test)]
            fixture: None,
        }
    }

    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[cfg(test)]
    pub fn fake(results: Vec<Value>) -> Self {
        let mut provider = Self::new(String::new(), String::new());
        provider.fixture = Some(results);
        provider
    }

    pub(super) fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        #[cfg(test)]
        if let Some(results) = fixture(&self.fixture, max_results) {
            return Ok(results);
        }
        if self.api_key.is_empty() || self.cx.is_empty() {
            return Err(ProviderError::MissingKey(
                "GoogleProvider requires GOOGLE_API_KEY and GOOGLE_CX environment variables \
                 (or explicit api_key/cx parameters)."
                    .to_string(),
            ));
        }
        self.runtime.admit()?;
        let payload = http::get_json(
            &self.endpoint,
            &[
                ("key", self.api_key.clone()),
                ("cx", self.cx.clone()),
                ("q", query.to_string()),
                ("num", max_results.min(10).to_string()),
            ],
            &[],
            Duration::from_secs(10),
        )?;
        let items = payload
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .take(max_results)
            .map(|item| {
                json!({
                    "title": string_field(item, "title"),
                    "url": string_field(item, "link"),
                    "snippet": string_field(item, "snippet"),
                })
            })
            .collect())
    }
}

/// Bing Web Search API (Azure Cognitive Services).
#[derive(Debug, Clone)]
pub struct BingProvider {
    runtime: ProviderRuntime,
    api_key: String,
    endpoint: String,
    #[cfg(test)]
    fixture: Option<Vec<Value>>,
}

impl BingProvider {
    pub fn new(api_key: String) -> Self {
        Self {
            runtime: ProviderRuntime::new("bing", RatePolicy::BING),
            api_key,
            endpoint: BING_URL.to_string(),
            #[cfg(test)]
            fixture: None,
        }
    }

    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[cfg(test)]
    pub fn fake(results: Vec<Value>) -> Self {
        let mut provider = Self::new(String::new());
        provider.fixture = Some(results);
        provider
    }

    pub(super) fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        #[cfg(test)]
        if let Some(results) = fixture(&self.fixture, max_results) {
            return Ok(results);
        }
        if self.api_key.is_empty() {
            return Err(ProviderError::MissingKey(
                "BingProvider requires BING_API_KEY environment variable \
                 (or explicit api_key parameter)."
                    .to_string(),
            ));
        }
        self.runtime.admit()?;
        let payload = http::get_json(
            &self.endpoint,
            &[
                ("q", query.to_string()),
                ("count", max_results.to_string()),
                ("responseFilter", "WebPages".to_string()),
            ],
            &[("Ocp-Apim-Subscription-Key", self.api_key.clone())],
            Duration::from_secs(10),
        )?;
        let items = payload
            .get("webPages")
            .and_then(|value| value.get("value"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .map(|item| {
                json!({
                    "title": string_field(item, "name"),
                    "url": string_field(item, "url"),
                    "snippet": string_field(item, "snippet"),
                })
            })
            .collect())
    }
}

/// Exa semantic search API.
#[derive(Debug, Clone)]
pub struct ExaProvider {
    runtime: ProviderRuntime,
    api_key: String,
    endpoint: String,
    #[cfg(test)]
    fixture: Option<Vec<Value>>,
}

impl ExaProvider {
    pub fn new(api_key: String) -> Self {
        Self {
            runtime: ProviderRuntime::new("exa", RatePolicy::EXA),
            api_key,
            endpoint: EXA_URL.to_string(),
            #[cfg(test)]
            fixture: None,
        }
    }

    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[cfg(test)]
    pub fn fake(results: Vec<Value>) -> Self {
        let mut provider = Self::new(String::new());
        provider.fixture = Some(results);
        provider
    }

    pub(super) fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        #[cfg(test)]
        if let Some(results) = fixture(&self.fixture, max_results) {
            return Ok(results);
        }
        if self.api_key.is_empty() {
            return Err(ProviderError::MissingKey(
                "ExaProvider requires EXA_API_KEY environment variable \
                 (or explicit api_key parameter)."
                    .to_string(),
            ));
        }
        self.runtime.admit()?;
        let body = json!({
            "query": query,
            "numResults": max_results,
            "type": "auto",
            "contents": {"highlights": true},
        });
        let payload = http::post_json(
            &self.endpoint,
            &body,
            &[
                ("Authorization", format!("Bearer {}", self.api_key)),
                ("Content-Type", "application/json".to_string()),
            ],
            Duration::from_secs(60),
        )?;
        let results = payload
            .get("results")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(results
            .iter()
            .filter_map(|item| {
                if !item.is_object() {
                    return None;
                }
                let mut mapped = Map::new();
                mapped.insert("title".to_string(), value_or_empty(item, "title"));
                mapped.insert("url".to_string(), value_or_empty(item, "url"));
                mapped.insert("snippet".to_string(), value_or_empty(item, "highlights"));
                for key in [
                    "text",
                    "summary",
                    "publishedDate",
                    "author",
                    "linkingDomains",
                    "fauna",
                    "content",
                ] {
                    if let Some(value) = item.get(key)
                        && !value.is_null()
                    {
                        mapped.insert(key.to_string(), value.clone());
                    }
                }
                Some(Value::Object(mapped))
            })
            .collect())
    }
}

/// DuckDuckGo HTML rendered through the hardened browser sidecar.
#[derive(Debug, Clone)]
pub struct BrowserProvider {
    runtime: ProviderRuntime,
    #[cfg(test)]
    fixture: Option<Vec<Value>>,
}

impl BrowserProvider {
    pub fn new() -> Self {
        Self {
            runtime: ProviderRuntime::new("browser", RatePolicy::DUCKDUCKGO),
            #[cfg(test)]
            fixture: None,
        }
    }

    #[cfg(test)]
    pub fn fake(results: Vec<Value>) -> Self {
        Self {
            runtime: ProviderRuntime::new("browser", RatePolicy::DUCKDUCKGO),
            fixture: Some(results),
        }
    }

    pub(super) fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        #[cfg(test)]
        if let Some(results) = fixture(&self.fixture, max_results) {
            return Ok(results);
        }
        self.runtime.admit()?;
        let url = duckduckgo_search_url(query);
        let page = crate::browser_sidecar::render_with_max_iterations(&url, 8)
            .map_err(|error| ProviderError::Sidecar(error.to_string()))?;
        Ok(duckduckgo_results(&page.html, max_results))
    }
}

impl Default for BrowserProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_maps_fields_and_caps_at_ten() {
        let server = crate::providers::search::test_server::spawn(
            200,
            r#"{"items":[{"title":"T","link":"https://x.test","snippet":"S"}]}"#,
        );
        let mut provider =
            GoogleProvider::new("key".into(), "cx".into()).with_endpoint(server.url());
        let results = provider.search_once("q", 20).expect("google");
        assert_eq!(results[0]["title"], "T");
        assert_eq!(results[0]["url"], "https://x.test");
        let request = server.request();
        assert!(request.starts_with("GET /?"));
        assert!(request.contains("num=10"));
        assert!(request.contains("key=key"));
    }

    #[test]
    fn bing_uses_header_and_parses_web_pages() {
        let server = crate::providers::search::test_server::spawn(
            200,
            r#"{"webPages":{"value":[{"name":"N","url":"https://b.test","snippet":"S"}]}}"#,
        );
        let mut provider = BingProvider::new("secret".into()).with_endpoint(server.url());
        let results = provider.search_once("q", 3).expect("bing");
        assert_eq!(results[0]["title"], "N");
        let request = server.request();
        assert!(
            request
                .to_ascii_lowercase()
                .contains("ocp-apim-subscription-key: secret")
        );
        assert!(request.contains("responseFilter=WebPages"));
    }

    #[test]
    fn exa_posts_json_and_preserves_extras() {
        let server = crate::providers::search::test_server::spawn(
            200,
            r#"{"results":[{"title":"T","url":"https://e.test","highlights":["a","b"],"author":"A","text":"body"}]}"#,
        );
        let mut provider = ExaProvider::new("secret".into()).with_endpoint(server.url());
        let results = provider.search_once("q", 4).expect("exa");
        assert_eq!(results[0]["snippet"], json!(["a", "b"]));
        assert_eq!(results[0]["author"], "A");
        assert_eq!(results[0]["text"], "body");
        let request = server.request();
        assert!(request.starts_with("POST / HTTP/1.1"));
        assert!(request.contains("\"numResults\":4"));
        assert!(request.contains("\"type\":\"auto\""));
    }

    #[test]
    fn provider_errors_are_classified() {
        let mut missing = GoogleProvider::new(String::new(), String::new());
        assert_eq!(
            missing.search_once("q", 1).expect_err("missing").kind(),
            "other"
        );
        let server = crate::providers::search::test_server::spawn(429, r#"{"error":"slow"}"#);
        let mut provider = BingProvider::new("k".into()).with_endpoint(server.url());
        let error = provider.search_once("q", 1).expect_err("status");
        assert_eq!(error.status(), Some(429));
        assert_eq!(error.kind(), "status");
    }
}
