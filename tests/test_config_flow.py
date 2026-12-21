"""Config flow: address, pairing, existing certificate, reauth, reconfigure, options."""

from __future__ import annotations

from ipaddress import ip_address
from typing import Any

import bshb
from bshb.testing import FakeController
from homeassistant.config_entries import SOURCE_USER, SOURCE_ZEROCONF
from homeassistant.const import CONF_HOST
from homeassistant.core import HomeAssistant
from homeassistant.data_entry_flow import FlowResult, FlowResultType
from homeassistant.helpers.service_info.zeroconf import ZeroconfServiceInfo
import pytest
from pytest_homeassistant_custom_component.common import MockConfigEntry

from custom_components.bshb.const import (
    CONF_CERTIFICATE,
    CONF_CLIENT_NAME,
    CONF_PRIVATE_KEY,
    CONF_SYSTEM_PASSWORD,
    CONF_VERIFY_CERTIFICATE,
    DOMAIN,
)

from .conftest import HOST, MAC, PASSWORD


@pytest.fixture(autouse=True)
def fast_pairing(monkeypatch: pytest.MonkeyPatch) -> None:
    """No delay between pairing attempts."""
    monkeypatch.setattr("custom_components.bshb.config_flow.PAIRING_DELAY", 0.0)
    monkeypatch.setattr("custom_components.bshb.config_flow.PAIRING_ATTEMPTS", 3)


async def _start(hass: HomeAssistant, host: str = HOST) -> FlowResult:
    result = await hass.config_entries.flow.async_init(DOMAIN, context={"source": SOURCE_USER})
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "user"
    return await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: host, CONF_VERIFY_CERTIFICATE: True}
    )


async def _pair(hass: HomeAssistant, result: FlowResult, password: str) -> FlowResult:
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {"next_step_id": "pair"}
    )
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "pair"
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_SYSTEM_PASSWORD: password, CONF_CLIENT_NAME: "Home Assistant"}
    )
    assert result["type"] is FlowResultType.SHOW_PROGRESS
    assert result["progress_action"] == "press_button"
    await hass.async_block_till_done()
    return await hass.config_entries.flow.async_configure(result["flow_id"])


async def test_pairing_creates_the_entry(hass: HomeAssistant, fake: FakeController) -> None:
    fake.set_paired(False)
    fake.set_pairing(PASSWORD, 2)
    result = await _start(hass)
    assert result["type"] is FlowResultType.MENU
    assert result["menu_options"] == ["pair", "certificate"]
    result = await _pair(hass, result, PASSWORD)
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert result["title"] == "Bosch Smart Home Controller"
    assert result["result"].unique_id == MAC
    data = result["data"]
    assert data[CONF_HOST] == HOST
    assert "BEGIN CERTIFICATE" in data[CONF_CERTIFICATE]
    assert "PRIVATE KEY" in data[CONF_PRIVATE_KEY]
    assert CONF_SYSTEM_PASSWORD not in data
    assert result["options"] == {CONF_VERIFY_CERTIFICATE: True}
    assert fake.paired


async def test_wrong_password_returns_to_the_form(
    hass: HomeAssistant, fake: FakeController
) -> None:
    fake.set_paired(False)
    result = await _pair(hass, await _start(hass), "wrong")
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "pair"
    assert result["errors"] == {"base": "pairing_failed"}


async def test_controller_gone_while_pairing(hass: HomeAssistant, fake: FakeController) -> None:
    result = await _start(hass)
    fake.set_reachable(False)
    result = await _pair(hass, result, PASSWORD)
    assert result["step_id"] == "pair"
    assert result["errors"] == {"base": "cannot_connect"}


async def test_existing_certificate(
    hass: HomeAssistant, fake: FakeController, certificate: dict[str, str]
) -> None:
    result = await _start(hass)
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {"next_step_id": "certificate"}
    )
    assert result["step_id"] == "certificate"
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_CERTIFICATE: "nope", CONF_PRIVATE_KEY: "nope"}
    )
    assert result["errors"] == {"base": "invalid_certificate"}
    fake.set_paired(False)
    result = await hass.config_entries.flow.async_configure(result["flow_id"], certificate)
    assert result["errors"] == {"base": "certificate_not_accepted"}
    fake.set_paired(True)
    result = await hass.config_entries.flow.async_configure(result["flow_id"], certificate)
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert result["data"] == {CONF_HOST: HOST, **{k: v.strip() for k, v in certificate.items()}}


async def test_unreachable_and_unknown_hosts(hass: HomeAssistant, fake: FakeController) -> None:
    result = await _start(hass, "nothing.invalid")
    assert result["type"] is FlowResultType.FORM
    assert result["errors"] == {"base": "cannot_connect"}
    fake.set_public_information({"apiVersions": ["3.12"]})
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: HOST, CONF_VERIFY_CERTIFICATE: False}
    )
    assert result["errors"] == {"base": "not_a_controller"}


