"""Shapes of the documents bshb returns (snapshot, values) and accepts (commands)."""

from typing import Any, Literal, NotRequired, TypedDict

__all__ = [
    "AlarmFeatures",
    "ClimateFeatures",
    "ClimateValue",
    "Command",
    "CoverFeatures",
    "CoverValue",
    "Device",
    "DeviceTrigger",
    "EntityDescription",
    "EventFeatures",
    "EventValue",
    "Features",
    "LightFeatures",
    "LightValue",
    "NoFeatures",
    "Platform",
    "RepairIssue",
    "Snapshot",
    "TemporaryTemperature",
    "UpdateValue",
    "Value",
]

Platform = Literal[
    "alarm_control_panel",
    "binary_sensor",
    "button",
    "climate",
    "cover",
    "event",
    "light",
    "number",
    "select",
    "sensor",
    "switch",
    "update",
]


class Device(TypedDict):
    """A device registry entry. `id` is the controller's device id."""

    id: str
    identifiers: list[str]
    name: str
    manufacturer: str
    model: str | None
    serial_number: str | None
    sw_version: str | None
    suggested_area: str | None
    via_device: str | None
    """Device it is attached to (parent device or controller); listed before it."""


class NoFeatures(TypedDict):
    kind: Literal["none"]


class ClimateFeatures(TypedDict):
    kind: Literal["climate"]
    hvac_modes: list[str]
    preset_modes: list[str]
    min_temp: float
    max_temp: float
    target_temperature_step: float


class AlarmFeatures(TypedDict):
    kind: Literal["alarm_control_panel"]
    arm_home: bool
    arm_away: bool
    arm_custom_bypass: bool
    code_arm_required: bool


class CoverFeatures(TypedDict):
    kind: Literal["cover"]
    set_position: bool
    stop: bool


class LightFeatures(TypedDict):
    kind: Literal["light"]
    color_modes: list[str]
    min_color_temp_kelvin: int | None
    max_color_temp_kelvin: int | None


class EventFeatures(TypedDict):
    kind: Literal["event"]
    event_types: list[str]


Features = (
    NoFeatures | ClimateFeatures | AlarmFeatures | CoverFeatures | LightFeatures | EventFeatures
)


class EntityDescription(TypedDict):
    """How an entity looks in Home Assistant. `unique_id` is unique per controller."""

    unique_id: str
    device_id: str
    service_id: str
    role: str
    platform: Platform
    use_device_name: bool
    name: str | None
    translation_key: str | None
    device_class: str | None
    state_class: str | None
    unit: str | None
    entity_category: Literal["config", "diagnostic"] | None
    enabled_by_default: bool
    icon: str | None
    suggested_display_precision: int | None
    options: list[str]
    min: float | None
    max: float | None
    step: float | None
    sources: list[str]
    features: Features
    has_attributes: bool
    """The entity has extra state attributes (`Hub.attributes`)."""
    object_id: str | None
    """Suggested English entity id without domain (`<platform>.<object_id>`)."""


class Snapshot(TypedDict):
    controller: Device
    devices: list[Device]
    entities: list[EntityDescription]


class ClimateValue(TypedDict):
    current_temperature: float | None
    target_temperature: float | None
    hvac_mode: str | None
    hvac_action: str | None
    preset_mode: str | None


class CoverValue(TypedDict):
    position: int | None
    state: Literal["open", "opening", "closed", "closing"] | None


class LightValue(TypedDict):
    on: bool | None
    brightness: int | None
    color_mode: str | None
    color_temp_kelvin: int | None
    rgb: list[int] | None


class EventValue(TypedDict):
    event_type: str
    id: str


class UpdateValue(TypedDict):
    installed_version: str | None
    latest_version: str | None
    """Equals `installed_version` when no update is available."""
    in_progress: bool


Value = (
    None | bool | float | str | ClimateValue | CoverValue | LightValue | EventValue | UpdateValue
)
"""An entity value: `None` if unknown; `str` for options, timestamps and alarm states."""


class TemporaryTemperature(TypedDict):
    """Value of `set_temporary_temperature`: hold `temperature` until `until` (RFC 3339 with
    offset, e.g. `2026-12-21T18:00:00+01:00`), then return to the schedule."""

    temperature: float
    until: str


class Command(TypedDict):
    """A command: `turn_on`, `turn_off`, `press`, `set_value`, `select_option`,
    `set_temperature`, `set_hvac_mode`, `set_preset_mode`, `arm_home`, `arm_away`,
    `arm_custom_bypass`, `disarm`, `open_cover`, `close_cover`, `stop_cover`,
    `set_cover_position`, `light_on` (value: `brightness`, `color_temp_kelvin`, `rgb`),
    `install` (update entities) or `set_temporary_temperature` (climate entities, value: a
    `TemporaryTemperature`)."""

    command: str
    value: NotRequired[Any]


class RepairIssue(TypedDict):
    """A controller message as Home Assistant repair issue; `id` is stable."""

    id: str
    translation_key: str
    """Key under `issues.` of the translations."""
    translation_placeholders: dict[str, str]
    severity: Literal["critical", "error", "warning"]


class DeviceTrigger(TypedDict):
    """A device automation trigger, fired by the event entity `entity` (a unique id) when
    its event has `event_type`."""

    entity: str
    type: str
    subtype: str
    event_type: str
