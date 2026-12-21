//! Rooms (`@type` `room`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::wire::{self, DecodeError, Reader, Writer};

/// A room, as returned by `GET /rooms` and pushed by long polling.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Room {
    /// Room id, e.g. `hz_1`.
    pub id: String,
    /// Name given by the user.
    pub name: Option<String>,
    /// Icon id.
    pub icon_id: Option<String>,
    /// Additional properties (string values, e.g. `humidity`).
    pub ext_properties: Option<Map<String, Value>>,
    /// Set in long-poll events when the room was deleted.
    pub deleted: Option<bool>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Room {
    /// `@type` of the object.
    pub const TYPE_NAME: &'static str = "room";

    pub(crate) fn from_map(map: Map<String, Value>) -> Result<Self, DecodeError> {
        let mut reader = Reader::from_map(map, Self::TYPE_NAME);
        reader.take_type();
        Ok(Self {
            id: reader.take_required("id")?,
            name: reader.take("name"),
            icon_id: reader.take("iconId"),
            ext_properties: reader.take("extProperties"),
            deleted: reader.take("deleted"),
            extra: reader.into_extra(),
        })
    }
}

impl Serialize for Room {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, Some(Self::TYPE_NAME));
        writer.put_value("id", &self.id);
        writer.put("name", self.name.as_ref());
        writer.put("iconId", self.icon_id.as_ref());
        writer.put("extProperties", self.ext_properties.as_ref());
        writer.put("deleted", self.deleted.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Room {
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
        let raw = json!({"@type": "room", "id": "hz_1", "name": "Living room",
            "iconId": "icon_room_living_room", "extProperties": {"humidity": "41.0"}});
        let room: Room = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(room.name.as_deref(), Some("Living room"));
        assert_eq!(serde_json::to_value(&room).unwrap(), raw);
    }
}
