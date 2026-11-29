//! Live search providers and the failover/merge engine.
//!
//! The deterministic selection kernels live in [`crate::service::search`];
//! this module owns the provider transports that were previously Python-only:
//! DuckDuckGo, Google Custom Search, Bing Web Search, Exa, and the hardened
//! browser sidecar. Python remains the behavioral oracle.

mod http;
pub mod keys;
mod providers;
mod registry;
#[cfg(test)]
mod test_server;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::cli_args::Parsed;
use crate::providers::base;
use crate::service::search::{
    dedup_results, failover_results, fallback_note, merged_results, resolve_order,
};

pub use providers::{
    BingProvider, BrowserProvider, DuckDuckGoProvider, ExaProvider, GoogleProvider,
};
pub use registry::{ProviderRegistry, SearchSettings};

const RETRY_ATTEMPTS: i64 = 3;
const RETRY_DELAY: f64 = 1.0;
const RETRY_BACKOFF: f64 = 2.0;

/// Error class used by one provider call.
#[derive(Debug, Clone)]
pub enum ProviderError {
    /// The provider is registered but its required credential is empty.
    MissingKey(String),
    /// Transport/connection failure.
    Http(String),
    /// Non-2xx HTTP response.
    Status {
        code: u16,
        body: String,
        retry_after: Option<f64>,
    },
    /// Response was not the expected JSON/HTML shape.
    Parse(String),
    /// Local per-window quota is exhausted.
    Quota(String),
    /// Browser sidecar render failed.
    Sidecar(String),
    /// Query validation failed before the request.
    Query(String),
    /// Caller-specific failure that must not be retried (DDG scrape, sidecar).
    Unavailable(String),
}

impl ProviderError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Http(_) => "transport",
            Self::Status { .. } => "status",
            Self::Quota(_) => "quota",
            Self::MissingKey(_)
            | Self::Parse(_)
            | Self::Query(_)
            | Self::Sidecar(_)
            | Self::Unavailable(_) => "other",
        }
    }

    pub fn status(&self) -> Option<i64> {
        match self {
            Self::Status { code, .. } => Some(i64::from(*code)),
            _ => None,
        }
    }

    pub fn retry_after(&self) -> Option<f64> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingKey(message)
            | Self::Http(message)
            | Self::Parse(message)
            | Self::Quota(message)
            | Self::Sidecar(message)
            | Self::Query(message)
            | Self::Unavailable(message) => f.write_str(message),
            Self::Status { code, body, .. } => {
                if body.trim().is_empty() {
                    write!(f, "HTTP {code}")
                } else {
                    write!(f, "HTTP {code}: {}", body.trim())
                }
            }
        }
    }
}

impl std::error::Error for ProviderError {}

/// Runtime state shared by every search adapter.
#[derive(Debug, Clone)]
pub struct RatePolicy {
    pub search_interval: f64,
    pub jitter: f64,
    pub quota: Option<i64>,
    pub quota_window: &'static str,
}

impl RatePolicy {
    pub const DUCKDUCKGO: Self = Self {
        search_interval: 1.0,
        jitter: 1.0,
        quota: None,
        quota_window: "day",
    };
    pub const GOOGLE: Self = Self {
        search_interval: 0.2,
        jitter: 0.1,
        quota: Some(100),
        quota_window: "day",
    };
    pub const BING: Self = Self {
        search_interval: 0.2,
        jitter: 0.1,
        quota: None,
        quota_window: "day",
    };
    pub const EXA: Self = Self {
        search_interval: 0.1,
        jitter: 0.05,
        quota: Some(1000),
        quota_window: "month",
    };
}

/// Mutable per-provider politeness/quota state.
#[derive(Debug, Clone)]
pub struct ProviderRuntime {
    name: &'static str,
    policy: RatePolicy,
    last_search: f64,
    quota_used: i64,
    quota_period: Option<String>,
}

impl ProviderRuntime {
    pub fn new(name: &'static str, policy: RatePolicy) -> Self {
        Self {
            name,
            policy,
            last_search: 0.0,
            quota_used: 0,
            quota_period: None,
        }
    }

    pub fn policy(&self) -> &RatePolicy {
        &self.policy
    }

