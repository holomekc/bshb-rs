//! Maps Bosch Smart Home Controller (SHC) devices and services to Home Assistant entities.
//!
//! Pure crate: no I/O, no MQTT, no Python. One mapping is shared by the MQTT bridge (HA MQTT
//! discovery) and the native Home Assistant integration. Inputs are the JSON documents of the
//! SHC API (`/devices`, `/services`, `/rooms`, …); API facts come from `schema/schema.json`.

mod device;
mod model;
mod schema;
mod states;

pub use device::{CONTROLLER_MODEL, HaDevice, controller_device, ha_device, is_available};
pub use model::{
    AlarmState, ClimateValue, ColorMode, Command, CommandError, CoverState, CoverValue,
    EntityCategory, EntityDescription, EventValue, Features, HaCommand, HaValue, HvacAction,
    HvacMode, LightOn, LightValue, Method, Platform, StateClass,
};
pub use states::ServiceStates;
