"""Controller-level features: firmware update, attributes, repairs, device triggers, services."""

from __future__ import annotations

from datetime import datetime
from typing import Any

from bshb.testing import FakeController
from freezegun.api import FrozenDateTimeFactory
from homeassistant.components.climate import ClimateEntity
from homeassistant.components.device_automation import DeviceAutomationType
from homeassistant.components.repairs import repairs_flow_manager
from homeassistant.components.update import UpdateEntityFeature
from homeassistant.core import HomeAssistant, ServiceCall
from homeassistant.exceptions import ServiceValidationError
from homeassistant.helpers import device_registry as dr, issue_registry as ir
from homeassistant.setup import async_setup_component
from homeassistant.util import dt as dt_util
from homeassistant.util.unit_system import US_CUSTOMARY_SYSTEM
import probatio as vol
import pytest
from pytest_homeassistant_custom_component.common import (
    MockConfigEntry,
    async_get_device_automations,
    async_mock_service,
)

from custom_components.bshb.climate import BshbClimate
from custom_components.bshb.const import DOMAIN

from .conftest import HOST, MAC, MESSAGE, PLUG, ROOT, SWITCH, installation, message, until
from .test_entities import ROOM_CLIMATE, call, entity_id, last_request, state

FIRMWARE = f"{ROOT}_controller_firmware"
MESSAGES = f"{ROOT}_messages_messages"
OTHER_MESSAGE = "00000000-0000-0000-0000-000000000002"


def issue_id(entry: MockConfigEntry, message_id: str) -> str:
    """Repair issue id of a controller message."""
    return f"message_{entry.entry_id}_{message_id}"


def keypad_event(key: str, press: str, timestamp: int) -> dict[str, Any]:
    """A key press of the universal switch."""
    return {
        "@type": "DeviceServiceData",
        "id": "Keypad",
        "deviceId": SWITCH,
        "state": {
            "@type": "keypadState",
            "keyName": key,
            "eventType": press,
            "eventTimestamp": timestamp,
        },
    }


