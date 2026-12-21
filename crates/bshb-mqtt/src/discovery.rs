//! Home Assistant MQTT discovery payloads (one config per entity).
//!
//! - `unique_id` and device identifiers are the `bshb-ha` ids with the prefix `bshb_`.
//! - Names follow `has_entity_name`: `name: null` for the main entity of a device, the
//!   translated name otherwise; omitted when Home Assistant names the entity after its
//!   device class.
//! - Availability: the bridge state and, for devices of the controller, the device's own
//!   availability topic (`availability_mode: all`).
//! - Entities with extra state attributes read them from `json_attributes_topic`.
//! - Device triggers (key presses) are `device_automation` configs that listen to the state
//!   topic of their event entity.

use bshb_ha::{
    ColorMode, DeviceTrigger, EntityCategory, EntityDescription, Features, HaDevice, HvacMode,
    Language, Platform, StateClass, display_name,
};
use serde_json::{Map, Value, json};

use crate::command::{
    ARM_AWAY, ARM_CUSTOM_BYPASS, ARM_HOME, CLOSE, DISARM, MODE, OPEN, POSITION, PRESET, STOP,
    TEMPERATURE,
};
use crate::state::{OFF, ON, color_mode};
use crate::topics::{EntityPath, Topics};

/// Prefix of unique ids and device identifiers.
pub const ID_PREFIX: &str = "bshb_";

const ORIGIN_NAME: &str = "bshb-mqtt";
/// Discovery component of device triggers.
const DEVICE_AUTOMATION: &str = "device_automation";
const SUPPORT_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// Settings shared by all discovery payloads.
#[derive(Debug, Clone)]
pub struct Discovery<'a> {
    pub topics: &'a Topics,
    pub language: Language,
    /// Bridge version for the `origin` block.
    pub version: &'a str,
}

/// One discovery config.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub topic: String,
    pub payload: Value,
}

