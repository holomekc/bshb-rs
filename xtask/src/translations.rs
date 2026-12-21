//! `custom_components/bshb/translations/<language>.json` for the Home Assistant integration.
//!
//! The integration's own texts (config flow, options, exceptions, its own issues) are written
//! by hand: English in `strings.json`, other languages in their translation file. Entity names
//! and states and the texts of controller-message issues come from
//! `crates/bshb-ha/translations`. This task replaces the `entity` section of every translation
//! file with the one of `bshb-ha`, adds the `bshb-ha` issues to the hand-written ones, and
//! makes the English file `strings.json` plus those texts.

use std::fs;
use std::path::Path;

use serde_json::Value;

/// Languages with a translation file.
const LANGUAGES: &[&str] = &[
    "en", "de", "fr", "nl", "it", "es", "pt", "pl", "cs", "sk", "da", "sv", "nb", "fi",
];
const ENTITY: &str = "entity";
const ISSUES: &str = "issues";

pub(crate) fn run(root: &Path, check: bool) -> Result<(), String> {
    let component = root.join("custom_components/bshb");
    let strings = read(&component.join("strings.json"))?;
    let mut stale = Vec::new();
    for language in LANGUAGES {
        let target = component
            .join("translations")
            .join(format!("{language}.json"));
        let library = read(&root.join(format!("crates/bshb-ha/translations/{language}.json")))?;
        let hand_written = if *language == "en" {
            strings.clone()
        } else {
            // The generated file: take back the library issues before merging them anew.
            without_library_issues(read(&target)?, &library)
        };
        let text = merge(hand_written, &library)?;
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

/// The hand-written sections with the entity section and the issues of `bshb-ha`, as pretty
/// JSON. An issue key in both is an error.
fn merge(hand_written: Value, library: &Value) -> Result<String, String> {
    let Value::Object(mut map) = hand_written else {
        return Err("a translation file is not a JSON object".to_owned());
    };
    map.remove(ENTITY);
    if let Some(entities) = library.get(ENTITY) {
        map.insert(ENTITY.to_owned(), entities.clone());
    }
    if let Some(Value::Object(issues)) = library.get(ISSUES) {
        let target = map
            .entry(ISSUES)
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        let Value::Object(target) = target else {
            return Err("the issues section is not a JSON object".to_owned());
        };
        for (key, texts) in issues {
            if target.insert(key.clone(), texts.clone()).is_some() {
                return Err(format!("issue {key} is both hand-written and in bshb-ha"));
            }
        }
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// A generated translation file without the issues that come from `library`.
fn without_library_issues(mut generated: Value, library: &Value) -> Value {
    if let (Some(Value::Object(issues)), Some(Value::Object(ours))) =
        (generated.get_mut(ISSUES), library.get(ISSUES))
    {
        issues.retain(|key, _| !ours.contains_key(key));
    }
    generated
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
            &json!({"entity": {"sensor": {"x": {"name": "X"}}}}),
        )
        .unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value,
            json!({"config": {"a": 1}, "entity": {"sensor": {"x": {"name": "X"}}}})
        );
        assert!(text.ends_with("}\n"));
        assert!(merge(json!([]), &json!({})).is_err());
    }

    #[test]
    fn library_issues_join_the_hand_written_ones() {
        let library = json!({"issues": {"message": {"title": "M"}}});
        let text = merge(json!({"issues": {"own": {"title": "O"}}}), &library).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value,
            json!({"issues": {"own": {"title": "O"}, "message": {"title": "M"}}})
        );
        // Regenerating a generated file gives the same file.
        let again = merge(without_library_issues(value.clone(), &library), &library).unwrap();
        assert_eq!(again, text);
        assert!(merge(json!({"issues": {"message": {}}}), &library).is_err());
        assert!(merge(json!({}), &library).unwrap().contains("\"message\""));
    }
}