    fn admit(&mut self) -> Result<(), ProviderError> {
        let now = unix_seconds();
        let jitter_value = if self.policy.search_interval > 0.0 && self.policy.jitter > 0.0 {
            rand::random_range(0.0..self.policy.jitter)
        } else {
            0.0
        };
        let now_iso = utc_date(now);
        let plan = base::provider_call_gate(
            self.name,
            self.policy.quota,
            self.quota_used,
            self.policy.quota_window,
            self.quota_period.as_deref(),
            &now_iso,
            now,
            self.last_search,
            self.policy.search_interval,
            self.policy.jitter,
            jitter_value,
        );
        if plan.get("reset_quota").and_then(Value::as_bool) == Some(true) {
            self.quota_period = plan
                .get("period")
                .and_then(Value::as_str)
                .map(str::to_string);
            self.quota_used = 0;
        } else if self.quota_period.is_none() {
            self.quota_period = plan
                .get("period")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if let Some(message) = plan.get("error").and_then(Value::as_str) {
            return Err(ProviderError::Quota(message.to_string()));
        }
        let wait = plan.get("wait").and_then(Value::as_f64).unwrap_or(0.0);
        if wait > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(wait));
        }
        self.last_search = unix_seconds();
        self.quota_used = plan
            .get("quota_used_after")
            .and_then(Value::as_i64)
            .unwrap_or(self.quota_used);
        Ok(())
    }
}

fn unix_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs_f64())
        .unwrap_or(0.0)
}

