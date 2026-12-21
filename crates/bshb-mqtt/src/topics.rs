//! MQTT topic layout.
//!
//! ```text
//! <base>/bridge/state                      online | offline (retained, last will)
//! <base>/bridge/info                       version and counts (retained)
//! <base>/<node>/availability               online | offline of one device (retained)
//! <base>/<node>/<key>                      entity state (retained; events not retained)
//! <base>/<node>/<key>/attributes           extra state attributes, JSON (retained)
//! <base>/<node>/<key>/set                  entity command
//! <base>/<node>/<key>/<sub>/set            entity command of one attribute, e.g. `mode`
//! <prefix>/<component>/<base node>/<object>/config   discovery (retained)
//! <prefix>/status                          Home Assistant birth message
//! ```
//!
//! `<node>` is the sanitized device id, `<key>` the sanitized entity id within the device
//! (`<service>_<role>`), `<object>` the sanitized unique id and `<base node>` the sanitized
//! base topic.

use bshb_ha::EntityDescription;

const SET: &str = "set";

/// Replaces every character outside `[A-Za-z0-9_-]` with `_`, as required for discovery node
/// and object ids and convenient for topic levels.
pub fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Topic levels of one entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityPath {
    /// Sanitized device id.
    pub node: String,
    /// Sanitized entity id within the device.
    pub key: String,
}

impl EntityPath {
    pub fn of(entity: &EntityDescription) -> Self {
        let local = entity
            .unique_id
            .strip_prefix(entity.device_id.as_str())
            .and_then(|rest| rest.strip_prefix('_'))
            .unwrap_or(&entity.unique_id);
        Self {
            node: sanitize(&entity.device_id),
            key: sanitize(local),
        }
    }

    /// `<node>/<key>`, the lookup key of command routes.
    pub fn route(&self) -> String {
        format!("{}/{}", self.node, self.key)
    }
}

/// A parsed command topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandTopic<'a> {
    /// `<node>/<key>` of the entity.
    pub route: String,
    /// Attribute of the command, e.g. `mode` in `…/mode/set`.
    pub sub: Option<&'a str>,
}

/// Topic builder for one bridge instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topics {
    base: String,
    prefix: String,
}

impl Topics {
    /// `base` is the root of all bridge topics (e.g. `bshb`), `prefix` the Home Assistant
    /// discovery prefix (e.g. `homeassistant`). Surrounding slashes are removed.
    pub fn new(base: &str, prefix: &str) -> Self {
        Self {
            base: base.trim_matches('/').to_owned(),
            prefix: prefix.trim_matches('/').to_owned(),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn bridge_state(&self) -> String {
        format!("{}/bridge/state", self.base)
    }

    pub fn bridge_info(&self) -> String {
        format!("{}/bridge/info", self.base)
    }

    pub fn availability(&self, node: &str) -> String {
        format!("{}/{node}/availability", self.base)
    }

    /// State topic of an entity.
    pub fn state(&self, path: &EntityPath) -> String {
        format!("{}/{}/{}", self.base, path.node, path.key)
    }

    /// Extra state attributes of an entity.
    pub fn attributes(&self, path: &EntityPath) -> String {
        format!("{}/{}/{}/attributes", self.base, path.node, path.key)
    }

    /// Command topic of an entity, optionally for one attribute.
    pub fn command(&self, path: &EntityPath, sub: Option<&str>) -> String {
        match sub {
            Some(sub) => format!("{}/{}/{}/{sub}/{SET}", self.base, path.node, path.key),
            None => format!("{}/{}/{}/{SET}", self.base, path.node, path.key),
        }
    }

    /// Discovery config topic of an entity.
    pub fn discovery(&self, component: &str, unique_id: &str) -> String {
        format!(
            "{}/{component}/{}/{}/config",
            self.prefix,
            sanitize(&self.base),
            sanitize(unique_id)
        )
    }

    /// Home Assistant birth/last-will topic.
    pub fn ha_status(&self) -> String {
        format!("{}/status", self.prefix)
    }

    /// Filters for all command topics.
    pub fn command_filters(&self) -> [String; 2] {
        [
            format!("{}/+/+/{SET}", self.base),
            format!("{}/+/+/+/{SET}", self.base),
        ]
    }

    /// Filter for the discovery configs of this bridge (to remove stale ones).
    pub fn discovery_filter(&self) -> String {
        format!("{}/+/{}/+/config", self.prefix, sanitize(&self.base))
    }

    /// Parses `<base>/<node>/<key>[/<sub>]/set`.
    pub fn parse_command<'a>(&self, topic: &'a str) -> Option<CommandTopic<'a>> {
        let rest = topic.strip_prefix(self.base.as_str())?.strip_prefix('/')?;
        let rest = rest.strip_suffix(SET)?.strip_suffix('/')?;
        let mut levels = rest.split('/');
        let (node, key, sub) = (levels.next()?, levels.next()?, levels.next());
        if levels.next().is_some() || [Some(node), Some(key), sub].contains(&Some("")) {
            return None;
        }
        Some(CommandTopic {
            route: format!("{node}/{key}"),
            sub,
        })
    }

