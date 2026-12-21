"""Numbers: offsets, thresholds and other settings."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.number import NumberDeviceClass, NumberEntity

from .entity import BshbEntity

if TYPE_CHECKING:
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
    """Add the numbers."""
    async_add_entities(
        BshbNumber(entry, description) for description in entry.runtime_data.entities("number")
    )


class BshbNumber(BshbEntity, NumberEntity):
    """A number."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = NumberDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None
        if description["min"] is not None:
            self._attr_native_min_value = description["min"]
        if description["max"] is not None:
            self._attr_native_max_value = description["max"]
        if description["step"] is not None:
            self._attr_native_step = description["step"]
        self._attr_native_unit_of_measurement = description["unit"]

    @property
    def native_value(self) -> float | None:
        """The value."""
        value = self._value
        if isinstance(value, bool) or not isinstance(value, int | float):
            return None
        return float(value)

    async def async_set_native_value(self, value: float) -> None:
        """Set the value."""
        await self._async_command({"command": "set_value", "value": value})
