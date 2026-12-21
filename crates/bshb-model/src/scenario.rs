//! Scenarios (`@type` `scenario`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::wire::{self, DecodeError, Reader, Writer};

/// A scenario, as returned by `GET /scenarios` and pushed by long polling.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scenario {
    /// Scenario id.
    pub id: String,
    /// Name given by the user.
    pub name: Option<String>,
    /// Icon id.
    pub icon_id: Option<String>,
    /// Actions run by the scenario, as received.
    pub actions: Option<Value>,
    /// Set in long-poll events when the scenario was deleted.
    pub deleted: Option<bool>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Scenario {
    /// `@type` of the object.
    pub const TYPE_NAME: &'static str = "scenario";

    pub(crate) fn from_map(map: Map<String, Value>) -> Result<Self, DecodeError> {
        let mut reader = Reader::from_map(map, Self::TYPE_NAME);
        reader.take_type();
        Ok(Self {
            id: reader.take_required("id")?,
            name: reader.take("name"),
            icon_id: reader.take("iconId"),
            actions: reader.take("actions"),
            deleted: reader.take("deleted"),
            extra: reader.into_extra(),
        })
    }
}

impl Serialize for Scenario {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, Some(Self::TYPE_NAME));
        writer.put_value("id", &self.id);
        writer.put("name", self.name.as_ref());
        writer.put("iconId", self.icon_id.as_ref());
        writer.put("actions", self.actions.as_ref());
        writer.put("deleted", self.deleted.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Scenario {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, Self::TYPE_NAME, Self::from_map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_and_round_trips() {
        let raw = json!({"@type": "scenario", "id": "s1", "name": "Movie",
            "iconId": "icon_scenario_tv", "actions": [{"deviceId": "d1"}]});
        let scenario: Scenario = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(scenario.name.as_deref(), Some("Movie"));
        assert_eq!(serde_json::to_value(&scenario).unwrap(), raw);
    }
}