    /// Whether `topic` is a discovery config topic of this bridge.
    pub fn is_discovery(&self, topic: &str) -> bool {
        let node = sanitize(&self.base);
        topic
            .strip_prefix(self.prefix.as_str())
            .and_then(|t| t.strip_prefix('/'))
            .and_then(|t| t.strip_suffix("/config"))
            .is_some_and(|t| {
                let levels: Vec<&str> = t.split('/').collect();
                levels.len() == 3 && levels[1] == node && !levels[0].is_empty()
            })
    }
}

#[cfg(test)]
mod tests {
    use bshb_ha::{Platform, entities};
    use serde_json::json;

    use super::*;

    #[test]
    fn sanitizes_ids() {
        assert_eq!(sanitize("hdm:HomeMaticIP:0001#2"), "hdm_HomeMaticIP_0001_2");
        assert_eq!(sanitize("room-1_a"), "room-1_a");
        assert_eq!(sanitize("a/b c+#"), "a_b_c__");
    }

    #[test]
    fn entity_paths() {
        let device = json!({"id": "hdm:ZigBee:1", "deviceModel": "TWINGUARD", "deviceServiceIds": ["TemperatureLevel"]});
        let e = entities(&device, &[]).remove(0);
        assert_eq!(e.platform, Platform::Sensor);
        let path = EntityPath::of(&e);
        assert_eq!(path.node, "hdm_ZigBee_1");
        assert_eq!(path.key, "TemperatureLevel_temperature");
        assert_eq!(path.route(), "hdm_ZigBee_1/TemperatureLevel_temperature");

        let scenario = bshb_ha::scenario_entities("00-01", &[json!({"id": "s:1", "name": "x"})]);
        let path = EntityPath::of(&scenario[0]);
        assert_eq!(path.node, "00-01");
        assert_eq!(path.key, "scenario_s_1");
    }

    #[test]
    fn topics() {
        let t = Topics::new("/bshb/", "homeassistant/");
        let path = EntityPath {
            node: "n".into(),
            key: "k".into(),
        };
        assert_eq!(t.bridge_state(), "bshb/bridge/state");
        assert_eq!(t.bridge_info(), "bshb/bridge/info");
        assert_eq!(t.availability("n"), "bshb/n/availability");
        assert_eq!(t.state(&path), "bshb/n/k");
        assert_eq!(t.attributes(&path), "bshb/n/k/attributes");
        assert_eq!(t.command(&path, None), "bshb/n/k/set");
        assert_eq!(t.command(&path, Some("mode")), "bshb/n/k/mode/set");
        assert_eq!(
            t.discovery("sensor", "hdm:ZigBee:1_TemperatureLevel_temperature"),
            "homeassistant/sensor/bshb/hdm_ZigBee_1_TemperatureLevel_temperature/config"
        );
        assert_eq!(t.ha_status(), "homeassistant/status");
        assert_eq!(t.command_filters(), ["bshb/+/+/set", "bshb/+/+/+/set"]);
        assert_eq!(t.discovery_filter(), "homeassistant/+/bshb/+/config");
    }

    #[test]
    fn nested_base_topics_get_a_flat_node() {
        let t = Topics::new("home/bshb", "ha");
        assert_eq!(t.discovery("switch", "x"), "ha/switch/home_bshb/x/config");
        assert!(t.is_discovery("ha/switch/home_bshb/x/config"));
        assert_eq!(
            t.parse_command("home/bshb/n/k/set"),
            Some(CommandTopic {
                route: "n/k".into(),
                sub: None
            })
        );
    }

    #[test]
    fn parses_command_topics() {
        let t = Topics::new("bshb", "homeassistant");
        assert_eq!(
            t.parse_command("bshb/n/k/set"),
            Some(CommandTopic {
                route: "n/k".into(),
                sub: None
            })
        );
        assert_eq!(
            t.parse_command("bshb/n/k/mode/set"),
            Some(CommandTopic {
                route: "n/k".into(),
                sub: Some("mode")
            })
        );
        for bad in [
            "bshb/n/k",
            "bshb/n/set",
            "bshb/n/k/a/b/set",
            "bshbx/n/k/set",
            "other/n/k/set",
            "bshb//k/set",
            "bshb/n/k/reset",
        ] {
            assert_eq!(t.parse_command(bad), None, "{bad}");
        }
    }

    #[test]
    fn recognizes_own_discovery_topics() {
        let t = Topics::new("bshb", "homeassistant");
        assert!(t.is_discovery("homeassistant/sensor/bshb/x/config"));
        assert!(!t.is_discovery("homeassistant/sensor/other/x/config"));
        assert!(!t.is_discovery("homeassistant/sensor/x/config"));
        assert!(!t.is_discovery("homeassistant/status"));
        assert!(!t.is_discovery("bshb/sensor/bshb/x/config"));
    }
}
