"""Buttons: scenarios and device actions."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.button import ButtonDeviceClass, ButtonEntity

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
    """Add the buttons."""
    async_add_entities(
        BshbButton(entry, description) for description in entry.runtime_data.entities("button")
    )


class BshbButton(BshbEntity, ButtonEntity):
    """A button."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = ButtonDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None

    async def async_press(self) -> None:
        """Press."""
        await self._async_command({"command": "press"})
