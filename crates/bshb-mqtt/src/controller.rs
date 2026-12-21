//! Boundary to the controller: snapshots of its configuration and command execution.

use std::future::Future;

use bosch_smart_home_bridge::{BshcClient, Method};
use bshb_ha::Command;
use serde_json::Value;

/// API root of all [`Command`] paths.
const API_ROOT: &str = "/smarthome";

/// Everything the bridge reads from the controller at (re)start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub devices: Vec<Value>,
    pub services: Vec<Value>,
    pub rooms: Vec<Value>,
    pub scenarios: Vec<Value>,
    /// `None` if they could not be read (the previous ones stay).
    pub user_defined_states: Option<Vec<Value>>,
    /// `None` if it could not be read (the previous one stays).
    pub information: Option<Value>,
}

/// Error of a [`Controller`] call.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ControllerError(pub String);

impl From<bosch_smart_home_bridge::Error> for ControllerError {
    fn from(error: bosch_smart_home_bridge::Error) -> Self {
        Self(error.to_string())
    }
}

/// The controller as seen by the bridge engine.
pub trait Controller {
    /// Reads devices, services, rooms, scenarios, user-defined states and information.
    fn snapshot(&self) -> impl Future<Output = Result<Snapshot, ControllerError>> + Send;

    /// Sends one request.
    fn execute(
        &self,
        command: &Command,
    ) -> impl Future<Output = Result<(), ControllerError>> + Send;
}

/// A long-poll result as seen by the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum ControllerEvent {
    /// A (new) subscription: events may have been missed.
    Subscribed,
    /// One event document.
    Event(Value),
    /// A failed poll; the stream retries on its own.
    Error(String),
}

/// User-defined states when reading them failed: none if the controller does not offer
/// them, unknown (keep the previous ones) otherwise.
fn user_defined_states_fallback(error: &bosch_smart_home_bridge::Error) -> Option<Vec<Value>> {
    if matches!(
        error,
        bosch_smart_home_bridge::Error::Http { status: 404, .. }
    ) {
        tracing::debug!(%error, "controller has no user-defined states");
        Some(Vec::new())
    } else {
        tracing::warn!(%error, "cannot read user-defined states");
        None
    }
}

impl Controller for BshcClient {
    async fn snapshot(&self) -> Result<Snapshot, ControllerError> {
        let (devices, services, rooms, scenarios) = tokio::try_join!(
            self.devices::<Vec<Value>>(),
            self.services::<Vec<Value>>(),
            self.rooms::<Vec<Value>>(),
            self.scenarios::<Vec<Value>>(),
        )?;
        let user_defined_states = self
            .request::<Vec<Value>>(
                Method::GET,
                &format!("{API_ROOT}/userdefinedstates"),
                None::<&()>,
            )
            .await
            .map_or_else(|error| user_defined_states_fallback(&error), Some);
        let information = self
            .information::<Value>()
            .await
            .inspect_err(|error| tracing::debug!(%error, "cannot read controller information"))
            .ok();
        Ok(Snapshot {
            devices,
            services,
            rooms,
            scenarios,
            user_defined_states,
            information,
        })
    }

    async fn execute(&self, command: &Command) -> Result<(), ControllerError> {
        let method = match command.method() {
            bshb_ha::Method::Post => Method::POST,
            bshb_ha::Method::Put => Method::PUT,
            bshb_ha::Method::Delete => Method::DELETE,
        };
        let path = format!("{API_ROOT}{}", command.path());
        tracing::debug!(%method, %path, body = ?command.body(), "sending command");
        self.request::<Value>(method, &path, command.body())
            .await
            .map(drop)
            .map_err(Into::into)
    }
}
