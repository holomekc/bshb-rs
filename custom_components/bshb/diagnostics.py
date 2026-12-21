"""Diagnostics: controller, devices, service states and entity values, without secrets."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.diagnostics import async_redact_data
from homeassistant.config_entries import ConfigEntryState
from homeassistant.const import CONF_HOST

from .const import CONF_CERTIFICATE, CONF_PRIVATE_KEY

if TYPE_CHECKING:
    from homeassistant.core import HomeAssistant

    from .hub import BshbConfigEntry

TO_REDACT = {CONF_HOST, CONF_CERTIFICATE, CONF_PRIVATE_KEY, "unique_id"}


async def async_get_config_entry_diagnostics(
    hass: HomeAssistant, entry: BshbConfigEntry
) -> dict[str, Any]:
    """Diagnostics of one controller. Device ids are replaced by the library."""
    online, error, installation = False, None, None
    # Without a connection (setup failed or retrying) there is only the entry.
    if entry.state is ConfigEntryState.LOADED:
        hub = entry.runtime_data.hub
        online, error, installation = hub.online, hub.last_error, hub.hub.diagnostics()
    if error is not None:
        # Errors may name the host.
        error = error.replace(entry.data[CONF_HOST], "**REDACTED**")
    return async_redact_data(
        {
            "entry": {
                "unique_id": entry.unique_id,
                "data": dict(entry.data),
                "options": dict(entry.options),
            },
            "online": online,
            "last_error": error,
            "installation": installation,
        },
        TO_REDACT,
    )
