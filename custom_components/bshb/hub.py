"""Push hub: consumes the library's updates and notifies only the entities concerned."""

from __future__ import annotations

from dataclasses import dataclass
import logging
from typing import TYPE_CHECKING, Any

import bshb
from homeassistant.config_entries import ConfigEntry
from homeassistant.core import CALLBACK_TYPE, HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError
from homeassistant.helpers import issue_registry as ir
from homeassistant.helpers.event import async_call_later

from .const import DOMAIN, OFFLINE_ISSUE_DELAY, RELOAD_DELAY

if TYPE_CHECKING:
    from datetime import datetime

    from bshb.types import Command, EntityDescription, Snapshot, Value

_LOGGER = logging.getLogger(__name__)


@dataclass(slots=True)
class BshbRuntime:
    """What a loaded entry holds (`entry.runtime_data`)."""

    hub: BshbHub
    snapshot: Snapshot

    def entities(self, platform: str) -> list[EntityDescription]:
        """The entity descriptions of one platform."""
        return [e for e in self.snapshot["entities"] if e["platform"] == platform]


type BshbConfigEntry = ConfigEntry[BshbRuntime]


def offline_issue_id(entry: ConfigEntry) -> str:
    """Repair issue raised while the controller has been unreachable for long."""
    return f"controller_offline_{entry.entry_id}"


class BshbHub:
    """Wraps the library's hub: per-entity listeners, availability, commands, repairs."""

    def __init__(self, hass: HomeAssistant, entry: ConfigEntry, hub: bshb.Hub) -> None:
        """Initialize."""
        self._hass = hass
        self._entry = entry
        self.hub = hub
        self._listeners: dict[str, list[CALLBACK_TYPE]] = {}
        self._closing = False
        self._reauth_started = False
        self._cancel_offline_issue: CALLBACK_TYPE | None = None
        self.online = hub.online
        self.last_error: str | None = None

    def value(self, unique_id: str) -> Value:
        """The current value of an entity (library unique id)."""
        return self.hub.value(unique_id)

    def available(self, device_id: str) -> bool:
        """Whether the controller answers and the device is reachable."""
        return self.online and self.hub.available(device_id)

    @callback
    def async_add_listener(self, unique_id: str, update: CALLBACK_TYPE) -> CALLBACK_TYPE:
        """Call `update` when the entity's value or availability may have changed."""
        listeners = self._listeners.setdefault(unique_id, [])
        listeners.append(update)

        @callback
        def remove() -> None:
            listeners.remove(update)
            if not listeners:
                del self._listeners[unique_id]

        return remove

    async def async_run(self) -> None:
        """Consume the library's updates until the hub is closed."""
        try:
            async for update in self.hub.updates():
                self._apply(update)
        except bshb.BshbError as err:
            self._async_restart(err)
        except Exception as err:
            _LOGGER.exception("Unexpected error in the controller session")
            self._async_restart(err)
        else:
            # The stream ends after `close()`; if nobody closed it, start over.
            self._async_restart(None)

    async def async_close(self) -> None:
        """Close the session; never raises."""
        self._closing = True
        self._cancel_offline_timer()
        try:
            await self.hub.close()
        except bshb.BshbError as err:
            _LOGGER.debug("Closing the controller session failed: %s", err)

    async def async_command(self, unique_id: str, command: Command) -> None:
        """Send a command; the new state arrives as update."""
        try:
            await self.hub.command(unique_id, command)
        except bshb.CommandError as err:
            raise ServiceValidationError(
                translation_domain=DOMAIN,
                translation_key="command_invalid",
                translation_placeholders={"error": str(err)},
            ) from err
        except bshb.BshbError as err:
            raise HomeAssistantError(
                translation_domain=DOMAIN,
                translation_key="command_failed",
                translation_placeholders={"error": str(err)},
            ) from err

    @callback
    def _apply(self, update: bshb.Update) -> None:
        self.last_error = update.error
        if update.not_paired and not self._reauth_started and not self._closing:
            self._reauth_started = True
            _LOGGER.warning("The controller no longer accepts the client certificate")
            self._entry.async_start_reauth(self._hass)
        if update.structure_changed and not self._closing:
            _LOGGER.info("Devices of %s changed, reloading", self._entry.title)
            self._hass.config_entries.async_schedule_reload(self._entry.entry_id)
        if update.online != self.online:
            self._set_online(update.online)
            for listeners in list(self._listeners.values()):
                for listener in list(listeners):
                    _call(listener)
            return
        for unique_id in update.changed:
            for listener in list(self._listeners.get(unique_id, ())):
                _call(listener)

    @callback
    def _set_online(self, online: bool) -> None:
        self.online = online
        if not online:
            if not self._closing:
                _LOGGER.info("Controller %s is unavailable: %s", self._entry.title, self.last_error)
                self._cancel_offline_timer()
                self._cancel_offline_issue = async_call_later(
                    self._hass, OFFLINE_ISSUE_DELAY, self._offline_for_long
                )
            return
        _LOGGER.info("Controller %s is available again", self._entry.title)
        self._cancel_offline_timer()
        # Also clears an issue raised before the entry was reloaded.
        ir.async_delete_issue(self._hass, DOMAIN, offline_issue_id(self._entry))

    @callback
    def _offline_for_long(self, _: datetime) -> None:
        self._cancel_offline_issue = None
        if self.online or self._closing:
            return
        ir.async_create_issue(
            self._hass,
            DOMAIN,
            offline_issue_id(self._entry),
            is_fixable=False,
            severity=ir.IssueSeverity.ERROR,
            translation_key="controller_offline",
            translation_placeholders={
                "title": self._entry.title,
                "error": self.last_error or "-",
            },
        )

    @callback
    def _cancel_offline_timer(self) -> None:
        if self._cancel_offline_issue is not None:
            self._cancel_offline_issue()
            self._cancel_offline_issue = None

    @callback
    def _async_restart(self, err: BaseException | None) -> None:
        """Reload the entry after a delay, never in a tight loop."""
        if self._closing:
            return
        _LOGGER.warning(
            "Controller session ended (%s), reloading in %.0f s",
            err or "the update stream ended",
            RELOAD_DELAY,
        )

        @callback
        def _reload(_: datetime) -> None:
            if not self._closing:
                self._hass.config_entries.async_schedule_reload(self._entry.entry_id)

        self._entry.async_on_unload(async_call_later(self._hass, RELOAD_DELAY, _reload))


@callback
def _call(update: CALLBACK_TYPE) -> None:
    """Call one listener; a failing entity must not stop the update stream."""
    try:
        update()
    except Exception:
        entity: Any = getattr(getattr(update, "__self__", None), "entity_id", update)
        _LOGGER.exception("Updating %s failed", entity)
