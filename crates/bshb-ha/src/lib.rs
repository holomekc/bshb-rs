//! Maps Bosch Smart Home Controller (SHC) devices and services to Home Assistant entities.
//!
//! Pure crate: no I/O, no MQTT, no Python. One mapping is shared by the MQTT bridge (HA MQTT
//! discovery) and the native Home Assistant integration. Inputs are the JSON documents of the
//! SHC API (`/devices`, `/services`, `/rooms`, …); API facts (enum values, writable fields,
//! state `@type`s, operations, endpoints) come from `crates/bshb-ha/schema.json`.
//!
//! - [`ha_device`] / [`controller_device`]: device registry entries.
//! - [`entities`]: entity descriptions of a device; [`scenario_entities`] and
//!   [`user_defined_state_entities`] for controller-level entities.
//! - [`value`]: current value of an entity from its device's [`ServiceStates`];
//!   [`expires_at`]: when a time-dependent value (motion hold) changes on its own.
//! - [`command`]: SHC requests for a Home Assistant command.
//! - [`system_entities`], [`SystemStates`], [`repair_issues`], [`device_triggers`]:
//!   controller-level features beyond device services (see the
//!   `system` module docs on [`SystemStates`], [`system_sources`] and [`device_sources`]).
//! - `translations/<language>.json` (14 languages): entity names and enum states, also
//!   available through [`entity_name`], [`state_label`] and [`display_name`].
//! - [`object_id`]: language-independent (English) entity ids, carried as
//!   [`EntityDescription::object_id`] by consumers that know the device.

mod alarm;
mod climate;
mod command;
mod controller;
mod cover;
mod device;
mod entities;
mod event;
mod light;
mod model;
mod object_id;
mod schema;
mod spec;
mod states;
mod system;
mod translations;
mod value;

pub use command::command;
pub use controller::{scenario_entities, user_defined_state_entities, user_defined_state_key};
pub use device::{CONTROLLER_MODEL, HaDevice, controller_device, ha_device, is_available};
pub use entities::entities;
pub use model::{
    AlarmState, ClimateValue, ColorMode, Command, CommandError, CoverState, CoverValue,
    EntityCategory, EntityDescription, EventValue, Features, HaCommand, HaValue, HvacAction,
    HvacMode, LightOn, LightValue, Method, Platform, StateClass, UpdateValue,
};
pub use object_id::object_id;
pub use states::ServiceStates;
pub use system::{
    DeviceTrigger, IssueSeverity, RepairIssue, SystemSource, SystemStates, attributes,
    device_source_after, device_sources, device_triggers, refresh_after, repair_issues,
    system_entities, system_sources,
};
pub use translations::{Language, display_name, entity_name, state_label};
pub use value::{expires_at, value};

#[cfg(test)]
mod coverage_tests;