/// `YYYY-MM-DD` for a Unix timestamp, without a calendar dependency.
fn utc_date(seconds: f64) -> String {
    let days = (seconds as i64).div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm, with 1970-01-01 as day 0.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// One configured search backend.
#[derive(Debug, Clone)]
pub enum SearchProvider {
    DuckDuckGo(DuckDuckGoProvider),
    Google(GoogleProvider),
    Bing(BingProvider),
    Exa(ExaProvider),
    Browser(BrowserProvider),
}

impl SearchProvider {
    pub fn name(&self) -> &'static str {
        match self {
            Self::DuckDuckGo(_) => "duckduckgo",
            Self::Google(_) => "google",
            Self::Bing(_) => "bing",
            Self::Exa(_) => "exa",
            Self::Browser(_) => "browser",
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Self::DuckDuckGo(_) => "DuckDuckGoProvider",
            Self::Google(_) => "GoogleProvider",
            Self::Bing(_) => "BingProvider",
            Self::Exa(_) => "ExaProvider",
            Self::Browser(_) => "BrowserOxideSearchProvider",
        }
    }

    fn search_once(
        &mut self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<Value>, ProviderError> {
        match self {
            Self::DuckDuckGo(provider) => provider.search_once(query, max_results),
            Self::Google(provider) => provider.search_once(query, max_results),
            Self::Bing(provider) => provider.search_once(query, max_results),
            Self::Exa(provider) => provider.search_once(query, max_results),
            Self::Browser(provider) => provider.search_once(query, max_results),
        }
    }

    /// Run with the same bounded retry policy as the Python decorator.
    pub fn search(&mut self, query: &str, max_results: usize) -> Result<Vec<Value>, ProviderError> {
        let mut attempt = 0i64;
        let mut delay = RETRY_DELAY;
        loop {
            match self.search_once(query, max_results) {
                Ok(results) => return Ok(results),
                Err(error) => {
                    let cap = delay.max(error.retry_after().unwrap_or(0.0));
                    let jitter = rand::random_range(0.0..0.25_f64.min(cap * 0.1));
                    let decision = base::retry_decision(
                        error.kind(),
                        error.status(),
                        attempt,
                        RETRY_ATTEMPTS,
                        delay,
                        RETRY_BACKOFF,
                        error.retry_after(),
                        jitter,
                    );
                    if decision.get("action").and_then(Value::as_str) == Some("retry") {
                        let wait = decision.get("wait").and_then(Value::as_f64).unwrap_or(0.0);
                        if wait > 0.0 {
                            std::thread::sleep(Duration::from_secs_f64(wait));
                        }
                        attempt += 1;
                        delay *= RETRY_BACKOFF;
                        continue;
                    }
                    return Err(error);
                }
            }
        }
    }
}

/// A successful provider selection.
#[derive(Debug, Clone)]
pub struct SearchSuccess {
    pub results: Vec<Value>,
    pub fallback: Option<Value>,
    pub dropped_dupes: usize,
}

/// In-memory, session-scoped search-result cache (Tier 2.8).
#[derive(Debug, Clone)]
pub struct SearchCache {
    entries: Vec<(String, f64, Vec<Value>)>,
    ttl_seconds: f64,
    capacity: usize,
}

impl SearchCache {
    pub fn new(ttl_seconds: i64) -> Self {
        Self {
            entries: Vec::new(),
            ttl_seconds: ttl_seconds as f64,
            capacity: 256,
        }
    }

    fn get(&mut self, key: &str, now: f64) -> Option<Vec<Value>> {
        let index = self
            .entries
            .iter()
            .position(|(stored, _, _)| stored == key)?;
        let (_, timestamp, _) = &self.entries[index];
        if now - timestamp > self.ttl_seconds {
            self.entries.remove(index);
            return None;
        }
        let entry = self.entries.remove(index);
        let results = entry.2.clone();
        self.entries.push(entry);
        Some(results)
    }

    fn put(&mut self, key: String, results: Vec<Value>, now: f64) {
        self.entries.retain(|(stored, _, _)| stored != &key);
        self.entries.push((key, now, results));
        while self.entries.len() > self.capacity {
            self.entries.remove(0);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Ordered registry plus the failover/merge state for one process.
#[derive(Debug, Clone)]
pub struct SearchEngine {
    providers: Vec<SearchProvider>,
    merge: bool,
    cache: SearchCache,
}

impl SearchEngine {
    pub fn from_parsed(parsed: &Parsed) -> Self {
        let settings = SearchSettings::from_parsed(parsed);
        Self {
            providers: settings.providers(),
            merge: settings.merge,
            cache: SearchCache::new(settings.cache_ttl_seconds),
        }
    }

    pub fn with_providers(providers: Vec<SearchProvider>, merge: bool) -> Self {
        Self {
            providers,
            merge,
            cache: SearchCache::new(3600),
        }
    }

    pub fn cache_mut(&mut self) -> &mut SearchCache {
        &mut self.cache
    }

    pub fn provider_names(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.name().to_string())
            .collect()
    }

    pub fn providers(&self) -> &[SearchProvider] {
        &self.providers
    }

    /// Search all registered providers, honoring explicit selection and merge.
    ///
    /// Returns the same error envelopes as the Python `SearchService`:
    /// unknown provider, no registered provider answering, and the exact
    /// all-providers-failed message.
    pub fn search(
        &mut self,
        query: &str,
        max_results: usize,
        requested: Option<&str>,
    ) -> Result<SearchSuccess, Value> {
        let cache_key = crate::service::search::search_cache_key(
            Some(query),
            max_results as i64,
            requested,
            self.merge,
        );
        if let Some(results) = self.cache.get(&cache_key, unix_seconds()) {
            let registered: Vec<String> = self.provider_names();
            return Ok(SearchSuccess {
                results,
                fallback: fallback_note(requested, &serde_json::json!(registered)),
                dropped_dupes: 0,
            });
        }
        if let Some(name) = requested
            && crate::search::resolve_provider_name(name).is_none()
        {
            let mut available = self.provider_names();
            available.sort();
            return Err(serde_json::json!({
                "error": format!("Unknown search provider: {}", crate::compat::py_repr(name)),
                "available_providers": available,
            }));
        }

        let registered: Vec<String> = self.provider_names();
        let fallback = fallback_note(requested, &serde_json::json!(registered));

        let order = resolve_order(requested, &serde_json::json!(registered));
        let mut outcomes: Vec<(String, Option<Vec<Value>>)> = Vec::new();
        let mut any_ok = false;
        let mut last_merged = serde_json::json!({"results": [], "dropped_dupes": 0});

        for wanted in order {
            let Some(index) = self
                .providers
                .iter()
                .position(|provider| provider.name() == wanted)
            else {
                continue;
            };
            let class_name = self.providers[index].class_name();
            let name = self.providers[index].name().to_string();
            match self.providers[index].search(query, max_results) {
                Err(error) => {
                    eprintln!(
                        "Provider {class_name} failed for '{query}': {error} — {}",
                        if self.merge {
                            "skipping"
                        } else {
                            "trying next"
                        }
                    );
                    outcomes.push((name, None));
                }
                Ok(results) => {
                    any_ok = true;
                    outcomes.push((name, Some(results)));
                    let payload = if self.merge {
                        merged_results(&serde_json::json!(outcomes), max_results)
                    } else {
                        failover_results(&serde_json::json!(outcomes), max_results)
                    };
                    last_merged = payload.clone();
                    if payload.get("any_ok").and_then(Value::as_bool) == Some(true) {
                        let results = payload
                            .get("results")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        if !self.merge || max_results == 0 || results.len() >= max_results {
                            self.cache.put(cache_key, results.clone(), unix_seconds());
                            return Ok(SearchSuccess {
                                results,
                                fallback,
                                dropped_dupes: payload
                                    .get("dropped_dupes")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0)
                                    as usize,
                            });
                        }
                    }
                }
            }
        }

        if any_ok {
            let results = last_merged
                .get("results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let results = if results.is_empty() {
                Vec::new()
            } else {
                dedup_results(&Value::Array(results))
            };
            self.cache.put(cache_key, results.clone(), unix_seconds());
            return Ok(SearchSuccess {
                results,
                fallback,
                dropped_dupes: last_merged
                    .get("dropped_dupes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
            });
        }
        Err(serde_json::json!({
            "error": format!("All search providers failed for: {query}"),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fake(name: &'static str, results: Vec<Value>) -> SearchProvider {
        match name {
            "duckduckgo" => SearchProvider::DuckDuckGo(DuckDuckGoProvider::fake(results)),
            "google" => SearchProvider::Google(GoogleProvider::fake(results)),
            "bing" => SearchProvider::Bing(BingProvider::fake(results)),
            "exa" => SearchProvider::Exa(ExaProvider::fake(results)),
            "browser" => SearchProvider::Browser(BrowserProvider::fake(results)),
            other => panic!("unknown fake {other}"),
        }
    }

    #[test]
    fn unknown_provider_lists_sorted_names() {
        let mut engine = SearchEngine::with_providers(
            vec![fake("duckduckgo", vec![]), fake("google", vec![])],
            false,
        );
        let error = engine.search("q", 5, Some("Yahoo")).expect_err("unknown");
        assert_eq!(
            error["available_providers"],
            json!(["duckduckgo", "google"])
        );
    }

    #[test]
    fn failover_uses_first_success_and_dedups() {
        let mut engine = SearchEngine::with_providers(
            vec![
                SearchProvider::Google(GoogleProvider::new(String::new(), String::new())),
                fake(
                    "bing",
                    vec![
                        json!({"url": "https://example.com/a"}),
                        json!({"url": "https://www.example.com/a/"}),
                    ],
                ),
                fake("exa", vec![json!({"url": "https://example.com/b"})]),
            ],
            false,
        );
        let result = engine.search("q", 5, None).expect("search");
        assert_eq!(result.results.len(), 1);
        assert_eq!(result.dropped_dupes, 1);
    }

    #[test]
    fn merge_combines_in_registration_order() {
        let mut engine = SearchEngine::with_providers(
            vec![
                fake("duckduckgo", vec![json!({"url": "https://a.test/1"})]),
                fake("bing", vec![json!({"url": "https://b.test/2"})]),
            ],
            true,
        );
        let result = engine.search("q", 5, None).expect("search");
        let urls: Vec<_> = result
            .results
            .iter()
            .filter_map(|item| item.get("url").and_then(Value::as_str))
            .collect();
        assert_eq!(urls, ["https://a.test/1", "https://b.test/2"]);
    }

    #[test]
    fn cache_hit_skips_providers_and_rebuilds_fallback() {
        let mut engine = SearchEngine::with_providers(
            vec![fake("duckduckgo", vec![json!({"url": "https://a.test/1"})])],
            false,
        );
        let key = crate::service::search::search_cache_key(Some("q"), 5, Some("google"), false);
        engine.cache_mut().put(
            key,
            vec![json!({"title": "cached", "url": "https://cached.test"})],
            unix_seconds(),
        );
        let result = engine.search("q", 5, Some("google")).expect("cache hit");
        assert_eq!(result.results[0]["title"], "cached");
        assert_eq!(result.fallback.expect("fallback")["requested"], "google");
    }

    #[test]
    fn explicit_registered_provider_goes_first() {
        let mut engine = SearchEngine::with_providers(
            vec![
                fake("duckduckgo", vec![json!({"url": "https://a.test/1"})]),
                fake("bing", vec![json!({"url": "https://b.test/2"})]),
            ],
            false,
        );
        let result = engine.search("q", 5, Some("bing")).expect("search");
        assert_eq!(result.results[0]["url"], "https://b.test/2");
    }
}
