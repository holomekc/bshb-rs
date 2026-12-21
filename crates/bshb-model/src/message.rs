//! Messages (`@type` `message`): notifications such as updates, unavailable devices or alarms.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::wire::{self, DecodeError, Reader, Writer};

/// What a message is about.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageCode {
    /// Code name, e.g. `DEVICE_UNAVAILABLE`.
    pub name: Option<String>,
    /// Category, e.g. `WARNING`.
    pub category: Option<String>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Serialize for MessageCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, None);
        writer.put("name", self.name.as_ref());
        writer.put("category", self.category.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for MessageCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, "messageCode", |map| {
            let mut reader = Reader::from_map(map, "messageCode");
            Ok(Self {
                name: reader.take("name"),
                category: reader.take("category"),
                extra: reader.into_extra(),
            })
        })
    }
}

/// A message, as returned by `GET /messages` and pushed by long polling.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Message {
    /// Message id.
    pub id: String,
    /// What the message is about.
    pub message_code: Option<MessageCode>,
    /// Kind of source, e.g. `DEVICE`, `SERVICE` or `CONTROLLER`.
    pub source_type: Option<String>,
    /// Id of the source (a device id for `DEVICE`).
    pub source_id: Option<String>,
    /// Name of the source.
    pub source_name: Option<String>,
    /// Location (room name) of the source.
    pub location: Option<String>,
    /// Time in milliseconds since the Unix epoch.
    pub timestamp: Option<i64>,
    /// Flags, e.g. `STICKY`.
    pub flags: Vec<String>,
    /// Message arguments (string values).
    pub arguments: Option<Map<String, Value>>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Message {
    /// `@type` of the object.
    pub const TYPE_NAME: &'static str = "message";

    pub(crate) fn from_map(map: Map<String, Value>) -> Result<Self, DecodeError> {
        let mut reader = Reader::from_map(map, Self::TYPE_NAME);
        reader.take_type();
        Ok(Self {
            id: reader.take_required("id")?,
            message_code: reader.take("messageCode"),
            source_type: reader.take("sourceType"),
            source_id: reader.take("sourceId"),
            source_name: reader.take("sourceName"),
            location: reader.take("location"),
            timestamp: reader.take_int("timestamp"),
            flags: reader.take_vec("flags"),
            arguments: reader.take("arguments"),
            extra: reader.into_extra(),
        })
    }
}

impl Serialize for Message {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, Some(Self::TYPE_NAME));
        writer.put_value("id", &self.id);
        writer.put("messageCode", self.message_code.as_ref());
        writer.put("sourceType", self.source_type.as_ref());
        writer.put("sourceId", self.source_id.as_ref());
        writer.put("sourceName", self.source_name.as_ref());
        writer.put("location", self.location.as_ref());
        writer.put("timestamp", self.timestamp.as_ref());
        writer.put_value("flags", &self.flags);
        writer.put("arguments", self.arguments.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Message {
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
        let raw = json!({"@type": "message", "id": "m1",
            "messageCode": {"name": "DEVICE_UNAVAILABLE", "category": "WARNING"},
            "sourceType": "DEVICE", "sourceId": "d1", "timestamp": 1_700_000_000_000_i64,
            "flags": ["STICKY"], "arguments": {"deviceModel": "CAMERA_360"}});
        let message: Message = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(
            message
                .message_code
                .as_ref()
                .and_then(|c| c.name.as_deref()),
            Some("DEVICE_UNAVAILABLE")
        );
        assert_eq!(serde_json::to_value(&message).unwrap(), raw);
    }
}
