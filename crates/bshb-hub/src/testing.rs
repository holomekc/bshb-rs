//! An in-memory controller for tests of code that uses the hub.
//!
//! Serves the documents it was created with (system sources from [`Documents::system`];
//! others answer 404), records every `POST`/`PUT`/`DELETE`, applies state changes like the
//! controller (a `PUT …/state` merges into the service state, a `PUT` of a system resource
//! replaces it; both are pushed as events) and lets the test push events, drop the
//! subscription, go offline or revoke the pairing.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use bshb_ha::{Method, SystemStates, system_sources};
use futures_core::Stream;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

use crate::controller::{BoxFuture, Controller, ControllerError, EventFeed, FeedItem};
use crate::installation::Documents;

/// A request the fake received.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub body: Option<Value>,
}

#[derive(Debug)]
struct State {
    documents: Documents,
    public_information: Value,
    reachable: bool,
    paired: bool,
    apply_commands: bool,
    system_password: String,
    /// Pairing attempts that fail before the button counts as pressed.
    presses_needed: u32,
    requests: Vec<Request>,
    feeds: Vec<mpsc::UnboundedSender<FeedItem>>,
    /// `GET` errors by absolute path.
    failures: BTreeMap<String, ControllerError>,
}

/// An in-memory controller. Cheap to clone; clones share the state.
#[derive(Debug, Clone)]
pub struct FakeController {
    state: Arc<Mutex<State>>,
}

impl FakeController {
    /// A paired, reachable controller serving `documents`.
    pub fn new(documents: Documents) -> Self {
        let mac = documents
            .devices
            .iter()
            .find_map(|d| d.get("rootDeviceId").and_then(Value::as_str))
            .unwrap_or("00-00-00-00-00-00")
            .to_owned();
        Self {
            state: Arc::new(Mutex::new(State {
                documents,
                public_information: json!({
                    "apiVersions": ["3.12"],
                    "shcIpAddress": "192.0.2.10",
                    "macAddress": mac,
                    "shcGeneration": "SHC_2",
                    "softwareUpdateState": {
                        "@type": "softwareUpdateState",
                        "swUpdateState": "NO_UPDATE_AVAILABLE",
                        "swInstalledVersion": "10.0.0"
                    }
                }),
                reachable: true,
                paired: true,
                apply_commands: true,
                system_password: "system-password".to_owned(),
                presses_needed: 0,
                requests: Vec::new(),
                feeds: Vec::new(),
                failures: BTreeMap::new(),
            })),
        }
    }

    /// Whether both handles share one controller.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The document of `GET /public/information` (no client certificate needed).
    pub fn public_information(&self) -> Result<Value, ControllerError> {
        let state = self.state();
        if !state.reachable {
            return Err(unreachable());
        }
        Ok(state.public_information.clone())
    }

    pub fn set_public_information(&self, value: Value) {
        self.state().public_information = value;
    }

    /// The system password pairing expects, and how many attempts fail before the button
    /// counts as pressed.
    pub fn set_pairing(&self, system_password: &str, presses_needed: u32) {
        let mut state = self.state();
        system_password.clone_into(&mut state.system_password);
        state.presses_needed = presses_needed;
    }

    /// Pairs like the real client: up to `attempts` tries, `delay` apart. A wrong system
    /// password fails every attempt.
    pub async fn pair(
        &self,
        system_password: &str,
        attempts: u32,
        delay: Duration,
    ) -> Result<(), ControllerError> {
        let mut attempt = 1;
        loop {
            let result = {
                let mut state = self.state();
                if !state.reachable {
                    Err(unreachable())
                } else if state.system_password != system_password {
                    Err(ControllerError::NotPaired(
                        "wrong system password".to_owned(),
                    ))
                } else if state.presses_needed > 0 {
                    state.presses_needed -= 1;
                    Err(ControllerError::NotPaired(
                        "pairing mode is not active".to_owned(),
                    ))
                } else {
                    state.paired = true;
                    Ok(())
                }
            };
            match result {
                Err(_) if attempt < attempts.max(1) => {
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                }
                other => return other,
            }
        }
    }

    /// Takes the controller off or back on the network. Going offline fails the feeds;
    /// coming back resubscribes them.
    pub fn set_reachable(&self, reachable: bool) {
        let mut state = self.state();
        state.reachable = reachable;
        let item = if reachable {
            FeedItem::Subscribed
        } else {
            FeedItem::Error(unreachable())
        };
        broadcast(&mut state, &item);
    }

    /// Revokes or restores the pairing: unpaired, every request fails with
    /// [`ControllerError::NotPaired`].
    pub fn set_paired(&self, paired: bool) {
        let mut state = self.state();
        state.paired = paired;
        if !paired {
            broadcast(&mut state, &FeedItem::Error(not_paired()));
        }
    }

