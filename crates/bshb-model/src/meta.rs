//! Schema metadata of services and fields, available at runtime.
//!
//! Every generated service state implements [`StateModel`]; its [`ServiceMeta`] says whether the
//! service accepts a `PUT`, which operations it offers and how each field may be accessed.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ServiceState;

/// How a field may be accessed, as recorded in the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    /// Read-only: reported by the controller, ignored or rejected in a `PUT`.
    Read,
    /// Readable and writable via `PUT`.
    ReadWrite,
    /// The schema does not say.
    Unspecified,
}

impl Access {
    /// Whether a `PUT` may set the field (`ReadWrite` or `Unspecified`).
    pub fn may_write(self) -> bool {
        !matches!(self, Self::Read)
    }
}

/// The JSON shape of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldKind {
    /// A string.
    String,
    /// An integer.
    Integer,
    /// A number (integer or floating point).
    Number,
    /// A boolean.
    Boolean,
    /// A string from a fixed set of values.
    Enum {
        /// The values known to the schema.
        values: &'static [&'static str],
    },
    /// A JSON object.
    Object {
        /// The `@type` model the object is decoded as, if the schema names one.
        type_name: Option<&'static str>,
    },
    /// A JSON array.
    Array,
}

/// Metadata of one field of a state or type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldMeta {
    /// Wire name of the field (exactly as the controller sends it).
    pub name: &'static str,
    /// JSON shape of the field.
    pub kind: FieldKind,
    /// How the field may be accessed.
    pub access: Access,
}

/// Metadata of a device service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ServiceMeta {
    /// Service id, e.g. `PowerSwitch` (the `id` of a `DeviceServiceData`).
    pub id: &'static str,
    /// `@type` of the service state, e.g. `powerSwitchState`; not always derived from the
    /// service id, and unknown for some services.
    pub state_type: Option<&'static str>,
    /// Whether the state may be changed with a `PUT`.
    pub writable: bool,
    /// Fields of the state.
    pub fields: &'static [FieldMeta],
    /// Operations the service offers (`POST …/services/{id}/state/{operation}`).
    pub operations: &'static [&'static str],
}

impl ServiceMeta {
    /// Looks up a field by its wire name.
    pub fn field(&self, name: &str) -> Option<&'static FieldMeta> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// A generated service state type.
///
/// A state value doubles as a `PUT` patch: only the fields that are `Some` are sent.
pub trait StateModel:
    Clone + Default + Serialize + DeserializeOwned + Into<ServiceState> + std::fmt::Debug
{
    /// Schema metadata of the service.
    const META: &'static ServiceMeta;

    /// The state inside `state`, if it is a state of this service.
    fn from_service_state(state: &ServiceState) -> Option<&Self>;
}

/// A generated model of another `@type` object (see [`crate::types`]).
pub trait TypeModel: Clone + Default + Serialize + DeserializeOwned + std::fmt::Debug {
    /// The `@type` of the object.
    const TYPE_NAME: &'static str;
    /// Fields of the object.
    const FIELDS: &'static [FieldMeta];
}

/// Serializes a [`TypeModel`] with its `@type`, e.g. for a request body.
///
/// The models themselves only write an `@type` they received, because nested objects usually
/// come without one; top-level objects need it.
#[derive(Debug, Clone, Copy)]
pub struct Tagged<'a, T: TypeModel>(pub &'a T);

impl<T: TypeModel> Serialize for Tagged<'_, T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serde_json::to_value(self.0).map_err(serde::ser::Error::custom)?;
        if let serde_json::Value::Object(map) = &mut value {
            map.entry(crate::wire::TYPE_KEY)
                .or_insert_with(|| serde_json::Value::String(T::TYPE_NAME.to_owned()));
        }
        value.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: ServiceMeta = ServiceMeta {
        id: "Demo",
        state_type: Some("demoState"),
        writable: true,
        fields: &[
            FieldMeta {
                name: "a",
                kind: FieldKind::String,
                access: Access::Read,
            },
            FieldMeta {
                name: "b",
                kind: FieldKind::Boolean,
                access: Access::ReadWrite,
            },
        ],
        operations: &[],
    };

    #[test]
    fn looks_up_fields_by_wire_name() {
        assert_eq!(META.field("b").map(|f| f.kind), Some(FieldKind::Boolean));
        assert!(META.field("c").is_none());
    }

    #[test]
    fn read_only_fields_may_not_be_written() {
        assert!(!Access::Read.may_write());
        assert!(Access::ReadWrite.may_write());
        assert!(Access::Unspecified.may_write());
    }
}
