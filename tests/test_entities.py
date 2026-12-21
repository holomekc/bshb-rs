"""Entities of every platform: states, push updates, commands and availability."""

from __future__ import annotations

from typing import Any

from bshb.testing import FakeController
from homeassistant.const import ATTR_ENTITY_ID, STATE_UNAVAILABLE, STATE_UNKNOWN
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError
from homeassistant.helpers import entity_registry as er
import pytest
from pytest_homeassistant_custom_component.common import MockConfigEntry

from custom_components.bshb.const import DOMAIN

from .conftest import LIGHT, MAC, PLUG, ROOT, SHUTTER, SWITCH, until

ROOM_CLIMATE = "roomClimateControl_hz_1_RoomClimateControl_climate"
ALARM = "intrusionDetectionSystem_IntrusionDetectionControl_alarm_control_panel"


def entity_id(hass: HomeAssistant, platform: str, unique_id: str) -> str:
    """The entity id of a library unique id."""
    found = er.async_get(hass).async_get_entity_id(platform, DOMAIN, f"{MAC}_{unique_id}")
    assert found is not None, unique_id
    return found


def state(hass: HomeAssistant, entity: str) -> Any:
    """The state object of an entity."""
    found = hass.states.get(entity)
    assert found is not None, entity
    return found


async def call(hass: HomeAssistant, domain: str, service: str, entity: str, **data: Any) -> None:
    """Call a service on an entity."""
    await hass.services.async_call(domain, service, {ATTR_ENTITY_ID: entity, **data}, blocking=True)


def last_request(fake: FakeController) -> dict[str, Any]:
    """The last request the integration sent."""
    requests = fake.requests()
    assert requests
    return requests[-1]