impl Discovery<'_> {
    /// Discovery config of `entity` of `device`. `availability` is the device's availability
    /// topic, if it has one.
    pub fn entity(
        &self,
        entity: &EntityDescription,
        device: &HaDevice,
        availability: Option<&str>,
    ) -> Config {
        let path = EntityPath::of(entity);
        let mut c = Map::new();
        c.insert(
            "unique_id".into(),
            json!(format!("{ID_PREFIX}{}", entity.unique_id)),
        );
        if let Some(object_id) = &entity.object_id {
            // English entity id for new entities; Home Assistant keeps registered ones.
            c.insert(
                "default_entity_id".into(),
                json!(format!("{}.{object_id}", entity.platform.as_str())),
            );
        }
        if entity.use_device_name {
            c.insert("name".into(), Value::Null);
        } else if let Some(name) = display_name(entity, self.language) {
            c.insert("name".into(), json!(name));
        }
        c.insert("device".into(), device_block(device));
        c.insert("origin".into(), self.origin());
        c.insert("availability".into(), self.availability(availability));
        c.insert("availability_mode".into(), json!("all"));
        insert_opt(&mut c, "device_class", entity.device_class.as_deref());
        insert_opt(&mut c, "icon", entity.icon.as_deref());
        if let Some(category) = entity.entity_category {
            c.insert(
                "entity_category".into(),
                json!(match category {
                    EntityCategory::Config => "config",
                    EntityCategory::Diagnostic => "diagnostic",
                }),
            );
        }
        if !entity.enabled_by_default {
            c.insert("enabled_by_default".into(), json!(false));
        }
        if entity.has_attributes {
            c.insert(
                "json_attributes_topic".into(),
                json!(self.topics.attributes(&path)),
            );
        }
        let state = self.topics.state(&path);
        let command = |sub: Option<&str>| json!(self.topics.command(&path, sub));
        match entity.platform {
            Platform::Sensor => {
                c.insert("state_topic".into(), json!(state));
                insert_opt(&mut c, "unit_of_measurement", entity.unit.as_deref());
                if let Some(class) = entity.state_class {
                    c.insert("state_class".into(), json!(state_class(class)));
                }
                if let Some(precision) = entity.suggested_display_precision {
                    c.insert("suggested_display_precision".into(), json!(precision));
                }
                if !entity.options.is_empty() {
                    c.insert("options".into(), json!(entity.options));
                }
            }
            Platform::BinarySensor => {
                c.insert("state_topic".into(), json!(state));
                c.insert("payload_on".into(), json!(ON));
                c.insert("payload_off".into(), json!(OFF));
            }
            Platform::Switch => {
                c.insert("state_topic".into(), json!(state));
                c.insert("command_topic".into(), command(None));
                c.insert("payload_on".into(), json!(ON));
                c.insert("payload_off".into(), json!(OFF));
            }
            Platform::Button => {
                c.insert("command_topic".into(), command(None));
                c.insert("payload_press".into(), json!("PRESS"));
            }
            Platform::Update => {
                c.insert("state_topic".into(), json!(state));
                c.insert("command_topic".into(), command(None));
                c.insert("payload_install".into(), json!("INSTALL"));
                c.insert("device_class".into(), json!("firmware"));
            }
            Platform::Number => {
                c.insert("state_topic".into(), json!(state));
                c.insert("command_topic".into(), command(None));
                insert_opt(&mut c, "unit_of_measurement", entity.unit.as_deref());
                insert_num(&mut c, "min", entity.min);
                insert_num(&mut c, "max", entity.max);
                insert_num(&mut c, "step", entity.step);
            }
            Platform::Select => {
                c.insert("state_topic".into(), json!(state));
                c.insert("command_topic".into(), command(None));
                c.insert("options".into(), json!(entity.options));
            }
            Platform::Event => {
                c.insert("state_topic".into(), json!(state));
                if let Features::Event { event_types } = &entity.features {
                    c.insert("event_types".into(), json!(event_types));
                }
            }
            Platform::Climate => climate(&mut c, entity, &state, &command),
            Platform::AlarmControlPanel => alarm(&mut c, entity, &state, command(None)),
            Platform::Cover => cover(&mut c, entity, &state, &command),
            Platform::Light => light(&mut c, entity, &state, command(None)),
        }
        Config {
            topic: self
                .topics
                .discovery(entity.platform.as_str(), &entity.unique_id),
            payload: Value::Object(c),
        }
    }

    /// Device trigger `trigger` of the event entity `event` of `device`: fires when the event
    /// entity publishes an event of the trigger's event type.
    pub fn device_trigger(
        &self,
        trigger: &DeviceTrigger,
        event: &EntityDescription,
        device: &HaDevice,
    ) -> Config {
        let path = EntityPath::of(event);
        let payload = json!({
            "automation_type": "trigger",
            "type": trigger.trigger_type,
            "subtype": trigger.subtype,
            "topic": self.topics.state(&path),
            "value_template": field("event_type"),
            "payload": trigger.event_type,
            "device": device_block(device),
            "origin": self.origin(),
        });
        Config {
            topic: self.topics.discovery(
                DEVICE_AUTOMATION,
                &format!("{}_{}", event.unique_id, trigger.event_type),
            ),
            payload,
        }
    }

    /// Connectivity sensor of the bridge itself, attached to the controller device.
    pub fn bridge(&self, controller: &HaDevice) -> Config {
        let unique_id = format!("{}_bridge", controller.id);
        let name = match self.language {
            Language::De => "Bridge-Verbindung",
            Language::En => "Bridge connection",
        };
        let payload = json!({
            "unique_id": format!("{ID_PREFIX}{unique_id}"),
            "name": name,
            "device": device_block(controller),
            "origin": self.origin(),
            "device_class": "connectivity",
            "entity_category": "diagnostic",
            "state_topic": self.topics.bridge_state(),
            "payload_on": "online",
            "payload_off": "offline",
        });
        Config {
            topic: self
                .topics
                .discovery(Platform::BinarySensor.as_str(), &unique_id),
            payload,
        }
    }

    fn origin(&self) -> Value {
        json!({"name": ORIGIN_NAME, "sw_version": self.version, "support_url": SUPPORT_URL})
    }

    fn availability(&self, device: Option<&str>) -> Value {
        let mut list = vec![json!({"topic": self.topics.bridge_state()})];
        if let Some(topic) = device {
            list.push(json!({"topic": topic}));
        }
        Value::Array(list)
    }
}

