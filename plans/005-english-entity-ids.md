# 005 English entity ids

Goal: new entities get English, language-independent entity ids `<domain>.<device name>_<English entity name>` (no area prefix), in the integration and the MQTT bridge.

## Acceptance criteria
- [ ] Integration: a new entity's entity id is slugify(device name + English entity name); the main entity of a device (no entity name) is slugify(device name); registered entities keep their id (HA default).
- [ ] Device names that come from translations (system devices, controller) use their English text; user-given controller names stay as they are.
- [ ] Bridge: discovery sets `default_entity_id` to the same id.
- [ ] Integration and bridge derive the id from one Rust function (bshb-ha), exposed to Python via bshb-py.
- [ ] Devices hang under the controller's `parentDeviceId` when set (thermostats under their room climate control), else under the controller; integration and bridge alike.
- [ ] Tests (mutation-checked), translations --check, full check green.

## Steps
1. ha: `bshb_ha::object_id(entity, device) -> Option<String>` from the English translations (slug: lowercase, umlauts transliterated like HA's slugify, `_` separator); snapshot carries it.
2. mqtt: `default_entity_id` in discovery; snapshot update.
3. hass: entity sets `self.entity_id` from the snapshot's object id; test.

## Decisions
- No area in the id: names already contain rooms where users want them; avoids `wohnzimmer_wohnzimmer`.
- Same approach as wism (English ids, shareable automations).
- Device hierarchy follows `parentDeviceId` (user decision).
