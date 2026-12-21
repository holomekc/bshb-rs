"""Update: the controller's software."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.update import (
    UpdateDeviceClass,
    UpdateEntity,
    UpdateEntityFeature,
)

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
    """Add the update entities."""
    async_add_entities(
        BshbUpdate(entry, description) for description in entry.runtime_data.entities("update")
    )


class BshbUpdate(BshbEntity, UpdateEntity):
    """Software of the controller; the controller reports when an update is installing."""

    _attr_supported_features = UpdateEntityFeature.INSTALL | UpdateEntityFeature.PROGRESS

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = UpdateDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None

    def _version(self, key: str) -> str | None:
        value = self._dict().get(key)
        return value if isinstance(value, str) else None

    @property
    def installed_version(self) -> str | None:
        """Running version."""
        return self._version("installed_version")

    @property
    def latest_version(self) -> str | None:
        """Version offered by the controller (the installed one if none)."""
        return self._version("latest_version")

    @property
    def in_progress(self) -> bool:
        """Whether the controller downloads or installs an update."""
        return self._dict().get("in_progress") is True

    async def async_install(self, version: str | None, backup: bool, **kwargs: Any) -> None:
        """Start installing the available update."""
        await self._async_command({"command": "install"})