async def test_firmware_update(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    update = entity_id(hass, "update", FIRMWARE)
    current = state(hass, update)
    assert current.state == "on"
    assert current.attributes["installed_version"] == "10.17.2"
    assert current.attributes["latest_version"] == "10.18.0"
    assert current.attributes["in_progress"] is False
    features = UpdateEntityFeature(current.attributes["supported_features"])
    assert features == UpdateEntityFeature.INSTALL | UpdateEntityFeature.PROGRESS
    assert current.attributes["device_class"] == "firmware"
    await call(hass, "update", "install", update)
    request = last_request(fake)
    assert request["method"] == "POST"
    assert request["path"] == "/smarthome/rootdevices/startSoftwareUpdate"


async def test_firmware_update_in_progress(hass: HomeAssistant, entry: MockConfigEntry) -> None:
    data = installation()
    data["information"] = {"version": "10.17.2", "updateState": "UPDATE_IN_PROGRESS"}
    fake = FakeController(HOST, data)
    try:
        entry.add_to_hass(hass)
        assert await hass.config_entries.async_setup(entry.entry_id)
        await hass.async_block_till_done()
        current = state(hass, entity_id(hass, "update", FIRMWARE))
        assert current.attributes["in_progress"] is True
        assert current.attributes["latest_version"] == "available"
        await hass.config_entries.async_unload(entry.entry_id)
    finally:
        fake.remove()


async def test_attributes(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    messages = state(hass, entity_id(hass, "sensor", MESSAGES))
    assert float(messages.state) == 1
    assert messages.attributes["messages"] == [
        {
            "id": MESSAGE,
            "code": "device_unavailable",
            "category": "warning",
            "source_type": "device",
            "source_id": PLUG,
            "timestamp": "2026-01-01T00:00:00Z",
        }
    ]
    # Entities without attributes have none of their own.
    plug = state(hass, entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch"))
    assert "messages" not in plug.attributes


async def test_messages_become_repair_issues(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    registry = ir.async_get(hass)
    issue = registry.async_get_issue(DOMAIN, issue_id(loaded, MESSAGE))
    assert issue is not None
    assert issue.translation_key == "device_unavailable"
    assert issue.severity is ir.IssueSeverity.WARNING
    assert issue.is_fixable
    assert issue.translation_placeholders is not None
    assert issue.translation_placeholders["device"] == "Desk plug"

    # A new alarm message raises a critical issue.
    fake.push_event(message(OTHER_MESSAGE, "INTRUSION_ALARM", "ALARM", PLUG))
    await until(hass, lambda: registry.async_get_issue(DOMAIN, issue_id(loaded, OTHER_MESSAGE)))
    alarm = registry.async_get_issue(DOMAIN, issue_id(loaded, OTHER_MESSAGE))
    assert alarm is not None
    assert alarm.severity is ir.IssueSeverity.CRITICAL
    assert alarm.translation_key == "intrusion_alarm"

    # A message deleted on the controller takes its issue along.
    fake.push_event({"@type": "message", "id": OTHER_MESSAGE, "deleted": True})
    await until(
        hass, lambda: registry.async_get_issue(DOMAIN, issue_id(loaded, OTHER_MESSAGE)) is None
    )
    assert registry.async_get_issue(DOMAIN, issue_id(loaded, MESSAGE)) is not None

    # Removing the entry removes its issues.
    assert await hass.config_entries.async_remove(loaded.entry_id)
    assert registry.async_get_issue(DOMAIN, issue_id(loaded, MESSAGE)) is None


async def test_fixing_an_issue_deletes_the_message(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    assert await async_setup_component(hass, "repairs", {})
    manager = repairs_flow_manager(hass)
    assert manager is not None
    issue = issue_id(loaded, MESSAGE)
    result = await manager.async_init(DOMAIN, context={"issue_id": issue})
    assert result["type"] == "form"
    assert result["step_id"] == "confirm"
    result = await manager.async_configure(result["flow_id"], {})
    assert result["type"] == "create_entry"
    request = last_request(fake)
    assert request["method"] == "DELETE"
    assert request["path"] == f"/smarthome/messages/{MESSAGE}"
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue) is None


async def test_fixing_fails_while_unreachable(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    assert await async_setup_component(hass, "repairs", {})
    manager = repairs_flow_manager(hass)
    assert manager is not None
    issue = issue_id(loaded, MESSAGE)
    result = await manager.async_init(DOMAIN, context={"issue_id": issue})
    fake.set_reachable(False)
    result = await manager.async_configure(result["flow_id"], {})
    assert result["type"] == "abort"
    assert result["reason"] == "fix_failed"
    assert ir.async_get(hass).async_get_issue(DOMAIN, issue) is not None


async def test_device_triggers(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    registry = dr.async_get(hass)
    device = registry.async_get_device_by_identifier((DOMAIN, f"{MAC}_{SWITCH}"), loaded.entry_id)
    assert device is not None
    triggers = await async_get_device_automations(hass, DeviceAutomationType.TRIGGER, device.id)
    found = {(t["type"], t["subtype"]) for t in triggers if t["domain"] == DOMAIN}
    assert ("button_short_press", "lower_button") in found
    assert ("button_long_press", "upper_button") in found
    plug = registry.async_get_device_by_identifier((DOMAIN, f"{MAC}_{PLUG}"), loaded.entry_id)
    assert plug is not None
    plug_triggers = await async_get_device_automations(hass, DeviceAutomationType.TRIGGER, plug.id)
    assert not [t for t in plug_triggers if t["domain"] == DOMAIN]

    calls: list[ServiceCall] = async_mock_service(hass, "test", "automation")
    assert await async_setup_component(
        hass,
        "automation",
        {
            "automation": {
                "triggers": {
                    "trigger": "device",
                    "domain": DOMAIN,
                    "device_id": device.id,
                    "type": "button_short_press",
                    "subtype": "upper_button",
                },
                "actions": {
                    "action": "test.automation",
                    "data": {"subtype": "{{ trigger.subtype }}"},
                },
            }
        },
    )
    event = entity_id(hass, "event", f"{SWITCH}_Keypad_button")

    async def press(key: str, kind: str, timestamp: int) -> None:
        fake.push_event(keypad_event(key, kind, timestamp))
        expected = f"{key.lower()}_{kind.lower()}"
        await until(hass, lambda: state(hass, event).attributes.get("event_type") == expected)

    # Other presses of the device do not fire.
    await press("UPPER_BUTTON", "PRESS_LONG", 2000)
    await press("LOWER_BUTTON", "PRESS_SHORT", 3000)
    assert not calls
    await press("UPPER_BUTTON", "PRESS_SHORT", 4000)
    await until(hass, lambda: calls)
    # The same press again (a new event) fires again; reloaded states do not.
    fake.push_event(keypad_event("UPPER_BUTTON", "PRESS_SHORT", 5000))
    await until(hass, lambda: len(calls) == 2)
    fake.resubscribe()
    await until(hass, lambda: fake.subscribers() == 1)
    await hass.async_block_till_done()
    assert len(calls) == 2
    assert calls[0].data == {"subtype": "upper_button"}


async def test_set_temporary_temperature(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    freezer: FrozenDateTimeFactory,
) -> None:
    await hass.config.async_set_time_zone("Europe/Berlin")
    freezer.move_to(datetime(2026, 12, 21, 11, 0, tzinfo=dt_util.UTC))
    climate = entity_id(hass, "climate", ROOM_CLIMATE)
    service = (DOMAIN, "set_temporary_temperature")

    await hass.services.async_call(
        *service,
        {"entity_id": climate, "temperature": 22.5, "duration": {"hours": 2}},
        blocking=True,
    )
    request = last_request(fake)
    assert request["path"].endswith("/RoomClimateControl/operation/startCustomDuration")
    assert request["body"] == [22.5, "2026-12-21T14:00:00+01:00"]

    # A time without zone is in the zone of Home Assistant.
    await hass.services.async_call(
        *service,
        {"entity_id": climate, "temperature": 20, "until": "2026-12-21 18:30:00"},
        blocking=True,
    )
    assert last_request(fake)["body"] == [20.0, "2026-12-21T18:30:00+01:00"]

    with pytest.raises(ServiceValidationError, match="past"):
        await hass.services.async_call(
            *service,
            {"entity_id": climate, "temperature": 20, "until": "2026-12-21 08:00:00"},
            blocking=True,
        )
    with pytest.raises(ServiceValidationError):
        await hass.services.async_call(
            *service,
            {"entity_id": climate, "temperature": 99, "duration": "01:00:00"},
            blocking=True,
        )
    with pytest.raises(vol.Invalid, match="duration or until"):
        await hass.services.async_call(
            *service, {"entity_id": climate, "temperature": 20}, blocking=True
        )

    # Temperatures are given in the unit system of Home Assistant.
    hass.config.units = US_CUSTOMARY_SYSTEM
    await hass.services.async_call(
        *service,
        {"entity_id": climate, "temperature": 72.5, "duration": "00:30:00"},
        blocking=True,
    )
    assert last_request(fake)["body"] == [22.5, "2026-12-21T12:30:00+01:00"]


async def test_climate_uses_native_temperatures(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    caplog: pytest.LogCaptureFixture,
) -> None:
    # Home Assistant 2026.12 reads the native_ names and reports subclasses that provide
    # only the old ones; older versions read the old ones.
    provided = vars(BshbClimate)
    for old, native in [
        ("_attr_temperature_unit", "_attr_native_temperature_unit"),
        ("current_temperature", "native_current_temperature"),
        ("target_temperature", "native_target_temperature"),
    ]:
        assert native in provided, native
        if not hasattr(ClimateEntity, native):
            assert old in provided, old
    climate = state(hass, entity_id(hass, "climate", ROOM_CLIMATE))
    assert climate.attributes["current_temperature"] is not None
    assert climate.attributes["temperature"] is not None
    assert "deprecated" not in caplog.text
