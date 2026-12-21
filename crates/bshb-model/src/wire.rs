//! Tolerant (de)serialization runtime shared by the hand-written and the generated models.
//!
//! Decoding goes through a [`serde_json::Value`]: known fields are taken out of the object one
//! by one, a value that does not fit its field is left in the object, and whatever remains ends
//! up in the model's `extra` map. Decoding an object therefore never fails because of a single
//! odd field, and nothing the controller sent is lost.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Key of the type discriminator in every controller object.
pub(crate) const TYPE_KEY: &str = "@type";

/// Why a model could not be decoded at all.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum DecodeError {
    /// The value is not a JSON object.
    #[error("expected a JSON object for `{0}`")]
    NotAnObject(&'static str),
    /// A field the model cannot do without is missing or has the wrong type.
    #[error("missing or invalid field `{field}` in `{model}`")]
    Field {
        /// Model being decoded.
        model: &'static str,
        /// Wire name of the field.
        field: &'static str,
    },
    /// The `@type` is not one the target type knows.
    #[error("unknown `@type` {0:?}")]
    UnknownType(Option<String>),
}

/// Takes the known fields out of a JSON object, leaving misfits in place.
#[derive(Debug)]
pub(crate) struct Reader {
    model: &'static str,
    map: Map<String, Value>,
}

impl Reader {
    /// Starts reading an object; `model` names the model in errors.
    pub(crate) fn from_map(map: Map<String, Value>, model: &'static str) -> Self {
        Self { model, map }
    }

    /// Takes an optional field. `null` counts as absent; a value of the wrong type stays in the
    /// object (and so ends up in `extra`).
    pub(crate) fn take<T: DeserializeOwned>(&mut self, key: &str) -> Option<T> {
        self.take_with(key, |value| T::deserialize(value).ok())
    }

    /// Takes an optional integer field; integral floats such as `17.0` are accepted.
    pub(crate) fn take_int(&mut self, key: &str) -> Option<i64> {
        self.take_with(key, |value| {
            value.as_i64().or_else(|| {
                value
                    .as_f64()
                    .filter(|f| f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15)
                    .map(|f| {
                        #[expect(
                            clippy::cast_possible_truncation,
                            reason = "checked to be integral and in range"
                        )]
                        let int = f as i64;
                        int
                    })
            })
        })
    }

    /// Takes a list field element by element. A missing or `null` value yields an empty list;
    /// a non-list yields an empty list and stays in the object; elements that do not fit are
    /// skipped and the original list stays in the object (and wins on serialization, see
    /// [`Writer::put_vec`]).
    pub(crate) fn take_vec<T: DeserializeOwned>(&mut self, key: &str) -> Vec<T> {
        let Some(value) = self.map.remove(key) else {
            return Vec::new();
        };
        let Value::Array(items) = &value else {
            if !value.is_null() {
                self.map.insert(key.to_owned(), value);
            }
            return Vec::new();
        };
        let decoded: Vec<T> = items
            .iter()
            .filter_map(|item| T::deserialize(item).ok())
            .collect();
        if decoded.len() != items.len() {
            self.map.insert(key.to_owned(), value);
        }
        decoded
    }

    /// Takes a field the model cannot do without.
    pub(crate) fn take_required<T: DeserializeOwned>(
        &mut self,
        key: &'static str,
    ) -> Result<T, DecodeError> {
        self.take(key).ok_or(DecodeError::Field {
            model: self.model,
            field: key,
        })
    }

    /// Removes and returns the `@type` discriminator.
    pub(crate) fn take_type(&mut self) -> Option<Value> {
        self.map.remove(TYPE_KEY)
    }

    /// Everything that was not taken.
    pub(crate) fn into_extra(self) -> Map<String, Value> {
        self.map
    }

    fn take_with<T>(&mut self, key: &str, convert: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let value = self.map.remove(key)?;
        if value.is_null() {
            return None;
        }
        let converted = convert(&value);
        if converted.is_none() {
            self.map.insert(key.to_owned(), value);
        }
        converted
    }
}

/// Builds the JSON object of a model: `extra` first, then `@type`, then the set fields.
#[derive(Debug)]
pub(crate) struct Writer {
    map: Map<String, Value>,
    error: Option<serde_json::Error>,
}

impl Writer {
    /// Starts from a copy of `extra`; `type_name` (if any) overrides an `@type` kept there.
    pub(crate) fn new(extra: &Map<String, Value>, type_name: Option<&str>) -> Self {
        let mut map = extra.clone();
        if let Some(type_name) = type_name {
            map.insert(TYPE_KEY.to_owned(), Value::String(type_name.to_owned()));
        }
        Self { map, error: None }
    }

    /// Writes an optional field; `None` is skipped.
    pub(crate) fn put<T: Serialize + ?Sized>(&mut self, key: &str, value: Option<&T>) {
        if let Some(value) = value {
            self.put_value(key, value);
        }
    }