    pub fn is_paired(&self) -> bool {
        self.state().paired
    }

    /// Whether `PUT …/state` and user-defined state changes are applied and pushed.
    pub fn set_apply_commands(&self, apply: bool) {
        self.state().apply_commands = apply;
    }

    /// Applies an event to the served documents and pushes it to every feed.
    pub fn push_event(&self, event: Value) {
        let mut state = self.state();
        apply(&mut state.documents, &event);
        broadcast(&mut state, &FeedItem::Event(event));
    }

    /// Pushes an error to every feed, as when a poll fails.
    pub fn push_error(&self, error: ControllerError) {
        broadcast(&mut self.state(), &FeedItem::Error(error));
    }

    /// Tells every feed it subscribed anew, as after a controller restart.
    pub fn resubscribe(&self) {
        broadcast(&mut self.state(), &FeedItem::Subscribed);
    }

    /// Replaces the state of a service without pushing an event (seen after a refresh).
    pub fn set_service_state(&self, device_id: &str, service_id: &str, state: Value) {
        let mut guard = self.state();
        let services = &mut guard.documents.services;
        if let Some(service) = services
            .iter_mut()
            .find(|s| is_service(s, device_id, service_id))
        {
            service["state"] = state;
        } else {
            services.push(json!({"@type": "DeviceServiceData", "id": service_id, "deviceId": device_id, "state": state}));
        }
    }

    /// Sets (`Some`) or removes (`None`: 404) the document of a system source without
    /// pushing an event (seen when the hub re-reads it).
    pub fn set_system_document(&self, path: &str, document: Option<Value>) {
        let system = &mut self.state().documents.system;
        match document {
            Some(document) => system.insert(path.to_owned(), document),
            None => system.remove(path),
        };
    }

    /// Makes `GET path` (relative to `/smarthome`) fail with `error` (`None`: answer again).
    pub fn fail_get(&self, path: &str, error: Option<ControllerError>) {
        let failures = &mut self.state().failures;
        let path = format!("/smarthome{path}");
        match error {
            Some(error) => failures.insert(path, error),
            None => failures.remove(&path),
        };
    }

    /// Requests received so far (`POST`, `PUT` and `DELETE`).
    pub fn requests(&self) -> Vec<Request> {
        self.state().requests.clone()
    }

    pub fn clear_requests(&self) {
        self.state().requests.clear();
    }

    /// Number of feeds currently subscribed.
    pub fn subscribers(&self) -> usize {
        let mut state = self.state();
        state.feeds.retain(|feed| !feed.is_closed());
        state.feeds.len()
    }

    fn check(state: &State) -> Result<(), ControllerError> {
        if !state.reachable {
            Err(unreachable())
        } else if !state.paired {
            Err(not_paired())
        } else {
            Ok(())
        }
    }
}

impl Controller for FakeController {
    fn get<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Value, ControllerError>> {
        let result = {
            let state = self.state();
            Self::check(&state).and_then(|()| {
                if let Some(error) = state.failures.get(path) {
                    return Err(error.clone());
                }
                let docs = &state.documents;
                Ok(match path {
                    "/smarthome/devices" => Value::from(docs.devices.clone()),
                    "/smarthome/services" => Value::from(docs.services.clone()),
                    "/smarthome/rooms" => Value::from(docs.rooms.clone()),
                    "/smarthome/scenarios" => Value::from(docs.scenarios.clone()),
                    "/smarthome/userdefinedstates" => Value::from(docs.user_defined_states.clone()),
                    "/smarthome/information" => docs.information.clone().ok_or(not_found())?,
                    _ => path
                        .strip_prefix("/smarthome")
                        .and_then(|path| docs.system.get(path))
                        .cloned()
                        .ok_or(not_found())?,
                })
            })
        };
        Box::pin(async move { result })
    }

    fn send<'a>(
        &'a self,
        method: Method,
        path: &'a str,
        body: Option<&'a Value>,
    ) -> BoxFuture<'a, Result<(), ControllerError>> {
        let result = {
            let mut state = self.state();
            Self::check(&state).map(|()| {
                state.requests.push(Request {
                    method,
                    path: path.to_owned(),
                    body: body.cloned(),
                });
                if state.apply_commands
                    && let Some(event) = command_event(&state.documents, method, path, body)
                {
                    apply(&mut state.documents, &event);
                    broadcast(&mut state, &FeedItem::Event(event));
                }
            })
        };
        Box::pin(async move { result })
    }

    fn feed(&self) -> Box<dyn EventFeed> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut state = self.state();
        let first = match Self::check(&state) {
            Ok(()) => FeedItem::Subscribed,
            Err(error) => FeedItem::Error(error),
        };
        let _ = tx.send(first);
        state.feeds.push(tx);
        Box::new(FakeFeed(rx))
    }
}

