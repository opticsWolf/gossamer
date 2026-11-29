use crate::meta_oxide::errors::Result;
use crate::meta_oxide::extractors::common::html_utils;
use crate::meta_oxide::types::jsonld::JsonLdObject;
use scraper::Selector;

#[cfg(test)]
mod tests;

pub fn extract(html: &str, _base_url: Option<&str>) -> Result<Vec<JsonLdObject>> {
    let document = html_utils::parse_html(html);
    let mut objects = Vec::new();

    // Find all <script type="application/ld+json"> tags
    let selector = match Selector::parse("script[type='application/ld+json']") {
        Ok(s) => s,
        Err(_) => return Ok(objects),
    };

    for script in document.select(&selector) {
        // Get the text content of the script tag
        let json_text: String = script.text().collect();
        let json_text = json_text.trim();

        if json_text.is_empty() {
            continue;
        }

        // Parse JSON
        match serde_json::from_str::<JsonLdObject>(json_text) {
            Ok(obj) => {
                // If object has @graph, extract all items from graph
                if let Some(ref graph) = obj.graph {
                    objects.extend(graph.clone());
                } else {
                    objects.push(obj);
                }
            }
            Err(e) => {
                // Log parse error but continue with other scripts
                eprintln!("JSON-LD parse error: {}", e);
                continue;
            }
        }
    }

    Ok(objects)
}

#[allow(dead_code)]
pub fn extract_by_type(html: &str, type_name: &str) -> Result<Vec<JsonLdObject>> {
    let all_objects = extract(html, None)?;

    let filtered: Vec<JsonLdObject> = all_objects
        .into_iter()
        .filter(|obj| {
            if let Some(ref type_) = obj.type_ {
                match type_ {
                    serde_json::Value::String(s) => s == type_name,
                    serde_json::Value::Array(arr) => {
                        arr.iter().any(|v| v.as_str() == Some(type_name))
                    }
                    _ => false,
                }
            } else {
                false
            }
        })
        .collect();

    Ok(filtered)
}
