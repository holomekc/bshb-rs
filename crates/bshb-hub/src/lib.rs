//! A live view of a Bosch Smart Home Controller (SHC) as Home Assistant devices and entities.
//!
//! [`Hub::connect`] loads devices, services, rooms, scenarios, user-defined states and the
//! `bshb-ha` system sources (absent features answer 404 and simply yield no entities);
//! [`Hub::snapshot`] describes them with the `bshb-ha` mapping. [`Hub::start`] follows the
//! controller's event feed, keeps the cached documents current and reports which entities
//! changed (system sources without events are re-read periodically, time-dependent values such
//! as the motion hold time expire on a timer); [`Hub::value`] and
//! [`Hub::attributes`] compute an entity's current state, [`Hub::command`] sends the requests
//! of a Home Assistant command, [`Hub::repair_issues`] / [`Hub::fix_issue`] cover controller
//! messages and [`Hub::device_triggers`] key-press triggers.
//!
//! The controller is behind the [`Controller`] trait: [`ShcController`] talks to a real one
//! through `bosch-smart-home-bridge`, `testing::FakeController` (feature `testing`) is an
//! in-memory one for tests.

mod clock;
mod controller;
mod hub;
mod installation;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use controller::{BoxFuture, Controller, ControllerError, EventFeed, FeedItem, ShcController};
pub use hub::{Hub, HubConfig, HubError, Update};
pub use installation::{Applied, Documents, Installation, Snapshot};
