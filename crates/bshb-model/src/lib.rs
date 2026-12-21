//! Typed models of the Bosch Smart Home Controller (SHC) local API.
//!
//! Pure crate: no I/O. Service states and other `@type` objects are generated from
//! `crates/bshb-ha/schema.json` by `cargo xtask codegen`; devices, rooms, messages, scenarios,
//! service data and long-poll events are written by hand.
//!
//! # Tolerant reading, strict writing
//!
//! - State fields are `Option`; a field the controller does not send is `None`.
//! - Enums have an `Unknown(String)` fallback and parse case-insensitively; they serialize the
//!   canonical wire value.
//! - Fields the schema does not describe — or whose value does not fit the schema's type — are
//!   kept in each model's `extra` map and written back on serialization.
//! - Unknown service states and `@type`s decode to `Unknown` variants holding the raw JSON
//!   ([`ServiceState::Unknown`], [`Event::Unknown`]).
//!
//! # Reading
//!
//! ```
//! use bshb_model::{BatteryLow, ServiceData, services::ShutterContactState};
//!
//! let data: ServiceData = serde_json::from_str(r#"{
//!     "@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": "hdm:ZigBee:0001",
//!     "state": {"@type": "shutterContactState", "value": "OPEN"},
//!     "faults": {"entries": [{"type": "LOW_BATTERY", "category": "WARNING"}]}
//! }"#)?;
//! let state = data.state_as::<ShutterContactState>().expect("shutter contact state");
//! assert_eq!(state.value.as_ref().map(|v| v.as_str()), Some("OPEN"));
//! assert_eq!(data.low_battery(), Some(BatteryLow::Low));
//! # Ok::<(), serde_json::Error>(())
//! ```
//!
//! # Writing (`PUT` patches)
//!
//! A patch is a state struct with only the fields to change set; `None` fields are not
//! serialized, the `@type` is. Build it with the `with_…` methods or with struct update syntax:
//!
//! ```
//! use bshb_model::services::{PowerSwitchState, PowerSwitchSwitchState};
//!
//! let patch = PowerSwitchState::default().with_switch_state(PowerSwitchSwitchState::On);
//! let same = PowerSwitchState {
//!     switch_state: Some(PowerSwitchSwitchState::On),
//!     ..Default::default()
//! };
//! assert_eq!(patch, same);
//! assert_eq!(
//!     serde_json::to_value(&patch)?,
//!     serde_json::json!({"@type": "powerSwitchState", "switchState": "ON"})
//! );
//! # Ok::<(), serde_json::Error>(())
//! ```
//!
//! Service metadata (writable, operations, per-field access and enum values) is available via
//! [`StateModel::META`], [`ServiceState::meta`] and [`service_meta`].

#[macro_use]
mod wire;

mod device;
mod event;
mod generated;
mod message;
pub mod meta;
mod room;
mod scenario;
mod service_data;

pub use device::{Device, DeviceStatus};
pub use event::Event;
pub use generated::devices::DeviceModel;
pub use generated::services::{SERVICES, ServiceState, service_ids, service_meta};
pub use generated::{devices, services, types};
pub use message::{Message, MessageCode};
pub use meta::{Access, FieldKind, FieldMeta, ServiceMeta, StateModel, TypeModel};
pub use room::Room;
pub use scenario::Scenario;
pub use service_data::{BatteryLow, Fault, FaultCategory, FaultType, Faults, ServiceData};

/// The intrusion detection system state (`GET /intrusion/states/system`, `@type` `systemState`).
pub type IntrusionSystemState = types::SystemState;
