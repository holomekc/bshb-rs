"""Base entity: one entity description of the library."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.const import EntityCategory
from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.entity import Entity

from .const import DOMAIN

if TYPE_CHECKING:
    from bshb.types import Command, EntityDescription, Value
    from homeassistant.config_entries import ConfigEntry

    from .hub import BshbConfigEntry, BshbHub


def controller_identifier(entry: ConfigEntry) -> str:
    """Prefix of every registry id of the entry: the controller's MAC address."""
    # The config flow always sets the unique id; the fallback only satisfies typing.
    return entry.unique_id or entry.entry_id


def device_identifier(entry: ConfigEntry, device_id: str) -> str:
    """Device registry identifier of a controller device.

    Prefixed, as ids of virtual devices (rooms) repeat across controllers.
    """
    return f"{controller_identifier(entry)}_{device_id}"


def _entity_category(category: str | None) -> EntityCategory | None:
    try:
        return EntityCategory(category) if category else None
    except ValueError:
        return None


class BshbEntity(Entity):
    """Common behaviour: names, push updates, availability, commands."""

    _attr_has_entity_name = True
    _attr_should_poll = False

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize from the library's description."""
        self._hub: BshbHub = entry.runtime_data.hub
        self._description = description
        self._key = description["unique_id"]
        self._device_id = description["device_id"]
        self._attr_unique_id = f"{controller_identifier(entry)}_{self._key}"
        if description["use_device_name"]:
            self._attr_name = None
        elif description["translation_key"] is not None:
            self._attr_translation_key = description["translation_key"]
        elif description["name"] is not None:
            self._attr_name = description["name"]
        # Otherwise Home Assistant names the entity after its device class.
        if (object_id := description["object_id"]) is not None:
            # English in every language, for new entities only: registered ones keep theirs.
            self.entity_id = f"{description['platform']}.{object_id}"
        if description["icon"]:
            self._attr_icon = description["icon"]
        self._attr_entity_registry_enabled_default = description["enabled_by_default"]
        self._attr_entity_category = _entity_category(description["entity_category"])
        # Registered at setup with all details; this only links the entity.
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, device_identifier(entry, self._device_id))}
        )

    @property
    def available(self) -> bool:
        """Available while the controller answers and the device is reachable."""
        return self._hub.available(self._device_id)

    @property
    def extra_state_attributes(self) -> dict[str, Any] | None:
        """Details the library describes (e.g. the list of controller messages)."""
        if not self._description["has_attributes"]:
            return None
        return self._hub.hub.attributes(self._key)

    @property
    def _value(self) -> Value:
        return self._hub.value(self._key)

    def _dict(self) -> dict[str, Any]:
        """The value of composite entities (climate, cover, light, event); empty if unknown."""
        value = self._value
        return dict(value) if isinstance(value, dict) else {}

    async def async_added_to_hass(self) -> None:
        """Subscribe to this entity's updates."""
        self.async_on_remove(self._hub.async_add_listener(self._key, self._handle_update))

    def _handle_update(self) -> None:
        self.async_write_ha_state()

    async def _async_command(self, command: Command) -> None:
        await self._hub.async_command(self._key, command)
