"""Setup, unload, devices, reconnects, repairs and reauthentication."""

from __future__ import annotations

from datetime import timedelta

from bshb.testing import FakeController
from freezegun.api import FrozenDateTimeFactory
from homeassistant.config_entries import ConfigEntryState
from homeassistant.const import STATE_UNAVAILABLE
from homeassistant.core import HomeAssistant
from homeassistant.helpers import (
    device_registry as dr,
    entity_registry as er,
    issue_registry as ir,
)
from pytest_homeassistant_custom_component.common import MockConfigEntry, async_fire_time_changed

from custom_components.bshb.const import DOMAIN

from .conftest import MAC, PLUG, ROOT, until


def entity_id(hass: HomeAssistant, platform: str, unique_id: str) -> str:
    """The entity id of a library unique id."""
    found = er.async_get(hass).async_get_entity_id(platform, DOMAIN, f"{MAC}_{unique_id}")
    assert found is not None, unique_id
    return found


SWITCH = f"{PLUG}_PowerSwitch_switch"


async def test_setup_and_unload(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    assert loaded.state is ConfigEntryState.LOADED
    assert hass.states.get(entity_id(hass, "switch", SWITCH)).state == "off"
    assert await hass.config_entries.async_unload(loaded.entry_id)
    await hass.async_block_till_done()
    assert loaded.state is ConfigEntryState.NOT_LOADED
    await until(hass, lambda: fake.subscribers() == 0)


async def test_devices(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    registry = dr.async_get(hass)
    controller = registry.async_get_device_by_identifier((DOMAIN, f"{MAC}_{ROOT}"), loaded.entry_id)
    assert controller is not None
    assert controller.sw_version == "10.17.2"
    assert controller.model == "SMART_HOME_CONTROLLER"
    plug = registry.async_get_device_by_identifier((DOMAIN, f"{MAC}_{PLUG}"), loaded.entry_id)
    assert plug is not None
    assert plug.name == "Desk plug"
    assert plug.via_device_id == controller.id
    # Thermostats hang below the room climate control the controller made their parent.
    room = registry.async_get_device_by_identifier(
        (DOMAIN, f"{MAC}_roomClimateControl_hz_1"), loaded.entry_id
    )
    thermostat = registry.async_get_device_by_identifier(
        (DOMAIN, f"{MAC}_hdm:ZigBee:0000000000000002"), loaded.entry_id
    )
    assert room is not None
    assert thermostat is not None
    assert room.via_device_id == controller.id
    assert thermostat.via_device_id == room.id
    devices = dr.async_entries_for_config_entry(registry, loaded.entry_id)
    assert len(devices) == 26
    # Rooms become suggested areas.
    assert any(d.area_id for d in devices)


async def test_stale_devices_are_removed(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    entry.add_to_hass(hass)
    registry = dr.async_get(hass)
    gone = registry.async_get_or_create(
        config_entry_id=entry.entry_id, identifiers={(DOMAIN, f"{MAC}_hdm:ZigBee:gone")}
    )
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    assert registry.async_get(gone.id) is None


async def test_entities_that_moved_platform_are_removed(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    entry.add_to_hass(hass)
    registry = er.async_get(hass)

    def register(platform: str, unique_id: str) -> er.RegistryEntry:
        return registry.async_get_or_create(
            platform, DOMAIN, f"{MAC}_{unique_id}", config_entry=entry
        )

    # An entity that moved to another platform keeps its unique id.
    moved = register("binary_sensor", SWITCH)
    gone = register("sensor", f"{PLUG}_Gone_value")
    kept = register("switch", SWITCH)
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    assert registry.async_get(moved.entity_id) is None
    # Missing ones stay: the controller may just not have answered.
    assert registry.async_get(gone.entity_id) is not None
    assert registry.async_get(kept.entity_id) is not None
    assert hass.states.get(kept.entity_id).state == "off"


async def test_not_paired_starts_reauth(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    fake.set_paired(False)
    entry.add_to_hass(hass)
    assert not await hass.config_entries.async_setup(entry.entry_id)
    assert entry.state is ConfigEntryState.SETUP_ERROR
    # The reauth flow asks the controller first; it is listed once it shows its menu.
    await hass.async_block_till_done()
    flows = hass.config_entries.flow.async_progress_by_handler(DOMAIN)
    assert [f["context"]["source"] for f in flows] == ["reauth"]


async def test_unreachable_retries(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    fake.set_reachable(False)
    entry.add_to_hass(hass)
    assert not await hass.config_entries.async_setup(entry.entry_id)
    assert entry.state is ConfigEntryState.SETUP_RETRY


async def test_outage_repair_issue_and_recovery(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    freezer: FrozenDateTimeFactory,
) -> None:
    switch = entity_id(hass, "switch", SWITCH)
    fake.set_reachable(False)
    await until(hass, lambda: hass.states.get(switch).state == STATE_UNAVAILABLE)
    issue_id = f"controller_offline_{loaded.entry_id}"
    issues = ir.async_get(hass)
    assert issues.async_get_issue(DOMAIN, issue_id) is None
    freezer.tick(timedelta(minutes=31))
    async_fire_time_changed(hass)
    await hass.async_block_till_done()
    assert issues.async_get_issue(DOMAIN, issue_id) is not None
    fake.set_reachable(True)
    await until(hass, lambda: hass.states.get(switch).state == "off")
    assert issues.async_get_issue(DOMAIN, issue_id) is None


async def test_revoked_certificate_starts_reauth(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    fake.set_paired(False)
    await until(hass, lambda: hass.config_entries.flow.async_progress_by_handler(DOMAIN))
    flows = hass.config_entries.flow.async_progress_by_handler(DOMAIN)
    assert flows[0]["context"]["source"] == "reauth"


async def test_new_devices_reload_the_entry(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    fake.push_event(
        {
            "@type": "device",
            "id": "hdm:ZigBee:00000000000000b1",
            "rootDeviceId": ROOT,
            "deviceModel": "PLUG_COMPACT",
            "name": "New plug",
            "status": "AVAILABLE",
            "deviceServiceIds": ["PowerSwitch"],
        }
    )
    registry = dr.async_get(hass)
    await until(
        hass,
        lambda: (
            registry.async_get_device_by_identifier(
                (DOMAIN, f"{MAC}_hdm:ZigBee:00000000000000b1"), loaded.entry_id
            )
            is not None
        ),
    )
    await until(hass, lambda: loaded.state is ConfigEntryState.LOADED)


async def test_removing_devices(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    from homeassistant.setup import async_setup_component

    assert await async_setup_component(hass, "config", {})
    registry = dr.async_get(hass)
    plug = registry.async_get_device_by_identifier((DOMAIN, f"{MAC}_{PLUG}"), loaded.entry_id)
    assert plug is not None
    from custom_components.bshb import async_remove_config_entry_device

    assert not await async_remove_config_entry_device(hass, loaded, plug)
    orphan = registry.async_get_or_create(
        config_entry_id=loaded.entry_id, identifiers={(DOMAIN, f"{MAC}_old")}
    )
    assert await async_remove_config_entry_device(hass, loaded, orphan)


async def test_setup_clears_an_old_outage_issue(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    entry.add_to_hass(hass)
    issue_id = f"controller_offline_{entry.entry_id}"
    ir.async_create_issue(
        hass,
        DOMAIN,
        issue_id,
        is_fixable=False,
        severity=ir.IssueSeverity.ERROR,
        translation_key="controller_offline",
        translation_placeholders={"title": "x", "error": "-"},
    )
    assert await hass.config_entries.async_setup(entry.entry_id)
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue_id) is None


async def test_revoked_certificate_is_no_outage(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    freezer: FrozenDateTimeFactory,
) -> None:
    fake.set_paired(False)
    await until(hass, lambda: hass.config_entries.flow.async_progress_by_handler(DOMAIN))
    freezer.tick(timedelta(minutes=31))
    async_fire_time_changed(hass)
    await hass.async_block_till_done()
    issue_id = f"controller_offline_{loaded.entry_id}"
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue_id) is None


async def test_unload_clears_the_outage_issue(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    freezer: FrozenDateTimeFactory,
) -> None:
    switch = entity_id(hass, "switch", SWITCH)
    fake.set_reachable(False)
    await until(hass, lambda: hass.states.get(switch).state == STATE_UNAVAILABLE)
    freezer.tick(timedelta(minutes=31))
    async_fire_time_changed(hass)
    await hass.async_block_till_done()
    issue_id = f"controller_offline_{loaded.entry_id}"
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue_id) is not None
    assert await hass.config_entries.async_unload(loaded.entry_id)
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue_id) is None


async def test_long_outage_across_setup_retries_raises_the_issue(
    hass: HomeAssistant,
    fake: FakeController,
    entry: MockConfigEntry,
    freezer: FrozenDateTimeFactory,
) -> None:
    fake.set_reachable(False)
    entry.add_to_hass(hass)
    issue_id = f"controller_offline_{entry.entry_id}"
    issues = ir.async_get(hass)
    assert not await hass.config_entries.async_setup(entry.entry_id)
    assert issues.async_get_issue(DOMAIN, issue_id) is None
    freezer.tick(timedelta(minutes=31))
    async_fire_time_changed(hass)
    await until(hass, lambda: issues.async_get_issue(DOMAIN, issue_id) is not None)
    fake.set_reachable(True)
    freezer.tick(timedelta(minutes=10))
    async_fire_time_changed(hass)
    await until(hass, lambda: entry.state is ConfigEntryState.LOADED)
    assert issues.async_get_issue(DOMAIN, issue_id) is None
