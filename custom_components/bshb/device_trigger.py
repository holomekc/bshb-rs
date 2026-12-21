"""Device triggers: key presses of keypads and universal switches.

The library lists the triggers of a device and the event (entity and event type) that fires
each. A trigger listens to the state changes of the device's event entities: a new event
changes the state (its time); becoming available again does not count.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.device_automation import DEVICE_TRIGGER_BASE_SCHEMA
from homeassistant.components.event import ATTR_EVENT_TYPE, DOMAIN as EVENT_DOMAIN
from homeassistant.config_entries import ConfigEntryState
from homeassistant.const import (
    CONF_DEVICE_ID,
    CONF_DOMAIN,
    CONF_PLATFORM,
    CONF_TYPE,
    STATE_UNAVAILABLE,
    STATE_UNKNOWN,
)
from homeassistant.core import CALLBACK_TYPE, Event, HassJob, HomeAssistant, callback
from homeassistant.helpers import device_registry as dr, entity_registry as er
from homeassistant.helpers.event import EventStateChangedData, async_track_state_change_event
import probatio as vol

from .const import DOMAIN
from .entity import controller_identifier

if TYPE_CHECKING:
    from bshb.types import DeviceTrigger
    from homeassistant.helpers.trigger import TriggerActionType, TriggerInfo
    from homeassistant.helpers.typing import ConfigType

    from .hub import BshbConfigEntry

CONF_SUBTYPE = "subtype"

TRIGGER_SCHEMA = DEVICE_TRIGGER_BASE_SCHEMA.extend(
    {vol.Required(CONF_TYPE): str, vol.Required(CONF_SUBTYPE): str}
)


@callback
def _library_triggers(
    hass: HomeAssistant, device_id: str
) -> tuple[BshbConfigEntry, list[DeviceTrigger]] | None:
    """The loaded entry of a device registry entry and the library's triggers of it."""
    device = dr.async_get(hass).async_get(device_id)
    if device is None:
        return None
    entry: BshbConfigEntry | None = hass.config_entries.async_get_entry(device.config_entry_id)
    if entry is None or entry.domain != DOMAIN or entry.state is not ConfigEntryState.LOADED:
        return None
    prefix = f"{controller_identifier(entry)}_"
    for domain, identifier in device.identifiers:
        if domain == DOMAIN and identifier.startswith(prefix):
            library_id = identifier.removeprefix(prefix)
            return entry, entry.runtime_data.hub.hub.device_triggers(library_id)
    return None


async def async_get_triggers(hass: HomeAssistant, device_id: str) -> list[dict[str, str]]:
    """The key presses of a device."""
    found = _library_triggers(hass, device_id)
    if found is None:
        return []
    return [
        {
            CONF_PLATFORM: "device",
            CONF_DOMAIN: DOMAIN,
            CONF_DEVICE_ID: device_id,
            CONF_TYPE: trigger["type"],
            CONF_SUBTYPE: trigger["subtype"],
        }
        for trigger in found[1]
    ]


@callback
def _fires(hass: HomeAssistant, config: ConfigType, entity_id: str, event_type: object) -> bool:
    """Whether a new event of `entity_id` with `event_type` is the configured trigger."""
    found = _library_triggers(hass, config[CONF_DEVICE_ID])
    entity = er.async_get(hass).async_get(entity_id)
    if found is None or entity is None:
        return False
    entry, triggers = found
    return any(
        trigger["type"] == config[CONF_TYPE]
        and trigger["subtype"] == config[CONF_SUBTYPE]
        and trigger["event_type"] == event_type
        and entity.unique_id == f"{controller_identifier(entry)}_{trigger['entity']}"
        for trigger in triggers
    )


async def async_attach_trigger(
    hass: HomeAssistant,
    config: ConfigType,
    action: TriggerActionType,
    trigger_info: TriggerInfo,
) -> CALLBACK_TYPE:
    """Run `action` on each matching key press."""
    entity_ids = [
        entity.entity_id
        for entity in er.async_entries_for_device(er.async_get(hass), config[CONF_DEVICE_ID])
        if entity.domain == EVENT_DOMAIN and entity.platform == DOMAIN
    ]
    job = HassJob(action, f"{DOMAIN} device trigger {trigger_info}")
    trigger_data = trigger_info["trigger_data"]

    @callback
    def _state_changed(event: Event[EventStateChangedData]) -> None:
        old, new = event.data["old_state"], event.data["new_state"]
        if (
            old is None
            or new is None
            or old.state == STATE_UNAVAILABLE
            or new.state in (STATE_UNAVAILABLE, STATE_UNKNOWN)
            or old.state == new.state
        ):
            return
        event_type = new.attributes.get(ATTR_EVENT_TYPE)
        if not _fires(hass, config, new.entity_id, event_type):
            return
        hass.async_run_hass_job(
            job,
            {
                "trigger": {
                    **trigger_data,
                    **config,
                    "entity_id": new.entity_id,
                    "description": f"{config[CONF_TYPE]} {config[CONF_SUBTYPE]}",
                }
            },
            event.context,
        )

    return async_track_state_change_event(hass, entity_ids, _state_changed)
