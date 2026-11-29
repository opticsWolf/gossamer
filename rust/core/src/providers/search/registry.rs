//! Provider registration and environment-derived settings.

use serde_json::Value;

use crate::cli_args::Parsed;
use crate::config::{ConfigStore, Paths, ProcessEnv, getenv_bool, load_config_file};

use super::SearchProvider;
use super::keys;
use super::providers::{
    BingProvider, BrowserProvider, DuckDuckGoProvider, ExaProvider, GoogleProvider,
};

/// Endpoint overrides used by unit tests; production uses the public APIs.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub google: String,
    pub bing: String,
    pub exa: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            google: "https://www.googleapis.com/customsearch/v1".to_string(),
            bing: "https://api.bing.microsoft.com/v7.0/search".to_string(),
            exa: "https://api.exa.ai/v1/search".to_string(),
        }
    }
}

/// Resolved search configuration for one CLI/MCP process.
#[derive(Debug, Clone)]
pub struct SearchSettings {
    pub google_key: String,
    pub google_cx: String,
    pub bing_key: String,
    pub exa_key: String,
    pub merge: bool,
    pub cache_ttl_seconds: i64,
    pub browser_available: bool,
    pub endpoints: Endpoints,
}

impl SearchSettings {
    pub fn from_parsed(parsed: &Parsed) -> Self {
        let google_key = keys::resolve(parsed, "GOOGLE_API_KEY").unwrap_or_default();
        let google_cx = keys::resolve(parsed, "GOOGLE_CX").unwrap_or_default();
        let bing_key = keys::resolve(parsed, "BING_API_KEY").unwrap_or_default();
        let exa_key = keys::resolve(parsed, "EXA_API_KEY").unwrap_or_default();
        Self {
            google_key,
            google_cx,
            bing_key,
            exa_key,
            merge: merge_enabled(parsed),
            cache_ttl_seconds: cache_ttl(parsed),
            browser_available: crate::browser_sidecar::sidecar_path().is_some(),
            endpoints: Endpoints::default(),
        }
    }

    pub fn providers(&self) -> Vec<SearchProvider> {
        ProviderRegistry::build(self)
    }
}

/// Registration order matching Python `get_default_providers()`.
pub struct ProviderRegistry;

impl ProviderRegistry {
    pub fn build(settings: &SearchSettings) -> Vec<SearchProvider> {
        let mut providers = vec![SearchProvider::DuckDuckGo(DuckDuckGoProvider::new())];
        if !settings.google_key.trim().is_empty() && !settings.google_cx.trim().is_empty() {
            providers.push(SearchProvider::Google(
                GoogleProvider::new(settings.google_key.clone(), settings.google_cx.clone())
                    .with_endpoint(settings.endpoints.google.clone()),
            ));
        }
        if !settings.bing_key.trim().is_empty() {
            providers.push(SearchProvider::Bing(
                BingProvider::new(settings.bing_key.clone())
                    .with_endpoint(settings.endpoints.bing.clone()),
            ));
        }
        if !settings.exa_key.trim().is_empty() {
            providers.push(SearchProvider::Exa(
                ExaProvider::new(settings.exa_key.clone())
                    .with_endpoint(settings.endpoints.exa.clone()),
            ));
        }
        if settings.browser_available {
            providers.push(SearchProvider::Browser(BrowserProvider::new()));
        }
        providers
    }

    pub fn names(settings: &SearchSettings) -> Vec<String> {
        Self::build(settings)
            .iter()
            .map(|provider| provider.name().to_string())
            .collect()
    }
}

fn config_object(parsed: &Parsed, store: &mut ConfigStore) -> Option<Value> {
    let paths = Paths::from_process().ok()?;
    let explicit = parsed.config().filter(|value| !value.is_empty());
    load_config_file(store, &ProcessEnv, &paths, explicit)
        .ok()
        .map(Value::Object)
}

fn env_text(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn merge_enabled(parsed: &Parsed) -> bool {
    if let Some(value) = env_text("GOSSAMER_SEARCH_MERGE") {
        return matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    let mut store = ConfigStore::new();
    if let Some(Value::Object(config)) = config_object(parsed, &mut store)
        && let Some(value) = config.get("search_merge")
    {
        return value.as_bool().unwrap_or(false);
    }
    if let Ok(paths) = Paths::from_process() {
        let mut store = ConfigStore::new();
        return getenv_bool(
            &mut store,
            &ProcessEnv,
            &paths,
            "GOSSAMER_SEARCH_MERGE",
            false,
            None,
        );
    }
    false
}

fn cache_ttl(parsed: &Parsed) -> i64 {
    if let Some(value) = env_text("GOSSAMER_CACHE_TTL_SECONDS")
        && let Ok(number) = value.trim().parse::<i64>()
    {
        return number;
    }
    let mut store = ConfigStore::new();
    if let Some(Value::Object(config)) = config_object(parsed, &mut store)
        && let Some(number) = config
            .get("cache_ttl_seconds")
            .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|v| v as i64)))
    {
        return number;
    }
    3600
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_order_and_availability() {
        let settings = SearchSettings {
            google_key: "g".into(),
            google_cx: "c".into(),
            bing_key: "b".into(),
            exa_key: "e".into(),
            merge: false,
            cache_ttl_seconds: 1,
            browser_available: false,
            endpoints: Endpoints::default(),
        };
        assert_eq!(
            ProviderRegistry::names(&settings),
            ["duckduckgo", "google", "bing", "exa"]
        );
    }

    #[test]
    fn keys_resolve_from_explicit_config() {
        let dir =
            std::env::temp_dir().join(format!("gossamer-search-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("gossamer.json");
        std::fs::write(
            &path,
            r#"{"keys":{"GOOGLE_API_KEY":"g","GOOGLE_CX":"c","BING_API_KEY":"b","EXA_API_KEY":"e"}}"#,
        )
        .expect("config");
        let parsed = match crate::cli_args::parse(&[
            "search".to_string(),
            "q".to_string(),
            "--search-only".to_string(),
            "--config".to_string(),
            path.display().to_string(),
        ]) {
            crate::cli_args::Outcome::Run(parsed) => parsed,
            other => panic!("unexpected parse outcome: {other:?}"),
        };
        let settings = SearchSettings::from_parsed(&parsed);
        assert_eq!(settings.google_key, "g");
        assert_eq!(settings.google_cx, "c");
        assert_eq!(settings.bing_key, "b");
        assert_eq!(settings.exa_key, "e");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn google_needs_both_key_and_cx() {
        let settings = SearchSettings {
            google_key: "g".into(),
            google_cx: String::new(),
            bing_key: String::new(),
            exa_key: String::new(),
            merge: false,
            cache_ttl_seconds: 1,
            browser_available: false,
            endpoints: Endpoints::default(),
        };
        assert_eq!(ProviderRegistry::names(&settings), ["duckduckgo"]);
    }
}