fn device_block(device: &HaDevice) -> Value {
    let mut d = Map::new();
    d.insert(
        "identifiers".into(),
        json!(
            device
                .identifiers
                .iter()
                .map(|i| format!("{ID_PREFIX}{i}"))
                .collect::<Vec<_>>()
        ),
    );
    d.insert("name".into(), json!(device.name));
    d.insert("manufacturer".into(), json!(device.manufacturer));
    insert_opt(&mut d, "model", device.model.as_deref());
    insert_opt(&mut d, "serial_number", device.serial_number.as_deref());
    insert_opt(&mut d, "sw_version", device.sw_version.as_deref());
    insert_opt(&mut d, "suggested_area", device.suggested_area.as_deref());
    if let Some(via) = &device.via_device {
        d.insert("via_device".into(), json!(format!("{ID_PREFIX}{via}")));
    }
    Value::Object(d)
}

fn insert_opt(map: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        map.insert(key.into(), json!(value));
    }
}

fn insert_num(map: &mut Map<String, Value>, key: &str, value: Option<f64>) {
    if let Some(value) = value.filter(|v| v.is_finite()) {
        map.insert(key.into(), json!(value));
    }
}

fn state_class(class: StateClass) -> &'static str {
    match class {
        StateClass::Measurement => "measurement",
        StateClass::Total => "total",
        StateClass::TotalIncreasing => "total_increasing",
    }
}

fn hvac_mode(mode: HvacMode) -> &'static str {
    match mode {
        HvacMode::Off => "off",
        HvacMode::Heat => "heat",
        HvacMode::Cool => "cool",
        HvacMode::Auto => "auto",
    }
}

/// Template reading one field of the JSON state; `None` (unknown) when the field is null.
fn field(name: &str) -> String {
    format!("{{{{ value_json.{name} }}}}")
}

fn climate(
    c: &mut Map<String, Value>,
    entity: &EntityDescription,
    state: &str,
    command: &dyn Fn(Option<&str>) -> Value,
) {
    let Features::Climate {
        hvac_modes,
        preset_modes,
        min_temp,
        max_temp,
        target_temperature_step,
    } = &entity.features
    else {
        return;
    };
    for (topic, template, value) in [
        (
            "current_temperature_topic",
            "current_temperature_template",
            "current_temperature",
        ),
        (
            "temperature_state_topic",
            "temperature_state_template",
            "target_temperature",
        ),
        ("mode_state_topic", "mode_state_template", "hvac_mode"),
        ("action_topic", "action_template", "hvac_action"),
    ] {
        c.insert(topic.into(), json!(state));
        c.insert(template.into(), json!(field(value)));
    }
    c.insert(
        "temperature_command_topic".into(),
        command(Some(TEMPERATURE)),
    );
    c.insert("mode_command_topic".into(), command(Some(MODE)));
    c.insert(
        "modes".into(),
        json!(hvac_modes.iter().map(|m| hvac_mode(*m)).collect::<Vec<_>>()),
    );
    // "none" is implicit in Home Assistant and must not be listed.
    let presets: Vec<&String> = preset_modes.iter().filter(|p| *p != "none").collect();
    if !presets.is_empty() {
        c.insert("preset_modes".into(), json!(presets));
        c.insert("preset_mode_state_topic".into(), json!(state));
        c.insert(
            "preset_mode_value_template".into(),
            json!(field("preset_mode")),
        );
        c.insert("preset_mode_command_topic".into(), command(Some(PRESET)));
    }
    c.insert("min_temp".into(), json!(min_temp));
    c.insert("max_temp".into(), json!(max_temp));
    c.insert("temp_step".into(), json!(target_temperature_step));
    c.insert("precision".into(), json!(0.1));
    c.insert("temperature_unit".into(), json!("C"));
    c.insert("optimistic".into(), json!(false));
}

