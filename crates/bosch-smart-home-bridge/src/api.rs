//! Typed REST methods of the controller API.
//!
//! Every getter is generic over the response type: decode into `serde_json::Value` or
//! into your own (or `bshb-model`) types. Identifiers are percent-encoded as path
//! segments.

use reqwest::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::client::{BshcClient, Port};
use crate::error::Result;

const SH: &str = "smarthome";

impl BshcClient {
    /// Controller information (`GET /smarthome/information`): software version, update
    /// state, connectivity.
    pub async fn information<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "information"]).await
    }

    /// Public controller information on port 8446 (`GET /smarthome/public/information`),
    /// available without client certificate and before pairing.
    pub async fn public_information<T: DeserializeOwned>(&self) -> Result<T> {
        self.call_json(
            Port::Public,
            Method::GET,
            &[SH, "public", "information"],
            None::<&()>,
        )
        .await
    }

    /// All devices (`GET /smarthome/devices`).
    pub async fn devices<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "devices"]).await
    }

    /// One device (`GET /smarthome/devices/{deviceId}`).
    pub async fn device<T: DeserializeOwned>(&self, device_id: &str) -> Result<T> {
        self.get(&[SH, "devices", device_id]).await
    }

    /// Services of all devices (`GET /smarthome/services`).
    pub async fn services<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "services"]).await
    }

    /// Services of one device (`GET /smarthome/devices/{deviceId}/services`).
    pub async fn device_services<T: DeserializeOwned>(&self, device_id: &str) -> Result<T> {
        self.get(&[SH, "devices", device_id, "services"]).await
    }

    /// One service of a device (`GET /smarthome/devices/{deviceId}/services/{serviceId}`).
    pub async fn device_service<T: DeserializeOwned>(
        &self,
        device_id: &str,
        service_id: &str,
    ) -> Result<T> {
        self.get(&[SH, "devices", device_id, "services", service_id])
            .await
    }

    /// State of one service
    /// (`GET /smarthome/devices/{deviceId}/services/{serviceId}/state`).
    pub async fn device_service_state<T: DeserializeOwned>(
        &self,
        device_id: &str,
        service_id: &str,
    ) -> Result<T> {
        self.get(&[SH, "devices", device_id, "services", service_id, "state"])
            .await
    }

    /// Changes the state of a service
    /// (`PUT /smarthome/devices/{deviceId}/services/{serviceId}/state`).
    ///
    /// `state` must carry its `@type`, e.g.
    /// `{"@type": "powerSwitchState", "switchState": "ON"}`. Only the fields to change are
    /// needed.
    pub async fn put_device_service_state(
        &self,
        device_id: &str,
        service_id: &str,
        state: &(impl Serialize + ?Sized),
    ) -> Result<()> {
        self.call_json::<serde_json::Value>(
            Port::Api,
            Method::PUT,
            &[SH, "devices", device_id, "services", service_id, "state"],
            Some(state),
        )
        .await
        .map(drop)
    }

    /// Triggers an operation of a service
    /// (`POST /smarthome/devices/{deviceId}/services/{serviceId}/operation/{operation}`),
    /// e.g. `ShutterControl/incrementOpenLevel`.
    ///
    /// Operations with parameters take them as a JSON array of positional arguments.
    /// Available operations per service are listed in `crates/bshb-ha/schema.json`.
    pub async fn device_service_operation<T: DeserializeOwned>(
        &self,
        device_id: &str,
        service_id: &str,
        operation: &str,
        arguments: Option<&(impl Serialize + ?Sized)>,
    ) -> Result<T> {
        self.call_json(
            Port::Api,
            Method::POST,
            &[
                SH,
                "devices",
                device_id,
                "services",
                service_id,
                "operation",
                operation,
            ],
            arguments,
        )
        .await
    }

    /// All rooms (`GET /smarthome/rooms`).
    pub async fn rooms<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "rooms"]).await
    }

    /// One room (`GET /smarthome/rooms/{roomId}`).
    pub async fn room<T: DeserializeOwned>(&self, room_id: &str) -> Result<T> {
        self.get(&[SH, "rooms", room_id]).await
    }

    /// All scenarios (`GET /smarthome/scenarios`).
    pub async fn scenarios<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "scenarios"]).await
    }

    /// Triggers a scenario (`POST /smarthome/scenarios/{scenarioId}/triggers`).
    pub async fn trigger_scenario(&self, scenario_id: &str) -> Result<()> {
        self.post_no_content(&[SH, "scenarios", scenario_id, "triggers"], None::<&()>)
            .await
    }

    /// All messages (`GET /smarthome/messages`).
    pub async fn messages<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "messages"]).await
    }

    /// Deletes messages by id (`POST /smarthome/messages/batchDelete`).
    pub async fn delete_messages(&self, message_ids: &[&str]) -> Result<()> {
        self.post_no_content(&[SH, "messages", "batchDelete"], Some(message_ids))
            .await
    }

    /// State of the intrusion detection system (`GET /smarthome/intrusion/states/system`).
    pub async fn intrusion_system_state<T: DeserializeOwned>(&self) -> Result<T> {
        self.get(&[SH, "intrusion", "states", "system"]).await
    }

    /// Arms the intrusion detection system (`POST /smarthome/intrusion/actions/arm`) with
    /// the given profile, or with the last active profile if `None`.
    ///
    /// Standard profiles: `"0"` full protection, `"1"` partial protection,
    /// `"2"` individual protection.
    pub async fn arm_intrusion_system(&self, profile_id: Option<&str>) -> Result<()> {
        let body = profile_id.map(|id| json!({"@type": "armRequest", "profileId": id}));
        self.post_no_content(&[SH, "intrusion", "actions", "arm"], body.as_ref())
            .await
    }

    /// Disarms the intrusion detection system (`POST /smarthome/intrusion/actions/disarm`).
    pub async fn disarm_intrusion_system(&self) -> Result<()> {
        self.post_no_content(&[SH, "intrusion", "actions", "disarm"], None::<&()>)
            .await
    }

    /// Mutes an active intrusion alarm (`POST /smarthome/intrusion/actions/mute`).
    pub async fn mute_intrusion_system(&self) -> Result<()> {
        self.post_no_content(&[SH, "intrusion", "actions", "mute"], None::<&()>)
            .await
    }

    async fn post_no_content(
        &self,
        segments: &[&str],
        body: Option<&(impl Serialize + ?Sized)>,
    ) -> Result<()> {
        self.call_json::<serde_json::Value>(Port::Api, Method::POST, segments, body)
            .await
            .map(drop)
    }
}
