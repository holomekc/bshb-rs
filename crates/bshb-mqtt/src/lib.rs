//! Bridge between the Bosch Smart Home Controller (SHC) and MQTT with Home Assistant MQTT
//! discovery.
//!
//! - [`engine::Engine`]: renders the `bshb-hub` view of the controller (discovery, states,
//!   attributes, availability, device triggers) and routes commands. Talks to the outside
//!   only through [`bshb_hub::Controller`] and [`mqtt::Publisher`].
//! - [`discovery`], [`state`], [`command`]: Home Assistant MQTT payloads; the entity mapping
//!   itself comes from `bshb-ha`.
//! - [`topics`]: topic layout.
//! - [`config`], [`pairing`], [`daemon`]: configuration, client certificate and the binary.

pub mod command;
pub mod config;
pub mod daemon;
pub mod discovery;
pub mod engine;
pub mod mqtt;
pub mod pairing;
pub mod state;
pub mod topics;