fn alarm(c: &mut Map<String, Value>, entity: &EntityDescription, state: &str, command: Value) {
    c.insert("state_topic".into(), json!(state));
    c.insert("command_topic".into(), command);
    let mut features = Vec::new();
    let mut code_arm_required = false;
    if let Features::AlarmControlPanel {
        arm_home,
        arm_away,
        arm_custom_bypass,
        code_arm_required: code,
    } = entity.features
    {
        for (supported, name) in [
            (arm_home, "arm_home"),
            (arm_away, "arm_away"),
            (arm_custom_bypass, "arm_custom_bypass"),
        ] {
            if supported {
                features.push(name);
            }
        }
        code_arm_required = code;
    }
    c.insert("supported_features".into(), json!(features));
    c.insert("code_arm_required".into(), json!(code_arm_required));
    c.insert("code_disarm_required".into(), json!(false));
    c.insert("payload_arm_home".into(), json!(ARM_HOME));
    c.insert("payload_arm_away".into(), json!(ARM_AWAY));
    c.insert("payload_arm_custom_bypass".into(), json!(ARM_CUSTOM_BYPASS));
    c.insert("payload_disarm".into(), json!(DISARM));
}

fn cover(
    c: &mut Map<String, Value>,
    entity: &EntityDescription,
    state: &str,
    command: &dyn Fn(Option<&str>) -> Value,
) {
    let (set_position, stop) = match entity.features {
        Features::Cover { set_position, stop } => (set_position, stop),
        _ => (false, false),
    };
    c.insert("state_topic".into(), json!(state));
    c.insert("value_template".into(), json!(field("state")));
    c.insert("command_topic".into(), command(None));
    c.insert("payload_open".into(), json!(OPEN));
    c.insert("payload_close".into(), json!(CLOSE));
    c.insert(
        "payload_stop".into(),
        if stop { json!(STOP) } else { Value::Null },
    );
    c.insert("position_topic".into(), json!(state));
    // An empty payload (unknown position) is ignored by Home Assistant.
    c.insert(
        "position_template".into(),
        json!("{% if value_json.position is not none %}{{ value_json.position }}{% endif %}"),
    );
    if set_position {
        c.insert("set_position_topic".into(), command(Some(POSITION)));
    }
    c.insert("optimistic".into(), json!(false));
}

fn light(c: &mut Map<String, Value>, entity: &EntityDescription, state: &str, command: Value) {
    c.insert("schema".into(), json!("json"));
    c.insert("state_topic".into(), json!(state));
    c.insert("command_topic".into(), command);
    let Features::Light {
        color_modes,
        min_color_temp_kelvin,
        max_color_temp_kelvin,
    } = &entity.features
    else {
        return;
    };
    c.insert(
        "supported_color_modes".into(),
        json!(
            color_modes
                .iter()
                .map(|m| color_mode(*m))
                .collect::<Vec<_>>()
        ),
    );
    let dimmable = color_modes.iter().any(|m| *m != ColorMode::Onoff);
    c.insert("brightness".into(), json!(dimmable));
    if dimmable {
        c.insert("brightness_scale".into(), json!(255));
    }
    if color_modes.contains(&ColorMode::ColorTemp) {
        c.insert("color_temp_kelvin".into(), json!(true));
        if let Some(min) = min_color_temp_kelvin {
            c.insert("min_kelvin".into(), json!(min));
        }
        if let Some(max) = max_color_temp_kelvin {
            c.insert("max_kelvin".into(), json!(max));
        }
    }
}

#[cfg(test)]
mod tests {
    use bshb_ha::{controller_device, device_triggers, entities, ha_device};

    use super::*;