async def test_configured_controller_aborts_and_takes_the_new_address(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    entry.add_to_hass(hass)
    hass.config_entries.async_update_entry(entry, data={**entry.data, CONF_HOST: "old.invalid"})
    result = await _start(hass)
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "already_configured"
    assert entry.data[CONF_HOST] == HOST


async def test_reauth_pairs_again(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    old = loaded.data[CONF_CERTIFICATE]
    result = await loaded.start_reauth_flow(hass)
    assert result["type"] is FlowResultType.MENU
    assert result["step_id"] == "reauth_confirm"
    result = await _pair(hass, result, PASSWORD)
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "reauth_successful"
    assert loaded.data[CONF_CERTIFICATE] != old
    assert loaded.data[CONF_HOST] == HOST


async def test_reauth_with_a_certificate(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    import bshb

    other = await bshb.generate_certificate()
    result = await loaded.start_reauth_flow(hass)
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {"next_step_id": "certificate"}
    )
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"],
        {CONF_CERTIFICATE: other.certificate_pem, CONF_PRIVATE_KEY: other.private_key_pem},
    )
    assert result["reason"] == "reauth_successful"
    assert loaded.data[CONF_CERTIFICATE] == other.certificate_pem.strip()


async def test_reconfigure(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    other = FakeController("other.invalid", {"devices": [], "services": [], "rooms": []})
    other.set_public_information({"macAddress": "00-00-00-00-00-99"})
    try:
        result = await loaded.start_reconfigure_flow(hass)
        assert result["step_id"] == "reconfigure"
        result = await hass.config_entries.flow.async_configure(
            result["flow_id"], {CONF_HOST: "missing.invalid"}
        )
        assert result["errors"] == {"base": "cannot_connect"}
        result = await hass.config_entries.flow.async_configure(
            result["flow_id"], {CONF_HOST: "other.invalid"}
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "wrong_controller"
    finally:
        other.remove()

    moved = FakeController("moved.invalid", {"devices": [], "services": [], "rooms": []})
    moved.set_public_information({"macAddress": "00-00-00-00-00-01"})
    try:
        result = await loaded.start_reconfigure_flow(hass)
        result = await hass.config_entries.flow.async_configure(
            result["flow_id"], {CONF_HOST: "moved.invalid"}
        )
        assert result["reason"] == "reconfigure_successful"
        assert loaded.data[CONF_HOST] == "moved.invalid"
    finally:
        moved.remove()
        await hass.async_block_till_done()


async def test_options_reload_the_entry(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    result = await hass.config_entries.options.async_init(loaded.entry_id)
    assert result["step_id"] == "init"
    result = await hass.config_entries.options.async_configure(
        result["flow_id"], {CONF_VERIFY_CERTIFICATE: False}
    )
    assert result["type"] is FlowResultType.CREATE_ENTRY
    await hass.async_block_till_done()
    assert loaded.options == {CONF_VERIFY_CERTIFICATE: False}


async def test_reauth_refuses_another_controller(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    fake.set_public_information({"macAddress": "00-00-00-00-00-99"})
    result = await loaded.start_reauth_flow(hass)
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "wrong_controller"


async def test_reauth_while_unreachable_still_offers_pairing(
    hass: HomeAssistant, fake: FakeController, loaded: MockConfigEntry
) -> None:
    fake.set_reachable(False)
    result = await loaded.start_reauth_flow(hass)
    assert result["type"] is FlowResultType.MENU


DISCOVERED = "192.0.2.10"


def _discovery(
    name: str = "Bosch SHC [00-00-00-00-00-01]._http._tcp.local.",
) -> ZeroconfServiceInfo:
    return ZeroconfServiceInfo(
        ip_address=ip_address(DISCOVERED),
        ip_addresses=[ip_address(DISCOVERED)],
        port=80,
        hostname="shc000000000001.local.",
        type="_http._tcp.local.",
        name=name,
        properties={},
    )


@pytest.fixture
def discovered_is_fake(monkeypatch: pytest.MonkeyPatch) -> None:
    """The discovered address reaches the fake controller (fakes only answer at .invalid)."""
    real = bshb.public_information

    async def public_information(host: str, **kwargs: Any) -> dict[str, Any]:
        return await real(HOST if host == DISCOVERED else host, **kwargs)

    monkeypatch.setattr(bshb, "public_information", public_information)


@pytest.mark.usefixtures("discovered_is_fake")
async def test_zeroconf_prefills_the_host(hass: HomeAssistant, fake: FakeController) -> None:
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=_discovery()
    )
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "user"
    schema = result["data_schema"]
    assert schema is not None
    suggested = {str(key): key.description for key in schema.schema}
    assert suggested[CONF_HOST] == {"suggested_value": DISCOVERED}
    # The user confirms (here: the fake's address) and pairs as usual.
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: HOST, CONF_VERIFY_CERTIFICATE: True}
    )
    assert result["type"] is FlowResultType.MENU
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {"next_step_id": "pair"}
    )
    assert result["step_id"] == "pair"


@pytest.mark.usefixtures("discovered_is_fake")
async def test_zeroconf_updates_a_configured_controller(
    hass: HomeAssistant, fake: FakeController, entry: MockConfigEntry
) -> None:
    entry.add_to_hass(hass)
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=_discovery()
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "already_configured"
    assert entry.data[CONF_HOST] == DISCOVERED


@pytest.mark.usefixtures("discovered_is_fake")
async def test_zeroconf_ignores_other_devices(hass: HomeAssistant, fake: FakeController) -> None:
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=_discovery("Printer._http._tcp.local.")
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "not_a_controller"
    fake.set_reachable(False)
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=_discovery()
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "cannot_connect"
