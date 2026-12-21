//! The bridge engine: renders the hub's view of the controller to MQTT topics and routes
//! commands back to the controller.
//!
//! Every change renders the complete set of retained topics (discovery configs, states,
//! attributes, availability, bridge state and info) and publishes only what differs from what
//! was published before; topics that disappeared are cleared with an empty retained message,
//! which removes the entity (or device trigger) from Home Assistant. Events are published (not
//! retained) when their id changes. While the controller is unreachable the last view stays
//! and only the bridge state turns `offline`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bshb_ha::{EntityDescription, HaDevice, HaValue, Language, Platform};
use bshb_hub::{Controller, Hub, HubConfig, Update};
use jiff::ZonedDateTime;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::command;
use crate::discovery::Discovery;
use crate::mqtt::Publisher;
use crate::state::{self, StatePayload};
use crate::topics::{EntityPath, Topics, sanitize};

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
    /// Settings of the controller session.
    pub hub: HubConfig,
}

/// An event entity's state topic, payload and event id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedEvent {
    topic: String,
    id: String,
    payload: String,
}

/// Everything the hub's view maps to.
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
pub struct Engine<P> {
    controller: Arc<dyn Controller>,
    /// The controller session, once it could be read.
    hub: Option<Hub>,
    publisher: P,
    settings: Settings,
    connected: bool,
    /// Retained topics and the payloads last published to them.
    published: BTreeMap<String, String>,
    /// Last seen event id per event entity.
    event_ids: BTreeMap<String, String>,
    routes: BTreeMap<String, EntityDescription>,
    /// Discovery configs of an earlier run found on the broker before the first snapshot.
    stale_configs: BTreeSet<String>,
}

impl<P: Publisher> Engine<P> {
    pub fn new(controller: Arc<dyn Controller>, publisher: P, settings: Settings) -> Self {
        Self {
            controller,
            hub: None,
            publisher,
            settings,
            connected: false,
            published: BTreeMap::new(),
            event_ids: BTreeMap::new(),
            routes: BTreeMap::new(),
            stale_configs: BTreeSet::new(),
        }
    }

    /// Reads the controller and starts following it; call until it returns the updates, which
    /// go to [`on_update`](Self::on_update). Until then the bridge is `offline`.
    pub async fn connect(&mut self) -> Option<UnboundedReceiver<Update>> {
        let hub = Hub::connect(self.controller.clone(), self.settings.hub)
            .await
            .inspect_err(|error| tracing::warn!(%error, "cannot read the controller"))
            .ok();
        let Some(hub) = hub else {
            self.sync(false);
            return None;
        };
        let updates = hub
            .start()
            .inspect_err(|error| tracing::error!(%error, "cannot follow the controller"))
            .ok()?;
        tracing::info!(
            entities = hub.snapshot().entities.len(),
            "controller connected"
        );
        self.hub = Some(hub);
        self.sync(false);
        self.remove_stale_configs();
        Some(updates)
    }

    /// Publishes what an update of the hub changed. Reloaded states are not new events.
    pub fn on_update(&mut self, update: &Update) {
        if update.structure_changed {
            tracing::debug!("controller entities changed");
        }
        self.sync(!update.refreshed);
    }

