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
    "EntityDescription",
    "EventFeatures",
    "EventValue",
    "Features",
    "LightFeatures",
    "LightValue",
    "NoFeatures",
    "Platform",
    "Snapshot",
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


Value = None | bool | float | str | ClimateValue | CoverValue | LightValue | EventValue
"""An entity value: `None` if unknown; `str` for options, timestamps and alarm states."""


class Command(TypedDict):
    """A command: `turn_on`, `turn_off`, `press`, `set_value`, `select_option`,
    `set_temperature`, `set_hvac_mode`, `set_preset_mode`, `arm_home`, `arm_away`,
    `arm_custom_bypass`, `disarm`, `open_cover`, `close_cover`, `stop_cover`,
    `set_cover_position` or `light_on` (value: `brightness`, `color_temp_kelvin`, `rgb`)."""

    command: str
    value: NotRequired[Any]