async def test_every_platform_has_entities(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    entries = er.async_entries_for_config_entry(er.async_get(hass), loaded.entry_id)
    platforms = {e.domain for e in entries}
    assert platforms == {
        "alarm_control_panel",
        "binary_sensor",
        "button",
        "climate",
        "cover",
        "event",
        "light",
        "number",
        "select",
        "sensor",
        "switch",
        "update",
    }
    assert all(e.unique_id.startswith(f"{MAC}_") for e in entries)
    # Configuration entities carry their category, some start disabled.
    assert any(e.entity_category is not None for e in entries)
    assert any(e.disabled_by is not None for e in entries)


async def test_names_come_from_translations(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    registry = er.async_get(hass)
    lock = registry.async_get(
        entity_id(hass, "switch", "hdm:ZigBee:0000000000000002_Thermostat_child_lock")
    )
    assert lock is not None
    assert lock.translation_key == "child_lock"
    assert lock.has_entity_name
    # The device's main entity is named after its device.
    plug = state(hass, entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch"))
    assert plug.attributes["friendly_name"] == "Desk plug"
    scenario = state(hass, entity_id(hass, "button", f"{ROOT}_scenario_s1"))
    assert scenario.attributes["friendly_name"].endswith("Movie night")


async def test_entity_ids_are_english_in_a_german_home_assistant(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    hass.config.language = "de"
    entry.add_to_hass(hass)
    registry = er.async_get(hass)
    # Registered before: keeps its entity id.
    kept = registry.async_get_or_create(
        "switch",
        DOMAIN,
        f"{MAC}_{PLUG}_PowerSwitch_switch",
        config_entry=entry,
        suggested_object_id="schreibtisch",
    )
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    for platform, unique_id, expected in [
        ("climate", ROOM_CLIMATE, "climate.living_room"),
        (
            "switch",
            "hdm:ZigBee:0000000000000002_Thermostat_child_lock",
            "switch.radiator_thermostat_1_child_lock",
        ),
        (
            "sensor",
            "hdm:ZigBee:0000000000000002_TemperatureLevel_temperature",
            "sensor.radiator_thermostat_1_temperature",
        ),
        (
            "binary_sensor",
            "hdm:ZigBee:0000000000000001_ShutterContact_contact",
            "binary_sensor.window_contact_1",
        ),
        (
            "binary_sensor",
            "smokeDetectionSystem_SurveillanceAlarm_smoke",
            "binary_sensor.smoke_detection_system",
        ),
        ("update", f"{ROOT}_controller_firmware", "update.smart_home_controller_firmware"),
    ]:
        assert entity_id(hass, platform, unique_id) == expected
    assert entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch") == kept.entity_id
    assert kept.entity_id == "switch.schreibtisch"
    # Names stay translated.
    lock = state(hass, "switch.radiator_thermostat_1_child_lock")
    assert lock.attributes["friendly_name"].endswith("Kindersicherung")


async def test_switch(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    switch = entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch")
    assert state(hass, switch).state == "off"
    await call(hass, "switch", "turn_on", switch)
    request = last_request(fake)
    assert request["method"] == "PUT"
    assert request["path"] == f"/smarthome/devices/{PLUG}/services/PowerSwitch/state"
    assert request["body"]["switchState"] == "ON"
    await until(hass, lambda: state(hass, switch).state == "on")


async def test_push_updates(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    switch = entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch")
    fake.push_event(
        {
            "@type": "DeviceServiceData",
            "id": "PowerSwitch",
            "deviceId": PLUG,
            "state": {"@type": "powerSwitchState", "switchState": "ON"},
        }
    )
    await until(hass, lambda: state(hass, switch).state == "on")


async def test_user_defined_state(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    switch = entity_id(hass, "switch", f"{ROOT}_userdefinedstate_u1")
    assert state(hass, switch).state == "off"
    await call(hass, "switch", "turn_on", switch)
    assert last_request(fake)["path"] == "/smarthome/userdefinedstates/u1/state"
    await until(hass, lambda: state(hass, switch).state == "on")


async def test_scenario_button(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    button = entity_id(hass, "button", f"{ROOT}_scenario_s1")
    await call(hass, "button", "press", button)
    request = last_request(fake)
    assert request["method"] == "POST"
    assert request["path"] == "/smarthome/scenarios/s1/triggers"


async def test_sensor_and_binary_sensor(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    registry = er.async_get(hass)
    entries = er.async_entries_for_config_entry(registry, loaded.entry_id)
    temperatures = [
        e.entity_id
        for e in entries
        if e.domain == "sensor" and e.original_device_class == "temperature" and not e.disabled_by
    ]
    assert temperatures
    measured = state(hass, temperatures[0])
    assert measured.attributes["unit_of_measurement"] == "°C"
    assert measured.attributes["state_class"] == "measurement"
    float(measured.state)
    binaries = [e.entity_id for e in entries if e.domain == "binary_sensor" and not e.disabled_by]
    assert binaries
    assert {state(hass, b).state for b in binaries} <= {
        "on",
        "off",
        STATE_UNKNOWN,
        STATE_UNAVAILABLE,
    }


async def test_select_and_number(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    device = "hdm:ZigBee:0000000000000002"
    select = entity_id(hass, "select", f"{device}_DisplayDirection_display_direction")
    assert state(hass, select).state == "normal"
    assert "reversed" in state(hass, select).attributes["options"]
    await call(hass, "select", "select_option", select, option="reversed")
    assert (
        last_request(fake)["path"] == f"/smarthome/devices/{device}/services/DisplayDirection/state"
    )

    number = entity_id(hass, "number", f"{device}_TemperatureOffset_temperature_offset")
    assert float(state(hass, number).state) == 0.0
    await call(hass, "number", "set_value", number, value=0.5)
    request = last_request(fake)
    assert request["path"] == f"/smarthome/devices/{device}/services/TemperatureOffset/state"
    assert request["body"]["offset"] == 0.5


async def test_climate(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    climate = entity_id(hass, "climate", ROOM_CLIMATE)
    current = state(hass, climate)
    assert current.state == "auto"
    assert current.attributes["current_temperature"] == 17.0
    assert "heat" in current.attributes["hvac_modes"]
    await call(hass, "climate", "set_temperature", climate, temperature=21.5)
    request = last_request(fake)
    assert request["path"].startswith("/smarthome/devices/roomClimateControl_hz_1/services/")
    await call(hass, "climate", "set_hvac_mode", climate, hvac_mode="heat")
    assert last_request(fake)["method"] == "PUT"


async def test_cover(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    cover = entity_id(hass, "cover", f"{SHUTTER}_ShutterControl_cover")
    assert state(hass, cover).state == "open"
    assert state(hass, cover).attributes["current_position"] == 100
    await call(hass, "cover", "set_cover_position", cover, position=40)
    request = last_request(fake)
    assert request["path"] == f"/smarthome/devices/{SHUTTER}/services/ShutterControl/state"
    assert request["body"]["level"] == pytest.approx(0.4)
    await call(hass, "cover", "stop_cover", cover)
    assert last_request(fake)["body"]["operationState"] == "STOPPED"


async def test_light(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    light = entity_id(hass, "light", f"{LIGHT}_BinarySwitch_light")
    assert state(hass, light).state == "off"
    assert state(hass, light).attributes["supported_color_modes"] == ["color_temp"]
    fake.clear_requests()
    await call(hass, "light", "turn_on", light, brightness=255, color_temp_kelvin=3000)
    paths = [r["path"] for r in fake.requests()]
    assert f"/smarthome/devices/{LIGHT}/services/BinarySwitch/state" in paths
    assert f"/smarthome/devices/{LIGHT}/services/MultiLevelSwitch/state" in paths
    await until(hass, lambda: state(hass, light).state == "on")
    await call(hass, "light", "turn_off", light)
    await until(hass, lambda: state(hass, light).state == "off")


async def test_alarm_control_panel(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    panel = entity_id(hass, "alarm_control_panel", ALARM)
    assert state(hass, panel).state == "armed_away"
    await call(hass, "alarm_control_panel", "alarm_disarm", panel)
    request = last_request(fake)
    assert request["method"] == "POST"
    assert "intrusion" in request["path"]


async def test_events(hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry) -> None:
    event = entity_id(hass, "event", f"{SWITCH}_Keypad_button")
    before = state(hass, event)
    # The press that happened before Home Assistant started is not an event.
    assert before.state == STATE_UNKNOWN
    assert "lower_button_press_short" in before.attributes["event_types"]
    fake.push_event(
        {
            "@type": "DeviceServiceData",
            "id": "Keypad",
            "deviceId": SWITCH,
            "state": {
                "@type": "keypadState",
                "keyCode": 2,
                "keyName": "UPPER_BUTTON",
                "eventType": "PRESS_LONG",
                "eventTimestamp": 2000,
            },
        }
    )
    await until(hass, lambda: state(hass, event).state != STATE_UNKNOWN)
    assert state(hass, event).attributes["event_type"] == "upper_button_press_long"


async def test_unavailable_device(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    # The fixture's plug does not answer the controller.
    plug = entity_id(hass, "switch", "hdm:ZigBee:0000000000000005_PowerSwitch_switch")
    assert state(hass, plug).state == STATE_UNAVAILABLE


async def test_rejected_commands(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    hub = loaded.runtime_data.hub
    uid = f"{PLUG}_PowerSwitch_switch"
    with pytest.raises(ServiceValidationError) as invalid:
        await hub.async_command(uid, {"command": "set_temperature", "value": 20.0})
    assert invalid.value.translation_key == "command_invalid"
    fake.set_reachable(False)
    with pytest.raises(HomeAssistantError) as failed:
        await hub.async_command(uid, {"command": "turn_on"})
    assert not isinstance(failed.value, ServiceValidationError)
    assert failed.value.translation_key == "command_failed"


async def test_recovery_after_outage(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    switch = entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch")
    fake.set_reachable(False)
    await until(hass, lambda: state(hass, switch).state == STATE_UNAVAILABLE)
    fake.set_reachable(True)
    await until(hass, lambda: state(hass, switch).state == "off")


async def test_reloaded_states_are_not_events(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    event = entity_id(hass, "event", f"{SWITCH}_Keypad_button")
    switch = entity_id(hass, "switch", f"{PLUG}_PowerSwitch_switch")
    # A press during an outage, seen only when the states are reloaded.
    fake.set_service_state(
        SWITCH,
        "Keypad",
        {
            "@type": "keypadState",
            "keyCode": 2,
            "keyName": "UPPER_BUTTON",
            "eventType": "PRESS_LONG",
            "eventTimestamp": 3000,
        },
    )
    fake.set_service_state(PLUG, "PowerSwitch", {"@type": "powerSwitchState", "switchState": "ON"})
    fake.resubscribe()
    await until(hass, lambda: state(hass, switch).state == "on")
    assert state(hass, event).state == STATE_UNKNOWN