struct FakeFeed(mpsc::UnboundedReceiver<FeedItem>);

impl Stream for FakeFeed {
    type Item = FeedItem;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<FeedItem>> {
        self.0.poll_recv(cx)
    }
}

impl EventFeed for FakeFeed {
    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

fn broadcast(state: &mut State, item: &FeedItem) {
    state.feeds.retain(|feed| feed.send(item.clone()).is_ok());
}

fn unreachable() -> ControllerError {
    ControllerError::Unreachable("the fake controller is offline".to_owned())
}

fn not_paired() -> ControllerError {
    ControllerError::NotPaired("the fake controller does not know the certificate".to_owned())
}

fn not_found() -> ControllerError {
    ControllerError::Http {
        status: 404,
        code: Some("ENTITY_NOT_FOUND".to_owned()),
    }
}

fn is_service(service: &Value, device_id: &str, service_id: &str) -> bool {
    service.get("deviceId").and_then(Value::as_str) == Some(device_id)
        && service.get("id").and_then(Value::as_str) == Some(service_id)
}

/// The event the controller would push after a state change.
fn command_event(
    docs: &Documents,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Option<Value> {
    let decoded: Vec<String> = path
        .strip_prefix("/smarthome/")?
        .split('/')
        .map(decode)
        .collect();
    let segments: Vec<&str> = decoded.iter().map(String::as_str).collect();
    match (method, segments.as_slice(), body) {
        (
            Method::Put,
            ["devices", device, "services", service, "state"],
            Some(Value::Object(fields)),
        ) => {
            let mut service_doc = docs
                .services
                .iter()
                .find(|s| is_service(s, device, service))
                .cloned()
                .unwrap_or_else(
                    || json!({"@type": "DeviceServiceData", "id": service, "deviceId": device}),
                );
            let mut state = service_doc
                .get("state")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(Map::new);
            for (key, value) in fields {
                state.insert(key.clone(), value.clone());
            }
            service_doc["state"] = Value::Object(state);
            service_doc["@type"] = json!("DeviceServiceData");
            Some(service_doc)
        }
        // A system resource written as a whole comes back as its event.
        (Method::Put, _, Some(body @ Value::Object(fields)))
            if fields.contains_key("@type")
                && system_sources()
                    .iter()
                    .any(|s| path.starts_with(&format!("/smarthome{}", s.path))) =>
        {
            Some(body.clone())
        }
        (Method::Put, ["userdefinedstates", id, "state"], Some(Value::Bool(on))) => {
            let mut doc = docs
                .user_defined_states
                .iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(id))
                .cloned()?;
            doc["state"] = json!(on);
            Some(doc)
        }
        _ => None,
    }
}

/// Applies an event to the served documents, so a refresh sees it.
fn apply(documents: &mut Documents, event: &Value) {
    let id = event.get("id").and_then(Value::as_str);
    let deleted = event.get("deleted").and_then(Value::as_bool) == Some(true);
    let replace = |docs: &mut Vec<Value>| {
        let Some(id) = id else { return };
        let position = docs
            .iter()
            .position(|d| d.get("id").and_then(Value::as_str) == Some(id));
        match (position, deleted) {
            (Some(i), true) => {
                docs.remove(i);
            }
            (Some(i), false) => docs[i] = event.clone(),
            (None, false) => docs.push(event.clone()),
            (None, true) => {}
        }
    };
    match event.get("@type").and_then(Value::as_str) {
        Some("DeviceServiceData") => {
            let device = event
                .get("deviceId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let service = id.unwrap_or_default();
            match documents
                .services
                .iter_mut()
                .find(|s| is_service(s, device, service))
            {
                Some(doc) => *doc = event.clone(),
                None => documents.services.push(event.clone()),
            }
        }
        Some("device") => replace(&mut documents.devices),
        Some("room") => replace(&mut documents.rooms),
        Some("scenario") => replace(&mut documents.scenarios),
        Some("userDefinedState") => replace(&mut documents.user_defined_states),
        _ => apply_system(&mut documents.system, event),
    }
}

/// Applies a system event (`message`, `automationRule`, …) to the served system documents.
fn apply_system(system: &mut BTreeMap<String, Value>, event: &Value) {
    let mut states = SystemStates::new();
    for (path, doc) in system.iter() {
        states.insert_source(path, 200, doc.clone());
    }
    if states.apply_event(event) {
        for source in system_sources() {
            if let Some(doc) = states.get(source.path) {
                system.insert(source.path.to_owned(), doc.clone());
            }
        }
    }
}

/// Decodes percent-encoded path segments (`%23` → `#`).
fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_encoding() {
        assert_eq!(decode("hdm:ZigBee:1%232"), "hdm:ZigBee:1#2");
        assert_eq!(decode("a%2Fb%20c"), "a/b c");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz"), "%zz");
    }
}
