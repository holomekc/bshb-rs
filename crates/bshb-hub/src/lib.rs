//! A live view of a Bosch Smart Home Controller (SHC) as Home Assistant devices and entities.
//!
//! [`Hub::connect`] loads devices, services, rooms, scenarios and user-defined states;
//! [`Hub::snapshot`] describes them with the `bshb-ha` mapping. [`Hub::start`] follows the
//! controller's event feed, keeps the cached documents current and reports which entities
//! changed; [`Hub::value`] computes an entity's current value and [`Hub::command`] sends the
//! requests of a Home Assistant command.
//!
//! The controller is behind the [`Controller`] trait: [`ShcController`] talks to a real one
//! through `bosch-smart-home-bridge`, `testing::FakeController` (feature `testing`) is an
//! in-memory one for tests.

mod controller;
mod hub;
mod installation;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use controller::{BoxFuture, Controller, ControllerError, EventFeed, FeedItem, ShcController};
pub use hub::{Hub, HubConfig, HubError, Update};
pub use installation::{Applied, Documents, Installation, Snapshot};
