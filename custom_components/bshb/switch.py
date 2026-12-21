"""Switches, also scenarios' user-defined states."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.switch import SwitchDeviceClass, SwitchEntity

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
    """Add the switches."""
    async_add_entities(
        BshbSwitch(entry, description) for description in entry.runtime_data.entities("switch")
    )


class BshbSwitch(BshbEntity, SwitchEntity):
    """A switch."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = SwitchDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None

    @property
    def is_on(self) -> bool | None:
        """On, off or unknown."""
        value = self._value
        return value if isinstance(value, bool) else None

    async def async_turn_on(self, **kwargs: Any) -> None:
        """Turn on."""
        await self._async_command({"command": "turn_on"})

    async def async_turn_off(self, **kwargs: Any) -> None:
        """Turn off."""
        await self._async_command({"command": "turn_off"})
