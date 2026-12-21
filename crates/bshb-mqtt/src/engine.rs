//! The bridge engine: keeps the controller model, renders it to MQTT topics and routes
//! commands back to the controller.
//!
//! Every change renders the complete set of retained topics (discovery configs, states,
//! availability, bridge state and info) and publishes only what differs from what was
//! published before; topics that disappeared are cleared with an empty retained message,
//! which removes the entity from Home Assistant. Events are published (not retained) when
//! their id changes.

use std::collections::{BTreeMap, BTreeSet};

use bshb_ha::{
    EntityDescription, HaDevice, Language, Platform, ServiceStates, controller_device, entities,
    ha_device, is_available, scenario_entities, user_defined_state_entities,
    user_defined_state_key,
};
use serde_json::{Value, json};

use crate::command;
use crate::controller::{Controller, ControllerEvent, Snapshot};
use crate::discovery::Discovery;
use crate::mqtt::Publisher;
use crate::state::{self, StatePayload};
use crate::topics::{EntityPath, Topics};

const ONLINE: &str = "online";
const OFFLINE: &str = "offline";

/// Settings of the engine.
#[derive(Debug, Clone)]
pub struct Settings {
    pub topics: Topics,
    /// Publish Home Assistant discovery configs.
    pub discovery: bool,
    /// Publish `<base>/bridge/info`.
    pub bridge_info: bool,
    /// Language of entity names in discovery.
    pub language: Language,
    /// Bridge version.
    pub version: String,
}

/// The controller configuration and states the bridge mirrors.
#[derive(Debug, Clone, Default)]
struct Model {
    devices: BTreeMap<String, Value>,
    services: Vec<Value>,
    rooms: Vec<Value>,
    scenarios: Vec<Value>,
    user_defined_states: Vec<Value>,
    information: Option<Value>,
    /// Device ids of service events that a refresh did not resolve; they do not trigger
    /// another refresh.
    unknown_devices: BTreeSet<String>,
}

/// Result of applying an event to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Applied {
    Changed,
    /// The model cannot be updated from the event alone (e.g. a new device).
    NeedsRefresh,
    Ignored,
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn deleted(value: &Value) -> bool {
    value.get("deleted").and_then(Value::as_bool) == Some(true)
}

/// Replaces or removes the element of `list` with the same `id`.
fn upsert_by_id(list: &mut Vec<Value>, item: &Value) -> Applied {
    let Some(id) = text(item, "id") else {
        return Applied::Ignored;
    };
    let position = list.iter().position(|x| text(x, "id") == Some(id));
    match (position, deleted(item)) {
        (Some(i), true) => {
            list.remove(i);
        }
        (None, true) => return Applied::Ignored,
        (Some(i), false) => list[i] = item.clone(),
        (None, false) => list.push(item.clone()),
    }
    Applied::Changed
}

impl Model {
    /// The model of a new snapshot. Parts the snapshot could not read are taken from the
    /// previous model.
    fn from_snapshot(snapshot: Snapshot, previous: Option<Self>) -> Self {
        let previous = previous.unwrap_or_default();
        Self {
            devices: snapshot
                .devices
                .into_iter()
                .filter_map(|d| Some((text(&d, "id")?.to_owned(), d)))
                .collect(),
            services: snapshot.services,
            rooms: snapshot.rooms,
            scenarios: snapshot.scenarios,
            user_defined_states: snapshot
                .user_defined_states
                .unwrap_or(previous.user_defined_states),
            information: snapshot.information.or(previous.information),
            unknown_devices: previous.unknown_devices,
        }
    }

    /// The controller's id, known once a device reports its `rootDeviceId`.
    fn controller_id(&self) -> Option<&str> {
        self.devices.values().find_map(|d| text(d, "rootDeviceId"))
    }

