//! The cached documents of one controller and the Home Assistant view derived from them.

use std::collections::{BTreeMap, BTreeSet};

use bshb_ha::{
    Command, CommandError, DeviceTrigger, EntityDescription, HaCommand, HaDevice, HaValue,
    RepairIssue, ServiceStates, SystemStates, controller_device, device_triggers, entities,
    ha_device, is_available, object_id, repair_issues, scenario_entities, system_entities,
    system_sources, user_defined_state_entities, user_defined_state_key,
};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::clock::now_millis;

/// Fallback controller id for an installation without devices.
const DEFAULT_CONTROLLER_ID: &str = "controller";
/// Name documents the system layer reads besides its sources.
const DEVICES: &str = "/devices";
const ROOMS: &str = "/rooms";
const INFORMATION: &str = "/information";

/// The documents the hub loads from the controller.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Documents {
    /// `/information`, if it could be read.
    pub information: Option<Value>,
    /// `/devices`.
    pub devices: Vec<Value>,
    /// `/services` (`DeviceServiceData` of all devices).
    pub services: Vec<Value>,
    /// `/rooms`.
    pub rooms: Vec<Value>,
    /// `/scenarios`.
    pub scenarios: Vec<Value>,
    /// `/userdefinedstates`.
    pub user_defined_states: Vec<Value>,
    /// Documents of the [`system_sources`] the controller offers, keyed by path (relative to
    /// `/smarthome`); a missing path means the feature is absent.
    pub system: BTreeMap<String, Value>,
}

