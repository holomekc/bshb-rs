//! Entity descriptions of a device.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::model::{EntityDescription, Features, Platform};
use crate::spec::{Bound, Kind, SPECS, Spec, When};
use crate::states::ServiceStates;
use crate::{alarm, climate, cover, event, light, schema};

/// What the mapping knows about one device while describing it.
#[derive(Debug)]
pub(crate) struct Ctx<'a> {
    pub(crate) device_id: &'a str,
    pub(crate) model: &'a str,
    pub(crate) profile: &'a str,
    pub(crate) service_ids: Vec<&'a str>,
    pub(crate) states: ServiceStates<'a>,
    documents: BTreeMap<&'a str, &'a Value>,
}

impl<'a> Ctx<'a> {
    fn new(device: &'a Value, services: &'a [Value]) -> Option<Self> {
        let device_id = device.get("id").and_then(Value::as_str)?;
        let text = |key: &str| device.get(key).and_then(Value::as_str).unwrap_or_default();
        let service_ids = device
            .get("deviceServiceIds")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let documents = services
            .iter()
            .filter(|s| s.get("deviceId").and_then(Value::as_str) == Some(device_id))
            .filter_map(|s| Some((s.get("id").and_then(Value::as_str)?, s)))
            .collect();
        Some(Self {
            device_id,
            model: text("deviceModel"),
            profile: text("profile"),
            service_ids,
            states: ServiceStates::for_device(device_id, services),
            documents,
        })
    }

    pub(crate) fn has_service(&self, service_id: &str) -> bool {
        self.service_ids.contains(&service_id)
    }

    fn has_operation(&self, service_id: &str, operation: &str) -> bool {
        schema::has_operation(service_id, operation)
            || self
                .documents
                .get(service_id)
                .and_then(|d| d.get("operations"))
                .and_then(Value::as_array)
                .is_some_and(|ops| ops.iter().any(|o| o.as_str() == Some(operation)))
    }

    fn matches(&self, spec: &Spec) -> bool {
        match spec.when {
            When::Always => true,
            When::HasField(field) => self.states.field(spec.service, field).is_some(),
            When::LacksService(service) => !self.has_service(service),
            When::Models(models) => models.contains(&self.model),
            When::NotModels(models) => !models.contains(&self.model),
            When::Profiles(profiles) => profiles.contains(&self.profile),
            When::NotProfiles(profiles) => !profiles.contains(&self.profile),
            When::Operation(operation) => self.has_operation(spec.service, operation),
        }
    }
}

/// Entity descriptions of an SHC device (`/devices` document). `services` are
/// `DeviceServiceData` documents (`/services`, may include other devices); their states provide
/// dynamic attributes such as number ranges or supported modes. Services the mapping does not
/// know yield no entities.
pub fn entities(device: &Value, services: &[Value]) -> Vec<EntityDescription> {
    let Some(ctx) = Ctx::new(device, services) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &service in &ctx.service_ids {
        for spec in SPECS
            .iter()
            .filter(|s| s.service == service && ctx.matches(s))
        {
            out.push(describe(spec, &ctx));
        }
        match service {
            climate::SERVICE => out.push(climate::describe(&ctx)),
            alarm::SERVICE => out.push(alarm::describe(&ctx)),
            cover::SERVICE => out.push(cover::describe(&ctx)),
            event::KEYPAD => out.push(event::describe_keypad(&ctx)),
            event::MOTION => out.push(event::describe_motion(&ctx)),
            _ => out.extend(light::describe(&ctx, service)),
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|e| seen.insert(e.unique_id.clone()));
    out
}

pub(crate) fn unique_id(device_id: &str, service_id: &str, role: &str) -> String {
    format!("{device_id}_{service_id}_{role}")
}

/// A description with defaults: enabled, no name, no attributes, sourced from `service_id`.
pub(crate) fn base(
    device_id: &str,
    service_id: &str,
    role: &str,
    platform: Platform,
) -> EntityDescription {
    EntityDescription {
        unique_id: unique_id(device_id, service_id, role),
        device_id: device_id.to_owned(),
        service_id: service_id.to_owned(),
        role: role.to_owned(),
        platform,
        use_device_name: false,
        name: None,
        translation_key: None,
        device_class: None,
        state_class: None,
        unit: None,
        entity_category: None,
        enabled_by_default: true,
        icon: None,
        suggested_display_precision: None,
        options: Vec::new(),
        min: None,
        max: None,
        step: None,
        sources: vec![service_id.to_owned()],
        features: Features::None,
        has_attributes: false,
        object_id: None,
    }
}

/// HA option key of an SHC enum value: `MODE_SILENT` → `mode_silent`.
pub(crate) fn option_key(raw: &str) -> String {
    raw.to_ascii_lowercase()
}

fn describe(spec: &Spec, ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, spec.service, spec.role, spec.kind.platform());
    e.use_device_name = spec.device_name;
    e.translation_key = spec.translation_key.map(str::to_owned);
    e.device_class = spec.device_class.map(str::to_owned);
    e.state_class = spec.state_class;
    e.unit = spec.unit.map(str::to_owned);
    e.entity_category = spec.category;
    e.enabled_by_default = spec.enabled;
    e.icon = spec.icon.map(str::to_owned);
    e.suggested_display_precision = spec.precision;
    match spec.kind {
        Kind::Enum(field) => {
            e.device_class.get_or_insert_with(|| "enum".to_owned());
            e.options = options(spec.service, field, None, ctx);
        }
        Kind::Select { field, supported } => {
            e.options = options(spec.service, field, supported, ctx);
        }
        Kind::Number { min, max, step, .. } => {
            let resolve = |Bound::Field(field, fallback)| {
                ctx.states.number(spec.service, field).unwrap_or(fallback)
            };
            e.min = Some(resolve(min));
            e.max = Some(resolve(max));
            e.step = Some(resolve(step));
        }
        _ => {}
    }
    e
}

/// Schema enum values as option keys, narrowed to the values listed in the `supported` state
/// array when the device reports one.
fn options(service: &str, field: &str, supported: Option<&str>, ctx: &Ctx) -> Vec<String> {
    let supported: Option<Vec<&str>> = supported
        .and_then(|s| ctx.states.field(service, s))
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).collect())
        .filter(|values: &Vec<&str>| !values.is_empty());
    schema::enum_values(service, field)
        .iter()
        .filter(|raw| supported.as_ref().is_none_or(|s| s.contains(&raw.as_str())))
        .map(|raw| option_key(raw))
        .collect()
}
