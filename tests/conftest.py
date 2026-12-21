"""Fixtures of the Home Assistant integration tests.

The tests run the real bshb library against `bshb.testing.FakeController`, an in-memory
controller: the real snapshot, value mapping, event feed and commands. Fake hosts end in
`.invalid`, so a test can never reach a real controller.

The installation is the sanitized one of `crates/bshb-ha/tests/fixtures`, plus devices it
lacks: a plug that answers, a light, a shutter, a universal switch, a scenario, a
user-defined state, an available controller update and a controller message.
"""

from __future__ import annotations

import asyncio
from collections.abc import Callable, Generator
import json
from pathlib import Path
import time
from typing import Any

from bshb.testing import FakeController
from homeassistant.const import CONF_HOST
from homeassistant.core import HomeAssistant
import pytest
from pytest_homeassistant_custom_component.common import MockConfigEntry

from custom_components.bshb.const import (
    CONF_CERTIFICATE,
    CONF_PRIVATE_KEY,
    CONF_VERIFY_CERTIFICATE,
    DOMAIN,
)

HOST = "shc-test.invalid"
ROOT = "00-00-00-00-00-01"
MAC = "00:00:00:00:00:01"
PASSWORD = "system-password"

PLUG = "hdm:ZigBee:00000000000000a1"
LIGHT = "hdm:HUE:00000000000000a2"
SHUTTER = "hdm:ZigBee:00000000000000a3"
SWITCH = "hdm:ZigBee:00000000000000a4"
MESSAGE = "00000000-0000-0000-0000-000000000001"

FIXTURE = (
    Path(__file__).parent.parent / "crates" / "bshb-ha" / "tests" / "fixtures" / "installation.json"
)
# A self-signed client certificate made with `bshb.generate_certificate()`; the fake accepts
# any certificate.
_CERTIFICATE: dict[str, str] = {}


def _device(device_id: str, model: str, name: str, services: list[str]) -> dict[str, Any]:
    return {
        "@type": "device",
        "id": device_id,
        "rootDeviceId": ROOT,
        "deviceModel": model,
        "manufacturer": "BOSCH",
        "serial": device_id.rsplit(":", 1)[-1],
        "name": name,
        "status": "AVAILABLE",
        "deviceServiceIds": services,
    }


def _service(device_id: str, service: str, state: dict[str, Any]) -> dict[str, Any]:
    return {"@type": "DeviceServiceData", "id": service, "deviceId": device_id, "state": state}


def installation() -> dict[str, Any]:
    """The documents the fake serves."""
    data: dict[str, Any] = json.loads(FIXTURE.read_text(encoding="utf-8"))
    data["information"] = {
        "version": "10.17.2",
        "updateState": "UPDATE_AVAILABLE",
        "availableSoftwareVersion": "10.18.0",
    }
    data["devices"] += [
        _device(PLUG, "PLUG_COMPACT", "Desk plug", ["PowerSwitch"]),
        _device(
            LIGHT,
            "HUE_LIGHT",
            "Ceiling light",
            ["BinarySwitch", "MultiLevelSwitch", "HueColorTemperature"],
        ),
        _device(SHUTTER, "MICROMODULE_SHUTTER", "Shutter", ["ShutterControl"]),
        _device(SWITCH, "WRC2", "Universal switch", ["Keypad"]),
    ]
    data["services"] += [
        _service(PLUG, "PowerSwitch", {"@type": "powerSwitchState", "switchState": "OFF"}),
        _service(LIGHT, "BinarySwitch", {"@type": "binarySwitchState", "on": False}),
        _service(LIGHT, "MultiLevelSwitch", {"@type": "multiLevelSwitchState", "level": 50}),
        _service(
            LIGHT,
            "HueColorTemperature",
            {
                "@type": "colorTemperatureState",
                "colorTemperature": 250,
                "colorTemperatureRange": {"minCt": 153, "maxCt": 500},
            },
        ),
        _service(
            SHUTTER,
            "ShutterControl",
            {"@type": "shutterControlState", "level": 1.0, "operationState": "STOPPED"},
        ),
        _service(
            SWITCH,
            "Keypad",
            {
                "@type": "keypadState",
                "keyCode": 1,
                "keyName": "LOWER_BUTTON",
                "eventType": "PRESS_SHORT",
                "eventTimestamp": 1000,
            },
        ),
    ]
    data["scenarios"] = [{"@type": "scenario", "id": "s1", "name": "Movie night"}]
    data["userdefinedstates"] = [
        {"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": False}
    ]
    data["system"] = {"/messages": [message(MESSAGE, "DEVICE_UNAVAILABLE", "WARNING", PLUG)]}
    return data


def message(message_id: str, code: str, category: str, source_id: str) -> dict[str, Any]:
    """A controller message about a device."""
    return {
        "@type": "message",
        "id": message_id,
        "messageCode": {"name": code, "category": category},
        "sourceType": "DEVICE",
        "sourceId": source_id,
        "timestamp": 1767225600000,
        "arguments": {"deviceModel": "PLUG_COMPACT"},
    }


@pytest.fixture(autouse=True)
def auto_enable_custom_integrations(enable_custom_integrations: None) -> None:
    """Load custom_components/bshb in every test."""


@pytest.fixture
def fake() -> Generator[FakeController]:
    """The controller at HOST."""
    controller = FakeController(HOST, installation())
    controller.set_pairing(PASSWORD, 0)
    yield controller
    controller.remove()


@pytest.fixture
async def certificate() -> dict[str, str]:
    """A client certificate (made once per session)."""
    if not _CERTIFICATE:
        import bshb

        generated = await bshb.generate_certificate()
        _CERTIFICATE[CONF_CERTIFICATE] = generated.certificate_pem
        _CERTIFICATE[CONF_PRIVATE_KEY] = generated.private_key_pem
    return dict(_CERTIFICATE)


@pytest.fixture
def entry(certificate: dict[str, str]) -> MockConfigEntry:
    """A config entry of the controller at HOST, not added yet."""
    return MockConfigEntry(
        domain=DOMAIN,
        title="Bosch Smart Home Controller",
        unique_id=MAC,
        data={CONF_HOST: HOST, **certificate},
        options={CONF_VERIFY_CERTIFICATE: True},
    )


@pytest.fixture
async def loaded(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> MockConfigEntry:
    """The entry, set up, with the first refresh applied."""
    entry.add_to_hass(hass)
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    # The subscription's refresh arrives through the library's own threads.
    await until(hass, lambda: fake.subscribers() == 1)
    return entry


async def until(hass: HomeAssistant, condition: Callable[[], object], seconds: float = 5.0) -> None:
    """Wait until `condition` holds; the library delivers from its own threads.

    Sleeps in a thread, not on the event loop: tests that freeze the clock freeze the
    loop's timers too.
    """
    deadline = time.monotonic() + seconds
    while True:
        await hass.async_block_till_done()
        if condition():
            return
        if time.monotonic() > deadline:
            raise AssertionError("condition not met in time")
        await asyncio.to_thread(time.sleep, 0.01)