    /// The MQTT connection is (re)established: subscribe and publish everything.
    pub fn on_connected(&mut self) {
        tracing::info!("connected to the MQTT broker");
        self.connected = true;
        for filter in self.filters() {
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

    /// Unsubscribes, publishes `offline` and stops following the controller; call before
    /// disconnecting.
    pub async fn shutdown(&mut self) {
        for filter in self.filters() {
            if let Err(error) = self.publisher.unsubscribe(&filter) {
                tracing::debug!(%error, filter, "cannot unsubscribe");
            }
        }
        if let Err(error) =
            self.publisher
                .publish(&self.settings.topics.bridge_state(), OFFLINE, true)
        {
            tracing::warn!(%error, "cannot publish the bridge state");
        }
        self.connected = false;
        if let Some(hub) = &self.hub {
            hub.close().await;
        }
    }

    fn filters(&self) -> Vec<String> {
        let topics = &self.settings.topics;
        let mut filters = topics.command_filters().to_vec();
        if self.settings.discovery {
            filters.push(topics.ha_status());
            filters.push(topics.discovery_filter());
        }
        filters
    }

    async fn on_command(&mut self, route: &str, sub: Option<&str>, payload: &str) {
        let (Some(hub), Some(entity)) = (&self.hub, self.routes.get(route)) else {
            tracing::warn!(route, "command for an unknown entity");
            return;
        };
        let ha_command = match command::parse(entity, sub, payload, &ZonedDateTime::now()) {
            Ok(c) => c,
            Err(error) => {
                tracing::warn!(%error, entity = entity.unique_id, "invalid command");
                return;
            }
        };
        tracing::info!(entity = entity.unique_id, command = ?ha_command, "executing command");
        if let Err(error) = hub.command(&entity.unique_id, &ha_command).await {
            tracing::warn!(%error, entity = entity.unique_id, "command failed");
        }
    }

    /// A retained discovery config of this bridge exists on the broker: remove it if the
    /// current view does not produce it (left over from an earlier run).
    fn on_existing_config(&mut self, topic: &str) {
        if self.hub.is_none() {
            self.stale_configs.insert(topic.to_owned());
        } else if !self.published.contains_key(topic) && !self.renders(topic) {
            self.clear(topic);
        }
    }

    /// Whether the current view has `topic` (while offline: the last published view).
    fn renders(&self, topic: &str) -> bool {
        self.render()
            .is_some_and(|rendered| rendered.retained.contains_key(topic))
    }

    fn remove_stale_configs(&mut self) {
        if self.stale_configs.is_empty() || !self.connected {
            return;
        }
        for topic in std::mem::take(&mut self.stale_configs) {
            if !self.renders(&topic) {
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

    /// Publishes everything again and clears what is no longer rendered.
    fn republish(&mut self) {
        self.sync_topics(false, true);
    }

    /// Publishes the differences between the rendered view and what was published.
    /// Events are published only if `emit_events` (not for refreshes and republishing).
    fn sync(&mut self, emit_events: bool) {
        self.sync_topics(emit_events, false);
    }

    /// Like [`sync`](Self::sync); with `force`, unchanged topics are published as well.
    fn sync_topics(&mut self, emit_events: bool, force: bool) {
        let Some(rendered) = self.render() else {
            // Controller unreachable: the last view stays, the bridge goes offline.
            let mut retained = self.published.clone();
            retained.insert(self.settings.topics.bridge_state(), OFFLINE.to_owned());
            if self.connected {
                self.publish_retained(retained, force);
            }
            return;
        };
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
        self.publish_retained(rendered.retained, force);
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

    /// Publishes retained topics whose payload changed (all with `force`).
    fn publish_retained(&mut self, retained: BTreeMap<String, String>, force: bool) {
        for (topic, payload) in retained {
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
    }

    /// The view of the hub; `None` while the controller is unreachable (the last view
    /// stays). Before the controller was read, only the bridge state (`offline`).
    fn render(&self) -> Option<Rendered> {
        let topics = &self.settings.topics;
        let mut out = Rendered::default();
        let Some(hub) = &self.hub else {
            out.retained
                .insert(topics.bridge_state(), OFFLINE.to_owned());
            return Some(out);
        };
        if !hub.online() {
            return None;
        }
        out.retained
            .insert(topics.bridge_state(), ONLINE.to_owned());
        let snapshot = hub.snapshot();
        let discovery = Discovery {
            topics,
            language: self.settings.language,
            version: &self.settings.version,
        };
        // Device id → device and its availability topic (none for the controller).
        let mut devices: BTreeMap<&str, (&HaDevice, Option<String>)> = BTreeMap::new();
        let mut nodes = BTreeSet::new();
        for device in &snapshot.devices {
            let node = sanitize(&device.id);
            if !nodes.insert(node.clone()) {
                tracing::warn!(
                    device = device.id,
                    node,
                    "device topic already in use, skipping"
                );
                continue;
            }
            let availability = topics.availability(&node);
            let state = if hub.is_available(&device.id) {
                ONLINE
            } else {
                OFFLINE
            };
            out.retained.insert(availability.clone(), state.to_owned());
            devices.insert(&device.id, (device, Some(availability)));
        }
        let controller = &snapshot.controller;
        devices.insert(&controller.id, (controller, None));
        if self.settings.discovery {
            let bridge = discovery.bridge(controller);
            out.retained
                .insert(bridge.topic, bridge.payload.to_string());
        }
        let mut event_entities = BTreeMap::new();
        for entity in snapshot.entities {
            let Some((device, availability)) = devices.get(entity.device_id.as_str()) else {
                tracing::debug!(unique_id = entity.unique_id, "entity without device");
                continue;
            };
            if entity.platform == Platform::Event {
                event_entities.insert(entity.unique_id.clone(), entity.clone());
            }
            self.render_entity(
                &mut out,
                &discovery,
                hub,
                entity,
                device,
                availability.as_deref(),
            );
        }
        if self.settings.discovery {
            for (device, _) in devices.values() {
                for (unique_id, trigger) in hub.device_triggers(&device.id) {
                    if let Some(event) = event_entities.get(&unique_id) {
                        let config = discovery.device_trigger(&trigger, event, device);
                        out.retained
                            .insert(config.topic, config.payload.to_string());
                    }
                }
            }
        }
        if self.settings.bridge_info {
            let info = json!({
                "version": self.settings.version,
                "controller_version": controller.sw_version,
                "devices": snapshot.devices.len(),
                "entities": out.entity_count,
            });
            out.retained.insert(topics.bridge_info(), info.to_string());
        }
        Some(out)
    }

    fn render_entity(
        &self,
        out: &mut Rendered,
        discovery: &Discovery,
        hub: &Hub,
        entity: EntityDescription,
        device: &HaDevice,
        availability: Option<&str>,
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
        if entity.has_attributes {
            let attributes = hub.attributes(&entity.unique_id).unwrap_or_default();
            out.retained.insert(
                topics.attributes(&path),
                Value::Object(attributes).to_string(),
            );
        }
        let value = hub.value(&entity.unique_id).unwrap_or(HaValue::Unknown);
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