    fn discovery(topics: &Topics) -> Discovery<'_> {
        Discovery {
            topics,
            language: Language::En,
            version: "1.2.3",
        }
    }

    #[test]
    fn sensor_config() {
        let topics = Topics::new("bshb", "homeassistant");
        let device = json!({"id": "hdm:ZigBee:1", "rootDeviceId": "00-01", "name": "Hall",
            "deviceModel": "TWINGUARD", "manufacturer": "BOSCH", "roomId": "hz_1", "serial": "1",
            "deviceServiceIds": ["TemperatureLevel"]});
        let rooms = [json!({"id": "hz_1", "name": "Hall"})];
        let ha = ha_device(&device, &rooms).unwrap();
        let mut e = entities(&device, &[]).remove(0);
        e.object_id = Some("hall_temperature".into());
        let config = discovery(&topics).entity(&e, &ha, Some("bshb/hdm_ZigBee_1/availability"));
        assert_eq!(
            config.topic,
            "homeassistant/sensor/bshb/hdm_ZigBee_1_TemperatureLevel_temperature/config"
        );
        assert_eq!(
            config.payload,
            json!({
                "unique_id": "bshb_hdm:ZigBee:1_TemperatureLevel_temperature",
                "default_entity_id": "sensor.hall_temperature",
                "device": {
                    "identifiers": ["bshb_hdm:ZigBee:1"], "name": "Hall", "manufacturer": "Bosch",
                    "model": "TWINGUARD", "serial_number": "1", "suggested_area": "Hall",
                    "via_device": "bshb_00-01"
                },
                "origin": {"name": "bshb-mqtt", "sw_version": "1.2.3", "support_url": SUPPORT_URL},
                "availability": [{"topic": "bshb/bridge/state"}, {"topic": "bshb/hdm_ZigBee_1/availability"}],
                "availability_mode": "all",
                "device_class": "temperature",
                "state_class": "measurement",
                "unit_of_measurement": "°C",
                "suggested_display_precision": 1,
                "state_topic": "bshb/hdm_ZigBee_1/TemperatureLevel_temperature"
            })
        );
    }

    #[test]
    fn bridge_sensor() {
        let topics = Topics::new("bshb", "homeassistant");
        let controller = controller_device("00-01", None);
        let config = discovery(&topics).bridge(&controller);
        assert_eq!(
            config.topic,
            "homeassistant/binary_sensor/bshb/00-01_bridge/config"
        );
        assert_eq!(config.payload["state_topic"], "bshb/bridge/state");
        assert_eq!(
            config.payload["device"]["identifiers"],
            json!(["bshb_00-01"])
        );
        assert!(config.payload.get("availability").is_none());
    }

    #[test]
    fn attributes_topic_only_with_attributes() {
        let topics = Topics::new("bshb", "homeassistant");
        let device = json!({"id": "hdm:ZigBee:1", "deviceModel": "TWINGUARD",
            "deviceServiceIds": ["TemperatureLevel"]});
        let ha = ha_device(&device, &[]).unwrap();
        let mut e = entities(&device, &[]).remove(0);
        assert!(!e.has_attributes);
        let config = discovery(&topics).entity(&e, &ha, None);
        assert!(config.payload.get("json_attributes_topic").is_none());
        e.has_attributes = true;
        let config = discovery(&topics).entity(&e, &ha, None);
        assert_eq!(
            config.payload["json_attributes_topic"],
            "bshb/hdm_ZigBee_1/TemperatureLevel_temperature/attributes"
        );
    }

    #[test]
    fn device_trigger_listens_to_the_event_entity() {
        let topics = Topics::new("bshb", "homeassistant");
        let device = json!({"id": "hdm:ZigBee:2", "rootDeviceId": "00-01", "name": "Switch",
            "deviceModel": "SWITCH2", "deviceServiceIds": ["Keypad"]});
        let ha = ha_device(&device, &[]).unwrap();
        let event = entities(&device, &[])
            .into_iter()
            .find(|e| e.platform == Platform::Event)
            .unwrap();
        let trigger = device_triggers(&event).remove(0);
        let config = discovery(&topics).device_trigger(&trigger, &event, &ha);
        assert_eq!(
            config.topic,
            format!(
                "homeassistant/device_automation/bshb/{}/config",
                crate::topics::sanitize(&format!("{}_{}", event.unique_id, trigger.event_type))
            )
        );
        let path = EntityPath::of(&event);
        assert_eq!(
            config.payload,
            json!({
                "automation_type": "trigger",
                "type": trigger.trigger_type,
                "subtype": trigger.subtype,
                "topic": topics.state(&path),
                "value_template": "{{ value_json.event_type }}",
                "payload": trigger.event_type,
                "device": device_block(&ha),
                "origin": {"name": "bshb-mqtt", "sw_version": "1.2.3", "support_url": SUPPORT_URL},
            })
        );
    }

    #[test]
    fn templates_read_json_fields() {
        assert_eq!(field("hvac_mode"), "{{ value_json.hvac_mode }}");
    }
}