    fn apply(&mut self, event: &Value) -> Applied {
        match text(event, "@type") {
            Some("DeviceServiceData") => self.apply_service(event),
            Some("device") => self.apply_device(event),
            Some("room") => upsert_by_id(&mut self.rooms, event),
            Some("scenario") => upsert_by_id(&mut self.scenarios, event),
            Some("userDefinedState") => upsert_by_id(&mut self.user_defined_states, event),
            _ => Applied::Ignored,
        }
    }

    fn apply_service(&mut self, event: &Value) -> Applied {
        let (Some(device_id), Some(id)) = (text(event, "deviceId"), text(event, "id")) else {
            return Applied::Ignored;
        };
        if !self.devices.contains_key(device_id) {
            return if self.unknown_devices.insert(device_id.to_owned()) {
                Applied::NeedsRefresh
            } else {
                Applied::Ignored
            };
        }
        let existing = self
            .services
            .iter_mut()
            .find(|s| text(s, "deviceId") == Some(device_id) && text(s, "id") == Some(id));
        match existing {
            Some(service) => *service = event.clone(),
            None => self.services.push(event.clone()),
        }
        Applied::Changed
    }

    fn apply_device(&mut self, event: &Value) -> Applied {
        let Some(id) = text(event, "id") else {
            return Applied::Ignored;
        };
        if deleted(event) {
            if self.devices.remove(id).is_none() {
                return Applied::Ignored;
            }
            self.services.retain(|s| text(s, "deviceId") != Some(id));
            return Applied::Changed;
        }
        let Some(known) = self.devices.get_mut(id) else {
            return Applied::NeedsRefresh;
        };
        let services_changed = known.get("deviceServiceIds") != event.get("deviceServiceIds");
        *known = event.clone();
        if services_changed {
            Applied::NeedsRefresh
        } else {
            Applied::Changed
        }
    }
}

/// An event entity's state topic, payload and event id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedEvent {
    topic: String,
    id: String,
    payload: String,
}

/// Everything the model maps to.
#[derive(Debug, Default)]
struct Rendered {
    retained: BTreeMap<String, String>,
    /// Keyed by unique id; `None` while no event is known.
    events: BTreeMap<String, Option<RenderedEvent>>,
    /// Commandable entities by route.
    routes: BTreeMap<String, EntityDescription>,
    /// Routes of all entities, to detect topic collisions.
    paths: BTreeSet<String>,
    entity_count: usize,
}

/// The bridge engine.
#[derive(Debug)]
pub struct Engine<C, P> {
    controller: C,
    publisher: P,
    settings: Settings,
    model: Option<Model>,
    reachable: bool,
    connected: bool,
    refresh_pending: bool,
    /// Retained topics and the payloads last published to them.
    published: BTreeMap<String, String>,
    /// Last seen event id per event entity.
    event_ids: BTreeMap<String, String>,
    routes: BTreeMap<String, EntityDescription>,
    /// Discovery configs of an earlier run found on the broker before the first snapshot.
    stale_configs: BTreeSet<String>,
}

