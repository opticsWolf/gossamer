//! Key resolution for optional search providers.
//!
//! Search engines use bare environment names (`GOOGLE_API_KEY`, not
//! `GOSSAMER_GOOGLE_API_KEY`), matching the Python API. Resolution is:
//! environment, explicit `--keystore`, configured/default keystore, then the
//! inline `"keys"` object in `gossamer.json`. Empty values count as unset.

use serde_json::Value;

use crate::cli_args::Parsed;
use crate::config::{ConfigStore, Paths, ProcessEnv, load_config_file, lookup_key};

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

fn from_env(name: &str) -> Option<String> {
    for key in [
        name.to_string(),
        format!("GOSSAMER_{name}"),
        format!("STITCH_{name}"),
    ] {
        if let Some(value) = non_empty(std::env::var(key).ok()) {
            return Some(value);
        }
    }
    None
}

/// Resolve `name` using the same precedence as the Python settings layer.
///
/// Missing or unreadable config/keystore files are ignored; a missing key is
/// an ordinary unset value, not an error.
pub fn resolve(parsed: &Parsed, name: &str) -> Option<String> {
    if let Some(value) = from_env(name) {
        return Some(value);
    }
    let Ok(paths) = Paths::from_process() else {
        return inline_key(parsed, name);
    };
    let mut store = ConfigStore::new();
    let names = [name.to_string()];
    if let Some(explicit) = parsed.keystore().filter(|value| !value.is_empty())
        && let Some(value) = lookup_key(&mut store, &ProcessEnv, &paths, &names, Some(explicit))
    {
        return Some(value);
    }
    if let Some(value) = lookup_key(&mut store, &ProcessEnv, &paths, &names, None) {
        return Some(value);
    }
    inline_key_with(parsed, &mut store, &paths, name)
}

fn inline_key(parsed: &Parsed, name: &str) -> Option<String> {
    let paths = Paths::from_process().ok()?;
    inline_key_with(parsed, &mut ConfigStore::new(), &paths, name)
}

fn inline_key_with(
    parsed: &Parsed,
    store: &mut ConfigStore,
    paths: &Paths,
    name: &str,
) -> Option<String> {
    let explicit = parsed.config().filter(|value| !value.is_empty());
    let config = load_config_file(store, &ProcessEnv, paths, explicit).ok()?;
    let keys = config.get("keys")?.as_object()?;
    match keys.get(name)? {
        Value::String(value) if !value.trim().is_empty() => Some(value.clone()),
        Value::Null => None,
        value => {
            let text = value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| value.to_string());
            (!text.trim().is_empty()).then_some(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_values_are_unset() {
        assert_eq!(non_empty(Some(String::new())), None);
        assert_eq!(non_empty(Some("  ".to_string())), None);
        assert_eq!(non_empty(Some("key".to_string())).as_deref(), Some("key"));
    }
}
