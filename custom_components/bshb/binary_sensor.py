"""Binary sensors."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.binary_sensor import (
    BinarySensorDeviceClass,
    BinarySensorEntity,
)
from homeassistant.const import EntityCategory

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
    """Add the binary sensors."""
    async_add_entities(
        BshbBinarySensor(entry, description)
        for description in entry.runtime_data.entities("binary_sensor")
    )


class BshbBinarySensor(BshbEntity, BinarySensorEntity):
    """A binary sensor."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = BinarySensorDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None
        if self._attr_entity_category is EntityCategory.CONFIG:
            self._attr_entity_category = EntityCategory.DIAGNOSTIC

    @property
    def is_on(self) -> bool | None:
        """On, off or unknown."""
        value = self._value
        return value if isinstance(value, bool) else None