impl<C: Controller, P: Publisher> Engine<C, P> {
    pub fn new(controller: C, publisher: P, settings: Settings) -> Self {
        Self {
            controller,
            publisher,
            settings,
            model: None,
            reachable: false,
            connected: false,
            refresh_pending: true,
            published: BTreeMap::new(),
            event_ids: BTreeMap::new(),
            routes: BTreeMap::new(),
            stale_configs: BTreeSet::new(),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether [`refresh`](Self::refresh) should run: no snapshot yet, controller
    /// unreachable or an event the model could not apply.
    pub fn needs_refresh(&self) -> bool {
        self.refresh_pending
    }

    /// Reads a new snapshot and publishes all changes.
    pub async fn refresh(&mut self) {
        match self.controller.snapshot().await {
            Ok(snapshot) => {
                tracing::info!(
                    devices = snapshot.devices.len(),
                    services = snapshot.services.len(),
                    scenarios = snapshot.scenarios.len(),
                    "controller snapshot read"
                );
                self.model = Some(Model::from_snapshot(snapshot, self.model.take()));
                self.reachable = true;
                self.refresh_pending = false;
                self.sync(false);
                self.remove_stale_configs();
            }
            Err(error) => {
                tracing::warn!(%error, "cannot read the controller");
                self.set_unreachable();
            }
        }
    }

    /// Handles one long-poll result.
    pub async fn on_controller_event(&mut self, event: ControllerEvent) {
        match event {
            ControllerEvent::Subscribed => {
                tracing::debug!("subscribed to controller events");
                self.refresh().await;
            }
            ControllerEvent::Error(error) => {
                // The event stream retries on its own; a refresh catches up on missed events
                // and decides whether the controller is reachable.
                tracing::warn!(%error, "polling the controller failed");
                self.refresh_pending = true;
            }
            ControllerEvent::Event(event) => {
                tracing::trace!(%event, "controller event");
                let Some(model) = self.model.as_mut() else {
                    self.refresh_pending = true;
                    return;
                };
                match model.apply(&event) {
                    Applied::Changed => self.sync(true),
                    Applied::NeedsRefresh => self.refresh_pending = true,
                    Applied::Ignored => {}
                }
            }
        }
    }

    /// The MQTT connection is (re)established: subscribe and publish everything.
    pub fn on_connected(&mut self) {
        tracing::info!("connected to the MQTT broker");
        self.connected = true;
        let topics = &self.settings.topics;
        let mut filters = topics.command_filters().to_vec();
        if self.settings.discovery {
            filters.push(topics.ha_status());
            filters.push(topics.discovery_filter());
        }
        for filter in filters {
            if let Err(error) = self.publisher.subscribe(&filter) {
                tracing::warn!(%error, filter, "cannot subscribe");
            }
        }
        self.republish();
    }

    pub fn on_disconnected(&mut self) {
        if self.connected {
            tracing::warn!("disconnected from the MQTT broker");
        }
        self.connected = false;
    }

    /// Handles an MQTT message on a subscribed topic. Retained commands are ignored: they
    /// would run again on every (re)connect.
    pub async fn on_message(&mut self, topic: &str, payload: &[u8], retained: bool) {
        let payload = String::from_utf8_lossy(payload);
        let topics = &self.settings.topics;
        if self.settings.discovery && topic == topics.ha_status() {
            if payload.trim() == ONLINE {
                tracing::info!("Home Assistant is online, publishing discovery");
                self.republish();
            }
        } else if let Some(cmd) = topics.parse_command(topic) {
            if retained {
                tracing::warn!(topic, "ignoring retained command");
                return;
            }
            let sub = cmd.sub.map(str::to_owned);
            self.on_command(&cmd.route, sub.as_deref(), &payload).await;
        } else if self.settings.discovery && topics.is_discovery(topic) && !payload.is_empty() {
            self.on_existing_config(topic);
        }
    }

    /// Publishes `offline` and unsubscribes; call before disconnecting.
    pub fn shutdown(&mut self) {
        let topics = &self.settings.topics;
        let mut filters = topics.command_filters().to_vec();
        if self.settings.discovery {
            filters.push(topics.ha_status());
            filters.push(topics.discovery_filter());
        }
        for filter in filters {
            if let Err(error) = self.publisher.unsubscribe(&filter) {
                tracing::debug!(%error, filter, "cannot unsubscribe");
            }
        }
        if let Err(error) = self
            .publisher
            .publish(&topics.bridge_state(), OFFLINE, true)
        {
            tracing::warn!(%error, "cannot publish the bridge state");
        }
        self.connected = false;
    }

    async fn on_command(&mut self, route: &str, sub: Option<&str>, payload: &str) {
        let Some(entity) = self.routes.get(route) else {
            tracing::warn!(route, "command for an unknown entity");
            return;
        };
        let ha_command = match command::parse(entity, sub, payload) {
            Ok(c) => c,
            Err(error) => {
                tracing::warn!(%error, entity = entity.unique_id, "invalid command");
                return;
            }
        };
        let requests = match bshb_ha::command(entity, &ha_command) {
            Ok(r) => r,
            Err(error) => {
                tracing::warn!(%error, entity = entity.unique_id, "command not executable");
                return;
            }
        };
        tracing::info!(entity = entity.unique_id, command = ?ha_command, "executing command");
        for request in &requests {
            if let Err(error) = self.controller.execute(request).await {
                tracing::warn!(%error, path = request.path(), "command failed");
                return;
            }
        }
    }

    /// A retained discovery config of this bridge exists on the broker: remove it if the
    /// current model does not produce it (left over from an earlier run).
    fn on_existing_config(&mut self, topic: &str) {
        if self.model.is_none() {
            self.stale_configs.insert(topic.to_owned());
        } else if !self.published.contains_key(topic) && !self.render().retained.contains_key(topic)
        {
            self.clear(topic);
        }
    }

    fn remove_stale_configs(&mut self) {
        if self.stale_configs.is_empty() || !self.connected {
            return;
        }
        let rendered = self.render();
        for topic in std::mem::take(&mut self.stale_configs) {
            if !rendered.retained.contains_key(&topic) {
                self.clear(&topic);
            }
        }
    }

    fn clear(&mut self, topic: &str) {
        tracing::info!(topic, "removing stale discovery config");
        if let Err(error) = self.publisher.publish(topic, "", true) {
            tracing::warn!(%error, topic, "cannot clear topic");
        }
    }

    fn set_unreachable(&mut self) {
        self.refresh_pending = true;
        if self.reachable {
            self.reachable = false;
            self.sync(false);
        }
    }

    /// Publishes everything again and clears what is no longer rendered.
    fn republish(&mut self) {
        self.sync_topics(false, true);
    }

    /// Publishes the differences between the rendered model and what was published.
    /// Events are published only if `emit_events` (not for refreshes and republishing).
    fn sync(&mut self, emit_events: bool) {
        self.sync_topics(emit_events, false);
    }

    /// Like [`sync`](Self::sync); with `force`, unchanged topics are published as well.
    fn sync_topics(&mut self, emit_events: bool, force: bool) {
        let rendered = self.render();
        self.routes = rendered.routes;
        if !self.connected {
            return;
        }
        let removed: Vec<String> = self
            .published
            .keys()
            .filter(|t| !rendered.retained.contains_key(*t))
            .cloned()
            .collect();
        for topic in removed {
            match self.publisher.publish(&topic, "", true) {
                Ok(()) => {
                    self.published.remove(&topic);
                }
                Err(error) => tracing::warn!(%error, topic, "cannot clear topic"),
            }
        }
        for (topic, payload) in rendered.retained {
            if !force && self.published.get(&topic) == Some(&payload) {
                continue;
            }
            match self.publisher.publish(&topic, &payload, true) {
                Ok(()) => {
                    self.published.insert(topic, payload);
                }
                Err(error) => tracing::warn!(%error, topic, "cannot publish"),
            }
        }
        let mut seen = BTreeMap::new();
        for (unique_id, event) in rendered.events {
            let id = event.as_ref().map(|e| e.id.clone()).unwrap_or_default();
            let previous = self.event_ids.get(&unique_id);
            if let (true, Some(previous), Some(event)) = (emit_events, previous, &event)
                && *previous != event.id
                && let Err(error) = self.publisher.publish(&event.topic, &event.payload, false)
            {
                tracing::warn!(%error, topic = event.topic, "cannot publish event");
            }
            seen.insert(unique_id, id);
        }
        self.event_ids = seen;
    }

    fn render(&self) -> Rendered {
        let topics = &self.settings.topics;
        let mut out = Rendered::default();
        let bridge_state = if self.reachable { ONLINE } else { OFFLINE };
        out.retained
            .insert(topics.bridge_state(), bridge_state.to_owned());
        let Some(model) = &self.model else {
            return out;
        };
        let discovery = Discovery {
            topics,
            language: self.settings.language,
            version: &self.settings.version,
        };
        let mut nodes = BTreeSet::new();
        for device in model.devices.values() {
            let Some(ha) = ha_device(device, &model.rooms) else {
                continue;
            };
            let node = crate::topics::sanitize(&ha.id);
            if !nodes.insert(node.clone()) {
                tracing::warn!(
                    device = ha.id,
                    node,
                    "device topic already in use, skipping"
                );
                continue;
            }
            let availability = topics.availability(&node);
            let online = if is_available(device) {
                ONLINE
            } else {
                OFFLINE
            };
            out.retained.insert(availability.clone(), online.to_owned());
            let states = ServiceStates::for_device(&ha.id, &model.services);
            for entity in entities(device, &model.services) {
                self.render_entity(
                    &mut out,
                    &discovery,
                    entity,
                    &ha,
                    Some(&availability),
                    &states,
                );
            }
        }
        if let Some(controller_id) = model.controller_id() {
            self.render_controller(&mut out, &discovery, model, controller_id);
        }
        if self.settings.bridge_info {
            let info = json!({
                "version": self.settings.version,
                "controller_version": model.information.as_ref().and_then(|i| text(i, "version")),
                "devices": model.devices.len(),
                "entities": out.entity_count,
            });
            out.retained.insert(topics.bridge_info(), info.to_string());
        }
        out
    }

    /// The bridge connectivity sensor, scenarios and user-defined states.
    fn render_controller(
        &self,
        out: &mut Rendered,
        discovery: &Discovery,
        model: &Model,
        controller_id: &str,
    ) {
        let controller = controller_device(controller_id, model.information.as_ref());
        if self.settings.discovery {
            let bridge = discovery.bridge(&controller);
            out.retained
                .insert(bridge.topic, bridge.payload.to_string());
        }
        let keys: Vec<(String, &Value)> = model
            .user_defined_states
            .iter()
            .filter_map(|s| Some((user_defined_state_key(text(s, "id")?), s)))
            .collect();
        let mut states = ServiceStates::new();
        for (key, state) in &keys {
            states.insert(key, state);
        }
        let controller_entities = scenario_entities(controller_id, &model.scenarios)
            .into_iter()
            .chain(user_defined_state_entities(
                controller_id,
                &model.user_defined_states,
            ));
        for entity in controller_entities {
            self.render_entity(out, discovery, entity, &controller, None, &states);
        }
    }

    fn render_entity(
        &self,
        out: &mut Rendered,
        discovery: &Discovery,
        entity: EntityDescription,
        device: &HaDevice,
        availability: Option<&str>,
        states: &ServiceStates,
    ) {
        let topics = &self.settings.topics;
        let path = EntityPath::of(&entity);
        let route = path.route();
        if !out.paths.insert(route.clone()) {
            tracing::warn!(
                unique_id = entity.unique_id,
                route,
                "entity topic already in use, skipping"
            );
            return;
        }
        out.entity_count += 1;
        if self.settings.discovery {
            let config = discovery.entity(&entity, device, availability);
            out.retained
                .insert(config.topic, config.payload.to_string());
        }
        let value = bshb_ha::value(&entity, states);
        match state::payload(&entity, &value) {
            StatePayload::Retained(payload) => {
                out.retained.insert(topics.state(&path), payload);
            }
            StatePayload::Event(event) => {
                let topic = topics.state(&path);
                out.events.insert(
                    entity.unique_id.clone(),
                    event.map(|e| RenderedEvent {
                        topic,
                        id: e.id,
                        payload: e.payload,
                    }),
                );
            }
            StatePayload::Stateless => {}
        }
        if !matches!(
            entity.platform,
            Platform::Sensor | Platform::BinarySensor | Platform::Event
        ) {
            out.routes.insert(route, entity);
        }
    }
}