    /// Writes a field unconditionally.
    pub(crate) fn put_value<T: Serialize + ?Sized>(&mut self, key: &str, value: &T) {
        match serde_json::to_value(value) {
            Ok(value) => {
                self.map.insert(key.to_owned(), value);
            }
            Err(error) => {
                self.error.get_or_insert(error);
            }
        }
    }

    /// Writes a list field, unless `extra` already holds a value for the key: that is the
    /// original value, kept because it did not fit (see [`Reader::take_vec`]), and it wins.
    pub(crate) fn put_vec<T: Serialize>(&mut self, key: &str, value: &[T]) {
        if !self.map.contains_key(key) {
            self.put_value(key, value);
        }
    }

    /// The finished object, or the first error that occurred while writing it.
    pub(crate) fn into_map(self) -> Result<Map<String, Value>, serde_json::Error> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.map),
        }
    }

    /// Serializes the finished object.
    pub(crate) fn serialize<S: serde::Serializer>(self, serializer: S) -> Result<S::Ok, S::Error> {
        self.into_map()
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }
}

/// Deserializes a JSON object and builds a model from it with `build`.
pub(crate) fn deserialize_object<'de, D, T>(
    deserializer: D,
    model: &'static str,
    build: impl FnOnce(Map<String, Value>) -> Result<T, DecodeError>,
) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Value::deserialize(deserializer)? {
        Value::Object(map) => build(map).map_err(serde::de::Error::custom),
        _ => Err(serde::de::Error::custom(DecodeError::NotAnObject(model))),
    }
}

