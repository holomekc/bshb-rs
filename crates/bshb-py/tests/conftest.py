"""Fixtures: an in-memory controller serving the sanitized installation of bshb-ha."""

import json
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest

from bshb.testing import FakeController

FIXTURE = Path(__file__).parents[2] / "bshb-ha" / "tests" / "fixtures" / "installation.json"
HOST = "shc.invalid"
PASSWORD = "system-password"


def installation() -> dict[str, Any]:
    data: dict[str, Any] = json.loads(FIXTURE.read_text(encoding="utf-8"))
    data["information"] = {"version": "10.17.2"}
    # The plug of the recording is unavailable: add one that answers.
    data["devices"].append(
        {
            "@type": "device",
            "id": "hdm:ZigBee:00000000000000a1",
            "rootDeviceId": "00-00-00-00-00-01",
            "deviceModel": "PLUG_COMPACT",
            "name": "Desk plug",
            "status": "AVAILABLE",
            "deviceServiceIds": ["PowerSwitch"],
        }
    )
    data["services"].append(
        {
            "@type": "DeviceServiceData",
            "id": "PowerSwitch",
            "deviceId": "hdm:ZigBee:00000000000000a1",
            "state": {"@type": "powerSwitchState", "switchState": "OFF"},
        }
    )
    # A universal switch: key presses become device triggers.
    data["devices"].append(
        {
            "@type": "device",
            "id": "hdm:ZigBee:00000000000000a4",
            "rootDeviceId": "00-00-00-00-00-01",
            "deviceModel": "WRC2",
            "name": "Universal switch",
            "status": "AVAILABLE",
            "deviceServiceIds": ["Keypad"],
        }
    )
    data["services"].append(
        {
            "@type": "DeviceServiceData",
            "id": "Keypad",
            "deviceId": "hdm:ZigBee:00000000000000a4",
            "state": {
                "@type": "keypadState",
                "keyName": "LOWER_BUTTON",
                "eventType": "PRESS_SHORT",
            },
        }
    )
    data["scenarios"] = [{"@type": "scenario", "id": "s1", "name": "Movie night"}]
    data["userdefinedstates"] = [
        {"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": False}
    ]
    return data


@pytest.fixture
def fake() -> Iterator[FakeController]:
    controller = FakeController(HOST, installation())
    yield controller
    controller.remove()
