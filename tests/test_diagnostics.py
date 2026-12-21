"""Diagnostics leave out the certificate, the key, the address and identifiers."""

from __future__ import annotations

import json

from bshb.testing import FakeController
from homeassistant.core import HomeAssistant
from pytest_homeassistant_custom_component.common import MockConfigEntry
from pytest_homeassistant_custom_component.typing import ClientSessionGenerator

from custom_components.bshb.diagnostics import async_get_config_entry_diagnostics

from .conftest import HOST, ROOT


async def test_diagnostics_are_redacted(
    hass: HomeAssistant,
    fake: FakeController,
    loaded: MockConfigEntry,
    hass_client: ClientSessionGenerator,
) -> None:
    data = await async_get_config_entry_diagnostics(hass, loaded)
    text = json.dumps(data)
    assert "BEGIN CERTIFICATE" not in text
    assert "PRIVATE KEY" not in text
    assert HOST not in text
    assert ROOT not in text
    assert "hdm:ZigBee:00000000000000a1" not in text
    assert data["online"] is True
    assert data["entry"]["data"]["host"] == "**REDACTED**"
    assert data["installation"]["devices"]