/// Defines a string enum with an `Unknown(String)` fallback, case-insensitive parsing and
/// canonical serialization.
macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident => $wire:literal, )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        $vis enum $name {
            $( $(#[$vmeta])* $variant, )*
            /// A value this version of the schema does not know, kept verbatim.
            Unknown(::std::string::String),
        }

        impl $name {
            /// All values known to the schema.
            pub const KNOWN: &'static [Self] = &[$(Self::$variant,)*];

            /// Wire values of [`Self::KNOWN`], in the same order.
            pub const WIRE_VALUES: &'static [&'static str] = &[$($wire,)*];

            /// Parses a wire value, ignoring ASCII case; unknown values become `Unknown`.
            pub fn parse(value: &str) -> Self {
                $( if value.eq_ignore_ascii_case($wire) { return Self::$variant; } )*
                Self::Unknown(value.to_owned())
            }

            /// The canonical wire value (an unknown value as received).
            pub fn as_str(&self) -> &str {
                match self {
                    $( Self::$variant => $wire, )*
                    Self::Unknown(value) => value,
                }
            }

            /// Whether this is a value the schema does not know.
            pub fn is_unknown(&self) -> bool {
                matches!(self, Self::Unknown(_))
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = ::std::convert::Infallible;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Ok(Self::parse(value))
            }
        }

        impl ::std::convert::From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::parse(value)
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct Visitor;

                impl ::serde::de::Visitor<'_> for Visitor {
                    type Value = $name;

                    fn expecting(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                        f.write_str(concat!("a string value of ", stringify!($name)))
                    }

                    fn visit_str<E: ::serde::de::Error>(self, value: &str) -> Result<$name, E> {
                        Ok($name::parse(value))
                    }
                }

                deserializer.deserialize_str(Visitor)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use demo::Mode;

    fn reader(value: Value) -> Reader {
        match value {
            Value::Object(map) => Reader::from_map(map, "thing"),
            other => panic!("not an object: {other}"),
        }
    }

    mod demo {
        #![expect(unreachable_pub, reason = "the macro makes the items public")]

        string_enum! {
            /// Test enum.
            pub enum Mode {
                /// On.
                On => "ON",
                /// Off.
                Off => "OFF",
                /// The wire value `UNKNOWN`.
                UnknownValue => "UNKNOWN",
            }
        }
    }

    #[test]
    fn enum_parses_case_insensitively() {
        assert_eq!(Mode::parse("on"), Mode::On);
        assert_eq!(Mode::parse("Off"), Mode::Off);
        assert_eq!(Mode::parse("unknown"), Mode::UnknownValue);
    }

    #[test]
    fn enum_keeps_unknown_values_verbatim() {
        let mode = Mode::parse("Standby");
        assert_eq!(mode, Mode::Unknown("Standby".to_owned()));
        assert!(mode.is_unknown());
        assert_eq!(mode.as_str(), "Standby");
        assert_eq!(serde_json::to_value(&mode).unwrap(), json!("Standby"));
    }

    #[test]
    fn enum_serializes_canonical_wire_value() {
        let mode: Mode = serde_json::from_value(json!("on")).unwrap();
        assert_eq!(serde_json::to_value(&mode).unwrap(), json!("ON"));
        assert_eq!(mode.to_string(), "ON");
        assert_eq!("off".parse::<Mode>(), Ok(Mode::Off));
        assert_eq!(Mode::from("OFF"), Mode::Off);
    }

    #[test]
    fn enum_lists_known_values() {
        assert_eq!(Mode::KNOWN, &[Mode::On, Mode::Off, Mode::UnknownValue]);
        assert_eq!(Mode::WIRE_VALUES, &["ON", "OFF", "UNKNOWN"]);
        assert!(!Mode::On.is_unknown());
    }

    #[test]
    fn enum_rejects_non_strings() {
        assert!(serde_json::from_value::<Mode>(json!(1)).is_err());
    }

    #[test]
    fn reader_takes_fields_and_keeps_misfits() {
        let mut reader = reader(json!({"@type": "x", "a": "text", "b": 3, "c": null, "d": 1}));
        assert_eq!(reader.take::<String>("a"), Some("text".to_owned()));
        // `b` is a number, not a string: it stays in the object.
        assert_eq!(reader.take::<String>("b"), None);
        assert_eq!(reader.take::<String>("c"), None);
        assert_eq!(reader.take::<String>("missing"), None);
        assert_eq!(reader.take_type(), Some(json!("x")));
        let extra = reader.into_extra();
        assert_eq!(
            serde_json::Value::Object(extra),
            json!({"b": 3, "d": 1}),
            "misfits and unread fields are kept, nulls and @type are not"
        );
    }

    #[test]
    fn reader_accepts_integral_floats_as_integers() {
        let mut reader = reader(json!({"a": 17.0, "b": 17.5, "c": 4, "d": "4"}));
        assert_eq!(reader.take_int("a"), Some(17));
        assert_eq!(reader.take_int("b"), None);
        assert_eq!(reader.take_int("c"), Some(4));
        assert_eq!(reader.take_int("d"), None);
        assert_eq!(
            serde_json::Value::Object(reader.into_extra()),
            json!({"b": 17.5, "d": "4"})
        );
    }

    #[test]
    fn reader_requires_required_fields() {
        let mut reader = reader(json!({"id": 5}));
        let err = reader.take_required::<String>("id").unwrap_err();
        assert_eq!(err.to_string(), "missing or invalid field `id` in `thing`");
    }

    #[test]
    fn reader_takes_lists_tolerantly() {
        let mut reader = reader(json!({"a": ["x"], "b": "y", "d": ["x", 1, "z"]}));
        assert_eq!(reader.take_vec::<String>("a"), vec!["x".to_owned()]);
        assert_eq!(reader.take_vec::<String>("b"), Vec::<String>::new());
        assert_eq!(reader.take_vec::<String>("c"), Vec::<String>::new());
        // Elements that fit are kept; the original list stays in `extra`.
        assert_eq!(
            reader.take_vec::<String>("d"),
            vec!["x".to_owned(), "z".to_owned()]
        );
        assert_eq!(
            serde_json::Value::Object(reader.into_extra()),
            json!({"b": "y", "d": ["x", 1, "z"]})
        );
    }

    #[test]
    fn writer_keeps_misfit_lists() {
        let mut extra = serde_json::Map::new();
        extra.insert("a".to_owned(), json!("odd"));
        let mut writer = Writer::new(&extra, None);
        writer.put_vec("a", &Vec::<String>::new());
        writer.put_vec("b", &["x"]);
        writer.put_vec("c", &Vec::<String>::new());
        assert_eq!(
            serde_json::Value::Object(writer.into_map().unwrap()),
            json!({"a": "odd", "b": ["x"], "c": []})
        );
    }

    #[test]
    fn writer_writes_type_fields_and_extra() {
        let mut extra = serde_json::Map::new();
        extra.insert("z".to_owned(), json!(true));
        extra.insert("a".to_owned(), json!("from extra"));
        let mut writer = Writer::new(&extra, Some("thing"));
        writer.put("a", Some(&"field"));
        writer.put::<String>("b", None);
        writer.put_value("c", &vec![1, 2]);
        assert_eq!(
            serde_json::Value::Object(writer.into_map().unwrap()),
            json!({"@type": "thing", "a": "field", "c": [1, 2], "z": true})
        );
    }

    #[test]
    fn writer_reports_serialization_errors() {
        struct Failing;
        impl Serialize for Failing {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("boom"))
            }
        }
        let mut writer = Writer::new(&serde_json::Map::new(), None);
        writer.put_value("a", &Failing);
        assert_eq!(writer.into_map().unwrap_err().to_string(), "boom");
    }

    #[test]
    fn deserialize_object_rejects_non_objects() {
        let err = deserialize_object(json!(1), "thing", |_| Ok(())).unwrap_err();
        assert_eq!(err.to_string(), "expected a JSON object for `thing`");
    }

    #[test]
    fn writer_without_type_keeps_extra_type() {
        let mut extra = serde_json::Map::new();
        extra.insert("@type".to_owned(), json!("observed"));
        let writer = Writer::new(&extra, None);
        assert_eq!(
            serde_json::Value::Object(writer.into_map().unwrap()),
            json!({"@type": "observed"})
        );
    }
}
