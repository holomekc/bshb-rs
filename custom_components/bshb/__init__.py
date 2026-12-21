"""Bosch Smart Home Controller, locally, through the bshb library."""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING

import bshb
from homeassistant.config_entries import ConfigEntryState
from homeassistant.const import CONF_HOST, EVENT_HOMEASSISTANT_STOP
from homeassistant.exceptions import ConfigEntryAuthFailed, ConfigEntryNotReady
from homeassistant.helpers import device_registry as dr

from .const import (
    CONF_CERTIFICATE,
    CONF_PRIVATE_KEY,
    CONF_VERIFY_CERTIFICATE,
    DEFAULT_VERIFY_CERTIFICATE,
    DOMAIN,
    MANUFACTURER,
    OFFLINE_ISSUE_DELAY,
    PLATFORMS,
    PROBE_INTERVAL,
    REQUEST_TIMEOUT,
)
from .entity import device_identifier
from .hub import (
    BshbConfigEntry,
    BshbHub,
    BshbRuntime,
    async_mark_offline,
    async_mark_online,
    async_raise_offline_issue,
)

if TYPE_CHECKING:
    from bshb.types import Device
    from homeassistant.core import Event, HomeAssistant

__all__ = [
    "BshbConfigEntry",
    "async_remove_config_entry_device",
    "async_remove_entry",
    "async_setup_entry",
    "async_unload_entry",
]

_LOGGER = logging.getLogger(__name__)


async def async_connect(
    host: str, certificate: bshb.Certificate, verify_certificate: bool
) -> bshb.Hub:
    """Connect with the library's defaults of this integration."""
    return await bshb.Hub.connect(
        host,
        certificate,
        verify_certificate=verify_certificate,
        timeout=REQUEST_TIMEOUT,
        probe_interval=PROBE_INTERVAL,
    )


async def async_setup_entry(hass: HomeAssistant, entry: BshbConfigEntry) -> bool:
    """Connect, register the devices and follow the controller's events."""
    try:
        certificate = bshb.Certificate(entry.data[CONF_CERTIFICATE], entry.data[CONF_PRIVATE_KEY])
    except bshb.InvalidCertificate as err:
        raise ConfigEntryAuthFailed(
            translation_domain=DOMAIN, translation_key="invalid_certificate"
        ) from err
    try:
        library_hub = await async_connect(
            entry.data[CONF_HOST],
            certificate,
            entry.options.get(CONF_VERIFY_CERTIFICATE, DEFAULT_VERIFY_CERTIFICATE),
        )
    except bshb.NotPaired as err:
        raise ConfigEntryAuthFailed(
            translation_domain=DOMAIN, translation_key="not_paired"
        ) from err
    except bshb.BshbError as err:
        if async_mark_offline(hass, entry) >= OFFLINE_ISSUE_DELAY:
            async_raise_offline_issue(hass, entry, str(err).replace(entry.data[CONF_HOST], "-"))
        raise ConfigEntryNotReady(
            translation_domain=DOMAIN,
            translation_key="cannot_connect",
            translation_placeholders={"error": str(err)},
        ) from err
    async_mark_online(hass, entry)
    hub = BshbHub(hass, entry, library_hub)
    try:
        snapshot = library_hub.snapshot()
        entry.runtime_data = BshbRuntime(hub=hub, snapshot=snapshot)
        _async_register_devices(hass, entry)
        entry.async_create_background_task(hass, hub.async_run(), f"{DOMAIN} updates {entry.title}")
        await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    except BaseException:
        await hub.async_close()
        raise

    async def _async_stop(_: Event) -> None:
        await hub.async_close()

    entry.async_on_unload(hass.bus.async_listen_once(EVENT_HOMEASSISTANT_STOP, _async_stop))
    return True


async def async_unload_entry(hass: HomeAssistant, entry: BshbConfigEntry) -> bool:
    """Unload the platforms and close the session."""
    unloaded = await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
    if unloaded:
        await entry.runtime_data.hub.async_close()
    return unloaded


async def async_remove_config_entry_device(
    hass: HomeAssistant, entry: BshbConfigEntry, device: dr.DeviceEntry
) -> bool:
    """Allow removing devices the controller no longer has; never the controller."""
    if entry.state is not ConfigEntryState.LOADED:
        return True
    snapshot = entry.runtime_data.snapshot
    known = {
        (DOMAIN, device_identifier(entry, d["id"]))
        for d in [snapshot["controller"], *snapshot["devices"]]
    }
    return not device.identifiers & known


async def async_remove_entry(hass: HomeAssistant, entry: BshbConfigEntry) -> None:
    """The entry is deleted: its outage and repair issue go with it."""
    async_mark_online(hass, entry)


def _async_register_devices(hass: HomeAssistant, entry: BshbConfigEntry) -> None:
    """Register the controller and its devices; remove devices it no longer has."""
    registry = dr.async_get(hass)
    snapshot = entry.runtime_data.snapshot
    controller = _async_register_device(registry, entry, snapshot["controller"], None)
    registered = {controller.id}
    for device in snapshot["devices"]:
        registered.add(_async_register_device(registry, entry, device, controller.id).id)
    for device_entry in dr.async_entries_for_config_entry(registry, entry.entry_id):
        if device_entry.id not in registered:
            _LOGGER.debug("Removing %s, the controller no longer has it", device_entry.name)
            registry.async_remove_device(device_entry.id)


def _async_register_device(
    registry: dr.DeviceRegistry,
    entry: BshbConfigEntry,
    device: Device,
    via_device_id: str | None,
) -> dr.DeviceEntry:
    return registry.async_get_or_create(
        config_entry_id=entry.entry_id,
        identifiers={(DOMAIN, device_identifier(entry, device["id"]))},
        manufacturer=device["manufacturer"] or MANUFACTURER,
        model=device["model"],
        name=device["name"],
        serial_number=device["serial_number"],
        suggested_area=device["suggested_area"],
        sw_version=device["sw_version"],
        via_device_id=via_device_id,
    )