impl Documents {
    /// Reads the documents from one JSON object with the keys `information`, `devices`,
    /// `services`, `rooms`, `scenarios`, `userdefinedstates` and `system` (an object of
    /// system source paths and their documents; missing keys are empty).
    pub fn from_value(value: &Value) -> Self {
        let list = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        Self {
            information: value.get("information").filter(|v| !v.is_null()).cloned(),
            devices: list("devices"),
            services: list("services"),
            rooms: list("rooms"),
            scenarios: list("scenarios"),
            user_defined_states: list("userdefinedstates"),
            system: value
                .get("system")
                .and_then(Value::as_object)
                .map(|system| {
                    system
                        .iter()
                        .filter(|(_, doc)| !doc.is_null())
                        .map(|(path, doc)| (path.clone(), doc.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// Devices and entities of the controller for Home Assistant.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    /// The controller; every other device is attached to it.
    pub controller: HaDevice,
    /// Devices that have at least one entity, in controller order.
    pub devices: Vec<HaDevice>,
    /// Entities of the devices, then scenarios, user-defined states and system features.
    pub entities: Vec<EntityDescription>,
}

/// What applying an event or a refresh changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// Unique ids of entities whose value or availability may have changed.
    pub changed: BTreeSet<String>,
    /// Devices, scenarios or user-defined states were added, removed, renamed or moved,
    /// devices got other services, or system entities came, went or changed their
    /// description: the snapshot is outdated.
    pub structure_changed: bool,
}

impl Applied {
    /// Adds `other` to this result.
    pub fn merge(&mut self, other: Self) {
        self.changed.extend(other.changed);
        self.structure_changed |= other.structure_changed;
    }

    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && !self.structure_changed
    }
}

/// The cached documents of one controller.
#[derive(Debug, Clone)]
pub struct Installation {
    controller_id: String,
    information: Option<Value>,
    devices: Vec<Value>,
    /// `DeviceServiceData` keyed by (device id, service id).
    services: BTreeMap<(String, String), Value>,
    rooms: Vec<Value>,
    scenarios: Vec<Value>,
    user_defined_states: Vec<Value>,
    /// System source documents (plus `/devices` and `/rooms` for names).
    system: SystemStates,
    /// The system entities of the current index, to notice when they change.
    system_entities: Vec<EntityDescription>,
    index: Index,
    /// Unique id → [`expires_at`](Self::expires_at), for the entities that have one.
    expiries: BTreeMap<String, u64>,
}

/// Entities derived from the documents.
#[derive(Debug, Clone, Default)]
struct Index {
    order: Vec<String>,
    entities: BTreeMap<String, EntityDescription>,
    /// (device id, source key) → unique ids.
    by_source: BTreeMap<(String, String), Vec<String>>,
    /// device id → unique ids.
    by_device: BTreeMap<String, Vec<String>>,
    /// system source path → unique ids (of any device).
    by_path: BTreeMap<String, Vec<String>>,
}

/// What makes up the structure of an installation; a change outdates the snapshot.
#[derive(Debug, PartialEq)]
struct Structure(Vec<Value>);

impl Installation {
    pub fn new(documents: Documents) -> Self {
        let mut this = Self {
            controller_id: DEFAULT_CONTROLLER_ID.to_owned(),
            information: None,
            devices: Vec::new(),
            services: BTreeMap::new(),
            rooms: Vec::new(),
            scenarios: Vec::new(),
            user_defined_states: Vec::new(),
            system: SystemStates::new(),
            system_entities: Vec::new(),
            index: Index::default(),
            expiries: BTreeMap::new(),
        };
        this.load(documents);
        this.track_expiries(&Applied {
            changed: BTreeSet::new(),
            structure_changed: true,
        });
        this
    }

    fn load(&mut self, documents: Documents) {
        self.controller_id = controller_id(&documents.devices);
        self.information = documents.information;
        self.devices = documents.devices;
        self.services = documents
            .services
            .into_iter()
            .filter_map(|s| Some((service_key(&s)?, s)))
            .collect();
        self.rooms = documents.rooms;
        self.scenarios = documents.scenarios;
        self.user_defined_states = documents
            .user_defined_states
            .into_iter()
            .filter(|s| !is_deleted(s))
            .collect();
        self.system = SystemStates::new();
        if let Some(information) = &self.information {
            // `/information` is a system source too.
            self.system
                .insert_source(INFORMATION, 200, information.clone());
        }
        for (path, doc) in documents.system {
            self.system.insert_source(&path, 200, doc);
        }
        self.sync_names();
        self.reindex();
    }

    /// Copies `/devices` and `/rooms` into the system documents (names in lists and
    /// repair issues). Returns whether they changed.
    fn sync_names(&mut self) -> bool {
        let devices = self
            .system
            .insert_source(DEVICES, 200, Value::from(self.devices.clone()));
        let rooms = self
            .system
            .insert_source(ROOMS, 200, Value::from(self.rooms.clone()));
        devices || rooms
    }

    /// Id of the controller device (`rootDeviceId` of the devices).
    pub fn controller_id(&self) -> &str {
        &self.controller_id
    }

    pub fn snapshot(&self) -> Snapshot {
        let controller = controller_device(&self.controller_id, self.information.as_ref());
        let devices = parents_first(
            self.devices
                .iter()
                .filter_map(|d| ha_device(d, &self.rooms))
                .filter(|d| d.id != self.controller_id && self.index.by_device.contains_key(&d.id))
                .collect(),
            &self.controller_id,
        );
        let entities = self
            .index
            .order
            .iter()
            .filter_map(|id| self.index.entities.get(id))
            .map(|entity| {
                let device = std::iter::once(&controller)
                    .chain(&devices)
                    .find(|d| d.id == entity.device_id);
                EntityDescription {
                    object_id: device.and_then(|d| object_id(entity, d)),
                    ..entity.clone()
                }
            })
            .collect();
        Snapshot {
            controller,
            devices,
            entities,
        }
    }

    pub fn entity(&self, unique_id: &str) -> Option<&EntityDescription> {
        self.index.entities.get(unique_id)
    }

    /// Unique ids of all entities, in snapshot order.
    pub fn unique_ids(&self) -> impl Iterator<Item = &str> {
        self.index.order.iter().map(String::as_str)
    }

    /// Current value of an entity; `None` for unknown unique ids.
    pub fn value(&self, unique_id: &str) -> Option<HaValue> {
        let entity = self.entity(unique_id)?;
        Some(self.with_states(entity, |states| bshb_ha::value(entity, states)))
    }

    /// Extra state attributes of an entity (empty without
    /// [`EntityDescription::has_attributes`]); `None` for unknown unique ids.
    pub fn attributes(&self, unique_id: &str) -> Option<Map<String, Value>> {
        let entity = self.entity(unique_id)?;
        if !entity.has_attributes {
            return Some(Map::new());
        }
        Some(self.with_states(entity, |states| bshb_ha::attributes(entity, states)))
    }

    /// When (milliseconds since the epoch) the value of an entity changes without new
    /// controller data, e.g. motion turning off after its hold time (see
    /// [`bshb_ha::expires_at`]); `None` if it does not or for unknown unique ids.
    pub fn expires_at(&self, unique_id: &str) -> Option<u64> {
        let entity = self.entity(unique_id)?;
        self.with_states(entity, |states| bshb_ha::expires_at(entity, states))
    }

    /// The earliest [`expires_at`](Self::expires_at) of all entities.
    pub fn next_expiry(&self) -> Option<u64> {
        self.expiries.values().min().copied()
    }

    /// Entities whose value changed because their time is up (see
    /// [`expires_at`](Self::expires_at)).
    pub fn expire(&mut self) -> Applied {
        let now = now_millis();
        let changed: BTreeSet<String> = self
            .expiries
            .iter()
            .filter(|&(_, &at)| at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        let applied = Applied {
            changed,
            structure_changed: false,
        };
        self.track_expiries(&applied);
        applied
    }

    /// Paths of the per-device sources of the current devices (see
    /// [`bshb_ha::device_sources`]), read like the non-live system sources.
    pub fn device_sources(&self) -> Vec<String> {
        bshb_ha::device_sources(&self.devices)
    }

    /// Calls `f` with the states an entity reads (its device's services, for the controller
    /// also the user-defined states, the system documents) and the current time.
    fn with_states<R>(
        &self,
        entity: &EntityDescription,
        f: impl FnOnce(&ServiceStates<'_>) -> R,
    ) -> R {
        let mut states = ServiceStates::new();
        for service in self.device_services(&entity.device_id) {
            states.insert_service(service);
        }
        let keys: Vec<String> = if entity.device_id == self.controller_id {
            self.user_defined_states
                .iter()
                .map(|s| user_defined_state_key(text(s, "id").unwrap_or_default()))
                .collect()
        } else {
            Vec::new()
        };
        for (key, state) in keys.iter().zip(&self.user_defined_states) {
            states.insert(key, state);
        }
        self.system.merge_into(&mut states);
        states.set_now(now_millis());
        f(&states)
    }

    /// Recomputes [`expires_at`](Self::expires_at) of the entities `applied` changed (of all
    /// after a structure change).
    fn track_expiries(&mut self, applied: &Applied) {
        let ids: Vec<String> = if applied.structure_changed {
            self.expiries.clear();
            self.index.order.clone()
        } else {
            applied.changed.iter().cloned().collect()
        };
        for id in ids {
            match self.expires_at(&id) {
                Some(at) => self.expiries.insert(id, at),
                None => self.expiries.remove(&id),
            };
        }
    }

    /// Requests for a command; `None` for unknown unique ids. Entities that rewrite a whole
    /// controller resource use its current document.
    pub fn command(
        &self,
        unique_id: &str,
        command: &HaCommand,
    ) -> Option<Result<Vec<Command>, CommandError>> {
        let entity = self.entity(unique_id)?;
        Some(self.system.command(entity, command))
    }

    /// Controller messages as Home Assistant repair issues.
    pub fn repair_issues(&self) -> Vec<RepairIssue> {
        repair_issues(&self.system)
    }

    /// Device triggers of a device: `(unique id of the event entity, trigger)`.
    pub fn device_triggers(&self, device_id: &str) -> Vec<(String, DeviceTrigger)> {
        self.ids_of_device(device_id)
            .into_iter()
            .filter_map(|id| Some((self.entity(&id)?.clone(), id)))
            .flat_map(|(entity, id)| {
                device_triggers(&entity)
                    .into_iter()
                    .map(move |trigger| (id.clone(), trigger))
            })
            .collect()
    }

    /// The current document of a system source, if the feature is present.
    pub fn system_document(&self, path: &str) -> Option<&Value> {
        self.system.get(path)
    }

    /// Stores the response of `GET path` for a system source (see
    /// [`SystemStates::insert_source`]).
    pub fn apply_source(&mut self, path: &str, status: u16, body: Value) -> Applied {
        let mut applied = Applied::default();
        if self.system.insert_source(path, status, body) {
            self.system_changed(&[path], &mut applied);
        }
        self.track_expiries(&applied);
        applied
    }

    /// Whether a device is reachable; the controller always is.
    pub fn is_available(&self, device_id: &str) -> bool {
        device_id == self.controller_id || self.device(device_id).is_some_and(is_available)
    }

    /// Applies one long polling event.
    pub fn apply(&mut self, event: &Value) -> Applied {
        let before = self.structure();
        let mut applied = Applied::default();
        let type_name = text(event, "@type");
        match type_name {
            Some("DeviceServiceData") => {
                if let Some(key) = service_key(event) {
                    applied.changed = self.ids_of_source(&key.0, &key.1);
                    let merged = match self.services.get(&key) {
                        Some(old) => merge_service(old, event),
                        None => event.clone(),
                    };
                    self.services.insert(key, merged);
                }
            }
            Some("device") => {
                if let Some(id) = text(event, "id") {
                    let status =
                        |d: Option<&Value>| d.and_then(|d| text(d, "status")).map(str::to_owned);
                    if status(self.device(id)) != status(Some(event)) || is_deleted(event) {
                        applied.changed = self.ids_of_device(id);
                    }
                    upsert(&mut self.devices, event);
                }
            }
            Some("room") => upsert(&mut self.rooms, event),
            Some("scenario") => upsert(&mut self.scenarios, event),
            Some("userDefinedState") => {
                if let Some(id) = text(event, "id") {
                    applied.changed =
                        self.ids_of_source(&self.controller_id, &user_defined_state_key(id));
                    upsert(&mut self.user_defined_states, event);
                }
            }
            _ => {}
        }
        let mut paths = Vec::new();
        match type_name {
            Some("device" | "room") => {
                if self.sync_names() {
                    paths.extend([DEVICES, ROOMS]);
                }
            }
            Some("DeviceServiceData" | "scenario" | "userDefinedState") => {}
            _ => {
                // Only system `@type`s change system documents: compare just for them.
                let old = self.system.clone();
                if self.system.apply_event(event) {
                    paths.extend(
                        system_sources()
                            .iter()
                            .map(|s| s.path)
                            .filter(|path| old.get(path) != self.system.get(path)),
                    );
                }
            }
        }
        if self.structure() != before {
            applied.structure_changed = true;
            self.reindex();
        }
        if !paths.is_empty() {
            self.system_changed(&paths, &mut applied);
        }
        self.track_expiries(&applied);
        applied
    }

    /// After system documents changed: re-describes the system entities (a new or removed
    /// item changes the structure) and marks the entities reading `paths` as changed.
    fn system_changed(&mut self, paths: &[&str], applied: &mut Applied) {
        let described = system_entities(&self.controller_id, &self.system, &self.devices);
        if described != self.system_entities {
            applied.structure_changed = true;
            self.reindex();
        }
        for path in paths {
            applied
                .changed
                .extend(self.index.by_path.get(*path).into_iter().flatten().cloned());
        }
    }

    /// Replaces all documents with freshly loaded ones (after a resubscribe). Every entity
    /// counts as changed.
    pub fn replace(&mut self, documents: Documents) -> Applied {
        let before = (
            self.controller_id.clone(),
            self.structure(),
            std::mem::take(&mut self.system_entities),
        );
        self.load(documents);
        let structure_changed = before
            != (
                self.controller_id.clone(),
                self.structure(),
                self.system_entities.clone(),
            );
        let applied = Applied {
            changed: self.index.order.iter().cloned().collect(),
            structure_changed,
        };
        self.track_expiries(&applied);
        applied
    }

    /// Devices with their service states and entity values, for diagnostics. Device ids
    /// (they contain serial numbers) are replaced by `device_<n>`, the controller id by
    /// `controller`.
    pub fn diagnostics(&self) -> Value {
        let devices: Vec<Value> = self
            .devices
            .iter()
            .enumerate()
            .filter_map(|(n, device)| {
                let id = text(device, "id")?;
                let services: Map<String, Value> = self
                    .device_services(id)
                    .filter_map(|s| {
                        Some((
                            text(s, "id")?.to_owned(),
                            s.get("state").cloned().unwrap_or(Value::Null),
                        ))
                    })
                    .collect();
                let entities: Vec<Value> = self
                    .ids_of_device(id)
                    .iter()
                    .filter_map(|uid| {
                        let e = self.entity(uid)?;
                        Some(json!({
                            "platform": e.platform,
                            "service": e.service_id,
                            "role": e.role,
                            "value": self.value(uid),
                        }))
                    })
                    .collect();
                Some(json!({
                    "id": format!("device_{}", n + 1),
                    "model": text(device, "deviceModel"),
                    "manufacturer": text(device, "manufacturer"),
                    "status": text(device, "status"),
                    "services": services,
                    "entities": entities,
                }))
            })
            .collect();
        let mut aliases: Vec<(String, String)> = self
            .devices
            .iter()
            .enumerate()
            .filter_map(|(n, d)| Some((text(d, "id")?.to_owned(), format!("device_{}", n + 1))))
            .collect();
        aliases.push((self.controller_id.clone(), "controller".to_owned()));
        // Longer ids first, so an id that contains another one is replaced whole.
        aliases.sort_by_key(|(id, _)| std::cmp::Reverse(id.len()));
        let mut diagnostics = json!({
            "information": self.information.as_ref().map(|i| json!({"version": text(i, "version")})),
            "devices": devices,
            "scenarios": self.scenarios.len(),
            "user_defined_states": self.user_defined_states.len(),
            "entities": self.index.order.len(),
            "system_sources": system_sources()
                .iter()
                .filter(|s| self.system.get(s.path).is_some())
                .map(|s| s.path)
                .collect::<Vec<_>>(),
        });
        anonymize(&mut diagnostics, &aliases);
        diagnostics
    }

    fn device(&self, id: &str) -> Option<&Value> {
        self.devices.iter().find(|d| text(d, "id") == Some(id))
    }

    fn device_services<'a>(&'a self, device_id: &'a str) -> impl Iterator<Item = &'a Value> {
        self.services
            .range((device_id.to_owned(), String::new())..)
            .take_while(move |((device, _), _)| device == device_id)
            .map(|(_, service)| service)
    }

    fn ids_of_source(&self, device_id: &str, source: &str) -> BTreeSet<String> {
        self.index
            .by_source
            .get(&(device_id.to_owned(), source.to_owned()))
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }

    fn ids_of_device(&self, device_id: &str) -> BTreeSet<String> {
        self.index
            .by_device
            .get(device_id)
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }

    fn structure(&self) -> Structure {
        let pick = |doc: &Value, keys: &[&str]| -> Value {
            let mut picked = Map::new();
            for key in keys {
                if let Some(v) = doc.get(*key) {
                    picked.insert((*key).to_owned(), v.clone());
                }
            }
            Value::Object(picked)
        };
        let devices = self.devices.iter().map(|d| {
            pick(
                d,
                &[
                    "id",
                    "name",
                    "roomId",
                    "deviceModel",
                    "profile",
                    "deviceServiceIds",
                    "rootDeviceId",
                ],
            )
        });
        let named = |docs: &[Value]| {
            docs.iter()
                .map(|d| pick(d, &["id", "name"]))
                .collect::<Vec<_>>()
        };
        let mut parts: Vec<Value> = devices.collect();
        parts.push(Value::Array(named(&self.scenarios)));
        parts.push(Value::Array(named(&self.user_defined_states)));
        Structure(parts)
    }

    fn reindex(&mut self) {
        let services: Vec<Value> = self.services.values().cloned().collect();
        let mut described: Vec<EntityDescription> = self
            .devices
            .iter()
            .flat_map(|device| entities(device, &services))
            .collect();
        described.extend(scenario_entities(&self.controller_id, &self.scenarios));
        described.extend(user_defined_state_entities(
            &self.controller_id,
            &self.user_defined_states,
        ));
        self.system_entities = system_entities(&self.controller_id, &self.system, &self.devices);
        described.extend(self.system_entities.iter().cloned());
        let mut index = Index::default();
        for entity in described {
            if index.entities.contains_key(&entity.unique_id) {
                continue;
            }
            let id = entity.unique_id.clone();
            for source in &entity.sources {
                if source.starts_with('/') {
                    index
                        .by_path
                        .entry(source.clone())
                        .or_default()
                        .push(id.clone());
                }
                index
                    .by_source
                    .entry((entity.device_id.clone(), source.clone()))
                    .or_default()
                    .push(id.clone());
            }
            index
                .by_device
                .entry(entity.device_id.clone())
                .or_default()
                .push(id.clone());
            index.order.push(id.clone());
            index.entities.insert(id, entity);
        }
        self.index = index;
    }
}

/// Replaces every occurrence of an id in the strings of `value` by its alias.
fn anonymize(value: &mut Value, aliases: &[(String, String)]) {
    match value {
        Value::String(s) => {
            for (id, alias) in aliases {
                if !id.is_empty() && s.contains(id.as_str()) {
                    *s = s.replace(id.as_str(), alias);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| anonymize(v, aliases)),
        Value::Object(map) => map.values_mut().for_each(|v| anonymize(v, aliases)),
        _ => {}
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn is_deleted(value: &Value) -> bool {
    value.get("deleted").and_then(Value::as_bool) == Some(true)
}

fn service_key(service: &Value) -> Option<(String, String)> {
    Some((
        text(service, "deviceId")?.to_owned(),
        text(service, "id")?.to_owned(),
    ))
}

/// Devices ordered so that every device comes after the device it is attached to
/// (consumers register them in order). A parent missing from `devices` is replaced by the
/// controller.
fn parents_first(mut devices: Vec<HaDevice>, controller_id: &str) -> Vec<HaDevice> {
    let ids: BTreeSet<String> = devices.iter().map(|d| d.id.clone()).collect();
    for device in &mut devices {
        if device
            .via_device
            .as_ref()
            .is_some_and(|via| !ids.contains(via))
        {
            device.via_device = Some(controller_id.to_owned());
        }
    }
    let via: BTreeMap<String, Option<String>> = devices
        .iter()
        .map(|d| (d.id.clone(), d.via_device.clone()))
        .collect();
    // Number of ancestors among the devices; bounded, so a cycle cannot loop forever.
    let depth = |id: &str| {
        let mut current = id;
        let mut depth = 0;
        while let Some(Some(parent)) = via.get(current) {
            if depth > via.len() {
                break;
            }
            depth += 1;
            current = parent;
        }
        depth
    };
    devices.sort_by_cached_key(|d| depth(&d.id));
    devices
}

/// The most common `rootDeviceId` of the devices.
fn controller_id(devices: &[Value]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for root in devices.iter().filter_map(|d| text(d, "rootDeviceId")) {
        *counts.entry(root).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or_else(
            || DEFAULT_CONTROLLER_ID.to_owned(),
            |(root, _)| root.to_owned(),
        )
}

/// An event carries the current state and faults of a service; other fields (operations)
/// are kept from the cached document when the event lacks them.
fn merge_service(old: &Value, event: &Value) -> Value {
    let mut merged = event.clone();
    if let (Some(merged), Some(old)) = (merged.as_object_mut(), old.as_object()) {
        for (key, value) in old {
            if key != "state" && key != "faults" && !merged.contains_key(key) {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    merged
}

/// Replaces the document with the same id, appends a new one, removes a deleted one.
fn upsert(docs: &mut Vec<Value>, doc: &Value) {
    let Some(id) = text(doc, "id") else {
        return;
    };
    let position = docs.iter().position(|d| text(d, "id") == Some(id));
    match (position, is_deleted(doc)) {
        (Some(i), true) => {
            docs.remove(i);
        }
        (Some(i), false) => docs[i] = doc.clone(),
        (None, false) => docs.push(doc.clone()),
        (None, true) => {}
    }
}

#[cfg(test)]
mod tests {
    use bshb_ha::{AlarmState, Platform};

    use super::*;

    const ROOT: &str = "00-00-00-00-00-01";
    const PLUG: &str = "hdm:ZigBee:0000000000000010";
    const PLUG_SWITCH: &str = "hdm:ZigBee:0000000000000010_PowerSwitch_switch";

    fn plug(status: &str) -> Value {
        json!({"@type": "device", "id": PLUG, "rootDeviceId": ROOT, "deviceModel": "PLUG_COMPACT",
            "name": "Plug", "roomId": "hz_1", "status": status, "manufacturer": "BOSCH",
            "deviceServiceIds": ["PowerSwitch"]})
    }

    fn power(on: bool) -> Value {
        json!({"@type": "DeviceServiceData", "id": "PowerSwitch", "deviceId": PLUG,
            "state": {"@type": "powerSwitchState", "switchState": if on { "ON" } else { "OFF" }}})
    }

    fn documents() -> Documents {
        Documents {
            information: Some(json!({"version": "10.0"})),
            devices: vec![plug("AVAILABLE")],
            services: vec![power(false)],
            rooms: vec![json!({"@type": "room", "id": "hz_1", "name": "Kitchen"})],
            scenarios: vec![json!({"@type": "scenario", "id": "s1", "name": "Movie"})],
            user_defined_states: vec![
                json!({"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": true}),
                json!({"@type": "userDefinedState", "id": "u2", "name": "Old", "state": true, "deleted": true}),
            ],
            system: BTreeMap::new(),
        }
    }

    fn fixture() -> Installation {
        let value: Value = serde_json::from_str(include_str!(
            "../../bshb-ha/tests/fixtures/installation.json"
        ))
        .unwrap();
        Installation::new(Documents::from_value(&value))
    }

    #[test]
    fn snapshot_has_controller_devices_and_entities() {
        let inst = Installation::new(documents());
        assert_eq!(inst.controller_id(), ROOT);
        let snapshot = inst.snapshot();
        assert_eq!(snapshot.controller.id, ROOT);
        assert_eq!(snapshot.controller.sw_version.as_deref(), Some("10.0"));
        assert_eq!(snapshot.devices.len(), 1);
        assert_eq!(
            snapshot.devices[0].suggested_area.as_deref(),
            Some("Kitchen")
        );
        assert_eq!(snapshot.devices[0].via_device.as_deref(), Some(ROOT));
        let ids: Vec<&str> = snapshot
            .entities
            .iter()
            .map(|e| e.unique_id.as_str())
            .collect();
        assert!(ids.contains(&PLUG_SWITCH), "{ids:?}");
        assert!(ids.contains(&"00-00-00-00-00-01_scenario_s1"));
        assert!(ids.contains(&"00-00-00-00-00-01_userdefinedstate_u1"));
        assert!(!ids.iter().any(|id| id.ends_with("_u2")), "deleted state");
        assert_eq!(ids, inst.unique_ids().collect::<Vec<_>>());
    }

    #[test]
    fn snapshot_lists_parent_devices_before_their_children() {
        let snapshot = fixture().snapshot();
        let position = |id: &str| snapshot.devices.iter().position(|d| d.id == id);
        let thermostat = &snapshot.devices[position("hdm:ZigBee:0000000000000002").unwrap()];
        assert_eq!(
            thermostat.via_device.as_deref(),
            Some("roomClimateControl_hz_1")
        );
        for device in &snapshot.devices {
            let via = device.via_device.as_deref().unwrap();
            if via != snapshot.controller.id {
                assert!(position(via) < position(&device.id), "{}", device.id);
            }
        }
    }

    #[test]
    fn devices_with_a_parent_outside_the_snapshot_attach_to_the_controller() {
        let mut documents = documents();
        documents.devices[0]["parentDeviceId"] = json!("roomClimateControl_hz_9");
        let snapshot = Installation::new(documents).snapshot();
        assert_eq!(snapshot.devices[0].via_device.as_deref(), Some(ROOT));
    }

    #[test]
    fn snapshot_entities_carry_english_object_ids() {
        let value: Value = serde_json::from_str(include_str!(
            "../../bshb-ha/tests/fixtures/installation.json"
        ))
        .unwrap();
        let mut documents = Documents::from_value(&value);
        documents.information = Some(json!({"version": "10.0"}));
        let snapshot = Installation::new(documents).snapshot();
        let object_id = |unique_id: &str| {
            snapshot
                .entities
                .iter()
                .find(|e| e.unique_id == unique_id)
                .and_then(|e| e.object_id.clone())
        };
        for (unique_id, expected) in [
            (
                "roomClimateControl_hz_1_RoomClimateControl_climate",
                "living_room",
            ),
            (
                "hdm:ZigBee:0000000000000002_Thermostat_child_lock",
                "radiator_thermostat_1_child_lock",
            ),
            (
                "hdm:ZigBee:0000000000000001_ShutterContact_contact",
                "window_contact_1",
            ),
            (
                "smokeDetectionSystem_SurveillanceAlarm_smoke",
                "smoke_detection_system",
            ),
            (
                "00-00-00-00-00-01_controller_firmware",
                "smart_home_controller_firmware",
            ),
        ] {
            assert_eq!(
                object_id(unique_id).as_deref(),
                Some(expected),
                "{unique_id}"
            );
        }
        assert!(snapshot.entities.iter().all(|e| e.object_id.is_some()));
    }

    #[test]
    fn values_come_from_service_and_user_defined_states() {
        let inst = Installation::new(documents());
        assert_eq!(inst.value(PLUG_SWITCH), Some(HaValue::Bool(false)));
        assert_eq!(
            inst.value("00-00-00-00-00-01_userdefinedstate_u1"),
            Some(HaValue::Bool(true))
        );
        assert_eq!(inst.value("missing"), None);
        assert!(inst.is_available(PLUG));
        assert!(inst.is_available(ROOT));
        assert!(!inst.is_available("hdm:ZigBee:unknown"));
    }

    #[test]
    fn service_events_change_the_entities_of_their_source() {
        let mut inst = Installation::new(documents());
        let applied = inst.apply(&power(true));
        assert_eq!(applied.changed, BTreeSet::from([PLUG_SWITCH.to_owned()]));
        assert!(!applied.structure_changed);
        assert_eq!(inst.value(PLUG_SWITCH), Some(HaValue::Bool(true)));
        // other devices' services do not touch the plug
        let other = json!({"@type": "DeviceServiceData", "id": "PowerSwitch", "deviceId": "x", "state": {}});
        assert!(inst.apply(&other).is_empty());
        // unknown and malformed events are ignored
        assert!(
            inst.apply(&json!({"@type": "somethingNew", "id": "m"}))
                .is_empty()
        );
        assert!(inst.apply(&json!("garbage")).is_empty());
    }

    #[test]
    fn service_events_keep_operations() {
        let old = json!({"id": "PowerMeter", "deviceId": "d", "operations": ["reset"], "state": {"a": 1}, "faults": {"entries": []}});
        let event = json!({"@type": "DeviceServiceData", "id": "PowerMeter", "deviceId": "d", "state": {"a": 2}});
        let merged = merge_service(&old, &event);
        assert_eq!(merged["operations"], json!(["reset"]));
        assert_eq!(merged["state"], json!({"a": 2}));
        assert!(merged.get("faults").is_none(), "faults cleared");
    }

    #[test]
    fn device_status_changes_availability() {
        let mut inst = Installation::new(documents());
        let applied = inst.apply(&plug("UNAVAILABLE"));
        assert_eq!(applied.changed, BTreeSet::from([PLUG_SWITCH.to_owned()]));
        assert!(!applied.structure_changed);
        assert!(!inst.is_available(PLUG));
        // the same status again changes nothing
        assert!(inst.apply(&plug("UNAVAILABLE")).is_empty());
    }

    #[test]
    fn structural_changes_are_reported() {
        let mut inst = Installation::new(documents());
        let mut renamed = plug("AVAILABLE");
        renamed["name"] = json!("Lamp");
        assert!(inst.apply(&renamed).structure_changed);
        let mut new_device = plug("AVAILABLE");
        new_device["id"] = json!("hdm:ZigBee:0000000000000011");
        let applied = inst.apply(&new_device);
        assert!(applied.structure_changed);
        assert!(
            inst.entity("hdm:ZigBee:0000000000000011_PowerSwitch_switch")
                .is_some()
        );
        let mut deleted = plug("AVAILABLE");
        deleted["deleted"] = json!(true);
        let applied = inst.apply(&deleted);
        assert!(applied.structure_changed);
        assert!(applied.changed.contains(PLUG_SWITCH));
        assert!(inst.entity(PLUG_SWITCH).is_none());
        // a room rename only changes suggested areas of new devices
        assert!(
            inst.apply(&json!({"@type": "room", "id": "hz_1", "name": "Hall"}))
                .is_empty()
        );
    }

    #[test]
    fn scenarios_and_user_defined_states() {
        let mut inst = Installation::new(documents());
        let uds = "00-00-00-00-00-01_userdefinedstate_u1";
        let applied = inst.apply(
            &json!({"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": false}),
        );
        assert_eq!(applied.changed, BTreeSet::from([uds.to_owned()]));
        assert!(!applied.structure_changed);
        assert_eq!(inst.value(uds), Some(HaValue::Bool(false)));
        let applied = inst.apply(
            &json!({"@type": "userDefinedState", "id": "u3", "name": "New", "state": false}),
        );
        assert!(applied.structure_changed);
        assert!(
            inst.apply(&json!({"@type": "scenario", "id": "s1", "name": "Cinema"}))
                .structure_changed
        );
        assert!(
            inst.apply(&json!({"@type": "scenario", "id": "s1", "name": "Cinema"}))
                .is_empty()
        );
        assert!(
            inst.apply(&json!({"@type": "scenario", "id": "s1", "deleted": true}))
                .structure_changed
        );
        assert!(inst.entity("00-00-00-00-00-01_scenario_s1").is_none());
    }

    #[test]
    fn replace_reports_everything_changed() {
        let mut inst = Installation::new(documents());
        let mut docs = documents();
        docs.services = vec![power(true)];
        let applied = inst.replace(docs.clone());
        assert!(!applied.structure_changed);
        assert_eq!(applied.changed.len(), inst.unique_ids().count());
        assert_eq!(inst.value(PLUG_SWITCH), Some(HaValue::Bool(true)));
        docs.scenarios.clear();
        assert!(inst.replace(docs).structure_changed);
    }

    #[test]
    fn motion_expiries_follow_events_and_refreshes() {
        const MD: &str = "hdm:ZigBee:0000000000000020";
        const MOTION: &str = "hdm:ZigBee:0000000000000020_LatestMotion_motion_detected";
        // 2999-01-01T00:00:00Z plus the hold time of three minutes
        const FUTURE_EXPIRY: u64 = 32_472_144_000_000 + 180_000;
        let motion = |at: &str| {
            json!({"@type": "DeviceServiceData", "id": "LatestMotion", "deviceId": MD,
                "state": {"@type": "latestMotionState", "latestMotionDetected": at}})
        };
        let mut docs = documents();
        docs.devices
            .push(json!({"@type": "device", "id": MD, "rootDeviceId": ROOT,
            "deviceModel": "MD", "name": "Hall", "status": "AVAILABLE",
            "deviceServiceIds": ["LatestMotion"]}));
        docs.services.push(motion("2000-01-01T00:00:00Z"));
        let mut inst = Installation::new(docs.clone());
        assert_eq!(inst.value(MOTION), Some(HaValue::Bool(false)));
        assert_eq!(inst.expires_at(MOTION), None);
        assert_eq!(inst.next_expiry(), None);

        inst.apply(&motion("2999-01-01T00:00:00Z"));
        assert_eq!(inst.value(MOTION), Some(HaValue::Bool(true)));
        assert_eq!(inst.expires_at(MOTION), Some(FUTURE_EXPIRY));
        assert_eq!(inst.next_expiry(), Some(FUTURE_EXPIRY));
        assert!(inst.expire().is_empty(), "not yet");
        assert_eq!(inst.next_expiry(), Some(FUTURE_EXPIRY));

        inst.replace(docs);
        assert_eq!(inst.value(MOTION), Some(HaValue::Bool(false)));
        assert_eq!(inst.next_expiry(), None);
        assert_eq!(inst.expires_at("nope"), None);
    }

    #[test]
    fn a_complete_installation() {
        let inst = fixture();
        let snapshot = inst.snapshot();
        assert_eq!(snapshot.controller.id, ROOT);
        // the camera and the Hue bridge manager have no entities
        assert_eq!(snapshot.devices.len(), 21);
        assert!(snapshot.entities.len() > 100);
        let alarm = snapshot
            .entities
            .iter()
            .find(|e| e.platform == Platform::AlarmControlPanel)
            .unwrap();
        assert_eq!(
            inst.value(&alarm.unique_id),
            Some(HaValue::Alarm(AlarmState::ArmedAway))
        );
        let diagnostics = inst.diagnostics();
        assert_eq!(diagnostics["devices"].as_array().map(Vec::len), Some(23));
        let text = diagnostics.to_string();
        assert!(!text.contains("hdm:ZigBee"), "no device ids in diagnostics");
        assert!(!text.contains(ROOT));
        assert!(text.contains("device_2"));
    }

    #[test]
    fn controller_id_is_the_most_common_root() {
        assert_eq!(controller_id(&[]), DEFAULT_CONTROLLER_ID);
        let devices = [
            json!({"rootDeviceId": "a"}),
            json!({"rootDeviceId": "b"}),
            json!({"rootDeviceId": "b"}),
        ];
        assert_eq!(controller_id(&devices), "b");
    }
}
