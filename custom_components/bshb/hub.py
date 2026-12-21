"""Push hub: consumes the library's updates and notifies only the entities concerned."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timedelta
import logging
from typing import TYPE_CHECKING, Any

import bshb
from homeassistant.config_entries import ConfigEntry
from homeassistant.core import CALLBACK_TYPE, HomeAssistant, callback
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError
from homeassistant.helpers import issue_registry as ir
from homeassistant.helpers.event import async_call_later
from homeassistant.util import dt as dt_util

from .const import DOMAIN, OFFLINE_ISSUE_DELAY, RELOAD_DELAY

if TYPE_CHECKING:
    from bshb.types import Command, EntityDescription, RepairIssue, Snapshot, Value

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


def message_issue_prefix(entry: ConfigEntry) -> str:
    """Prefix of the repair issues of the entry's controller messages."""
    return f"message_{entry.entry_id}_"


_SEVERITY = {
    "critical": ir.IssueSeverity.CRITICAL,
    "error": ir.IssueSeverity.ERROR,
    "warning": ir.IssueSeverity.WARNING,
}


@callback
def async_sync_message_issues(
    hass: HomeAssistant, entry: ConfigEntry, issues: list[RepairIssue]
) -> None:
    """Make the entry's message issues match `issues`: create new ones, delete gone ones."""
    prefix = message_issue_prefix(entry)
    wanted = {f"{prefix}{issue['id']}": issue for issue in issues}
    registered = {
        issue_id
        for domain, issue_id in ir.async_get(hass).issues
        if domain == DOMAIN and issue_id.startswith(prefix)
    }
    for issue_id in registered - wanted.keys():
        ir.async_delete_issue(hass, DOMAIN, issue_id)
    for issue_id, issue in wanted.items():
        # Creating an existing issue only updates it (and keeps a dismissal).
        ir.async_create_issue(
            hass,
            DOMAIN,
            issue_id,
            is_fixable=True,
            severity=_SEVERITY.get(issue["severity"], ir.IssueSeverity.WARNING),
            translation_key=issue["translation_key"],
            translation_placeholders=issue["translation_placeholders"],
            data={"entry_id": entry.entry_id, "message_id": issue["id"]},
        )


def _offline_since(hass: HomeAssistant) -> dict[str, datetime]:
    """Since when each entry's controller is unreachable; survives reloads."""
    data: dict[str, datetime] = hass.data.setdefault(DOMAIN, {})
    return data


@callback
def async_mark_offline(hass: HomeAssistant, entry: ConfigEntry) -> timedelta:
    """Record the outage (if new); how long it has lasted."""
    now = dt_util.utcnow()
    return now - _offline_since(hass).setdefault(entry.entry_id, now)


@callback
def async_mark_online(hass: HomeAssistant, entry: ConfigEntry) -> None:
    """End the outage and remove its repair issue."""
    _offline_since(hass).pop(entry.entry_id, None)
    ir.async_delete_issue(hass, DOMAIN, offline_issue_id(entry))


@callback
def async_raise_offline_issue(hass: HomeAssistant, entry: ConfigEntry, error: str | None) -> None:
    """Tell the user the controller has been unreachable for long."""
    ir.async_create_issue(
        hass,
        DOMAIN,
        offline_issue_id(entry),
        is_fixable=False,
        severity=ir.IssueSeverity.ERROR,
        translation_key="controller_offline",
        translation_placeholders={"title": entry.title, "error": error or "-"},
    )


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
        self._reload_scheduled = False
        # True while listeners handle reloaded states (not new events).
        self.refreshed = False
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
        """Close the session and its repair issue; never raises."""
        self._closing = True
        self._cancel_offline_timer()
        # Raised again after the next setup if the controller is still unreachable.
        ir.async_delete_issue(self._hass, DOMAIN, offline_issue_id(self._entry))
        try:
            await self.hub.close()
        except bshb.BshbError as err:
            _LOGGER.debug("Closing the controller session failed: %s", err)

    async def async_fix_issue(self, message_id: str) -> None:
        """Delete a message on the controller (fixing its repair issue)."""
        await self.hub.fix_issue(message_id)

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
        if update.structure_changed:
            _LOGGER.info("Devices of %s changed, reloading", self._entry.title)
            self._schedule_reload()
        async_sync_message_issues(self._hass, self._entry, self.hub.repair_issues())
        self.refreshed = update.refreshed
        try:
            if update.online != self.online:
                self._set_online(update.online, update.not_paired)
                self._notify_all()
                return
            for unique_id in update.changed:
                for listener in list(self._listeners.get(unique_id, ())):
                    _call(listener)
        finally:
            self.refreshed = False

    @callback
    def _notify_all(self) -> None:
        for listeners in list(self._listeners.values()):
            for listener in list(listeners):
                _call(listener)

    @callback
    def _schedule_reload(self) -> None:
        """Reload the entry once; later requests until then are covered by it."""
        if self._closing or self._reload_scheduled:
            return
        self._reload_scheduled = True
        self._hass.config_entries.async_schedule_reload(self._entry.entry_id)

    @callback
    def _set_online(self, online: bool, not_paired: bool = False) -> None:
        self.online = online
        if not online:
            # A rejected certificate is handled by reauthentication, not as an outage.
            if not self._closing and not not_paired:
                _LOGGER.info("Controller %s is unavailable: %s", self._entry.title, self.last_error)
                self._cancel_offline_timer()
                lasted = async_mark_offline(self._hass, self._entry)
                self._cancel_offline_issue = async_call_later(
                    self._hass,
                    max(OFFLINE_ISSUE_DELAY - lasted, timedelta(0)),
                    self._offline_for_long,
                )
            return
        _LOGGER.info("Controller %s is available again", self._entry.title)
        self._cancel_offline_timer()
        async_mark_online(self._hass, self._entry)

    @callback
    def _offline_for_long(self, _: datetime) -> None:
        self._cancel_offline_issue = None
        if self.online or self._closing:
            return
        async_raise_offline_issue(self._hass, self._entry, self.last_error)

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
        # Nothing updates the entities any more: show them unavailable until the reload.
        if self.online:
            self._set_online(False)
            self._notify_all()

        @callback
        def _reload(_: datetime) -> None:
            self._schedule_reload()

        self._entry.async_on_unload(async_call_later(self._hass, RELOAD_DELAY, _reload))


@callback
def _call(update: CALLBACK_TYPE) -> None:
    """Call one listener; a failing entity must not stop the update stream."""
    try:
        update()
    except Exception:
        entity: Any = getattr(getattr(update, "__self__", None), "entity_id", update)
        _LOGGER.exception("Updating %s failed", entity)
