//! `custom_components/bshb/translations/{en,de}.json` for the Home Assistant integration.
//!
//! The integration's own texts (config flow, options, exceptions, issues) are written by hand:
//! English in `strings.json`, other languages in their translation file. Entity names and
//! states come from `crates/bshb-ha/translations`, which describe the entities. This task
//! replaces the `entity` section of every translation file with those of `bshb-ha`, and
//! makes the English file `strings.json` plus the entity texts.

use std::fs;
use std::path::Path;

use serde_json::Value;

/// Languages with a translation file.
const LANGUAGES: &[&str] = &["en", "de"];
const ENTITY: &str = "entity";

pub(crate) fn run(root: &Path, check: bool) -> Result<(), String> {
    let component = root.join("custom_components/bshb");
    let strings = read(&component.join("strings.json"))?;
    let mut stale = Vec::new();
    for language in LANGUAGES {
        let target = component
            .join("translations")
            .join(format!("{language}.json"));
        let hand_written = if *language == "en" {
            strings.clone()
        } else {
            read(&target)?
        };
        let entities = read(&root.join(format!("crates/bshb-ha/translations/{language}.json")))?;
        let text = merge(hand_written, entities.get(ENTITY).cloned())?;
        let current = fs::read_to_string(&target).unwrap_or_default();
        if current.replace("\r\n", "\n") == text {
            continue;
        }
        if check {
            stale.push(target.display().to_string());
        } else {
            fs::write(&target, text).map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "translations are out of date, run `cargo xtask translations`: {}",
            stale.join(", ")
        ))
    }
}

/// The hand-written sections with the entity section of `bshb-ha`, as pretty JSON.
fn merge(hand_written: Value, entities: Option<Value>) -> Result<String, String> {
    let Value::Object(mut map) = hand_written else {
        return Err("a translation file is not a JSON object".to_owned());
    };
    map.remove(ENTITY);
    if let Some(entities) = entities {
        map.insert(ENTITY.to_owned(), entities);
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

fn read(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn entity_sections_are_replaced() {
        let text = merge(
            json!({"config": {"a": 1}, "entity": {"old": {}}}),
            Some(json!({"sensor": {"x": {"name": "X"}}})),
        )
        .unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value,
            json!({"config": {"a": 1}, "entity": {"sensor": {"x": {"name": "X"}}}})
        );
        assert!(text.ends_with("}\n"));
        assert!(merge(json!([]), None).is_err());
    }
}
