"""Events: key presses and motion."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.event import EventDeviceClass, EventEntity
from homeassistant.core import callback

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
    """Add the event entities."""
    async_add_entities(
        BshbEvent(entry, description) for description in entry.runtime_data.entities("event")
    )


class BshbEvent(BshbEntity, EventEntity):
    """Fires when the controller reports a new event (a new event id)."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = EventDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None
        features = description["features"]
        self._attr_event_types = (
            list(features["event_types"]) if features["kind"] == "event" else []
        )
        self._last_id: object = None

    async def async_added_to_hass(self) -> None:
        """Subscribe; the event known now is history, not a new event."""
        self._last_id = self._dict().get("id")
        await super().async_added_to_hass()

    @callback
    def _handle_update(self) -> None:
        value = self._dict()
        event_id, event_type = value.get("id"), value.get("event_type")
        if self._hub.refreshed:
            # Reloaded states (after an outage) may hold presses that are long past.
            self._last_id = event_id
        elif (
            event_id is not None
            and event_id != self._last_id
            and isinstance(event_type, str)
            and event_type in self._attr_event_types
        ):
            self._last_id = event_id
            self._trigger_event(event_type)
        self.async_write_ha_state()
