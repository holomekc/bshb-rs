"""Sensors: measurements, enums, timestamps."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.sensor import (
    SensorDeviceClass,
    SensorEntity,
    SensorStateClass,
)
from homeassistant.const import EntityCategory
from homeassistant.util import dt as dt_util

from .entity import BshbEntity

if TYPE_CHECKING:
    from datetime import datetime

    from bshb.types import EntityDescription
    from homeassistant.core import HomeAssistant
    from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

    from .hub import BshbConfigEntry

PARALLEL_UPDATES = 0


async def async_setup_entry(
    hass: HomeAssistant,
    entry: BshbConfigEntry,
    async_add_entities: AddConfigEntryEntitiesCallback,
) -> None:
    """Add the sensors."""
    async_add_entities(
        BshbSensor(entry, description) for description in entry.runtime_data.entities("sensor")
    )


def _device_class(description: EntityDescription) -> SensorDeviceClass | None:
    if description["device_class"]:
        try:
            return SensorDeviceClass(description["device_class"])
        except ValueError:
            pass
    return SensorDeviceClass.ENUM if description["options"] else None


def _state_class(description: EntityDescription) -> SensorStateClass | None:
    try:
        return SensorStateClass(description["state_class"]) if description["state_class"] else None
    except ValueError:
        return None


class BshbSensor(BshbEntity, SensorEntity):
    """A sensor."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        self._attr_device_class = _device_class(description)
        if self._attr_device_class is SensorDeviceClass.ENUM:
            self._attr_options = list(description["options"])
        self._attr_state_class = _state_class(description)
        self._attr_native_unit_of_measurement = description["unit"]
        self._attr_suggested_display_precision = description["suggested_display_precision"]
        if self._attr_entity_category is EntityCategory.CONFIG:
            self._attr_entity_category = EntityCategory.DIAGNOSTIC

    @property
    def native_value(self) -> str | float | datetime | None:
        """The value; timestamps as datetime."""
        value = self._value
        if isinstance(value, bool) or not isinstance(value, str | int | float):
            return None
        if self._attr_device_class is SensorDeviceClass.TIMESTAMP:
            return dt_util.parse_datetime(value) if isinstance(value, str) else None
        if self._attr_device_class is SensorDeviceClass.ENUM:
            return value if value in (self._attr_options or ()) else None
        return value
