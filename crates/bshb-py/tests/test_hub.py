"""The library end to end against the in-memory controller."""

import asyncio
from typing import Any

import pytest

import bshb
from bshb.testing import FakeController

from .conftest import HOST, PASSWORD

ROOT = "00-00-00-00-00-01"
GUESTS = f"{ROOT}_userdefinedstate_u1"
MOVIE = f"{ROOT}_scenario_s1"


async def connect() -> bshb.Hub:
    certificate = await bshb.generate_certificate()
    return await bshb.Hub.connect(HOST, certificate, probe_interval=0.05)


async def next_update(stream: bshb.UpdateStream) -> bshb.Update:
    return await asyncio.wait_for(anext(stream), 5)


def switch_entity(hub: bshb.Hub) -> dict[str, Any]:
    for entity in hub.snapshot()["entities"]:
        if (
            entity["platform"] == "switch"
            and entity["service_id"] == "PowerSwitch"
            and hub.available(entity["device_id"])
        ):
            return dict(entity)
    raise AssertionError("no available power switch in the fixture")


async def test_certificates_round_trip() -> None:
    certificate = await bshb.generate_certificate()
    assert "BEGIN CERTIFICATE" in certificate.certificate_pem
    assert "PRIVATE KEY" in certificate.private_key_pem
    loaded = bshb.Certificate(certificate.certificate_pem, certificate.private_key_pem)
    assert loaded == certificate
    assert "PRIVATE" not in repr(loaded)
    with pytest.raises(bshb.InvalidCertificate):
        bshb.Certificate("nope", "nope")


async def test_public_information(fake: FakeController) -> None:
    info = await bshb.public_information(HOST)
    assert info["macAddress"] == ROOT
    fake.set_reachable(False)
    with pytest.raises(bshb.CannotConnect):
        await bshb.public_information(HOST)
    with pytest.raises(bshb.CannotConnect):
        await bshb.public_information("other.invalid")


async def test_pairing_waits_for_the_button(fake: FakeController) -> None:
    certificate = await bshb.generate_certificate()
    fake.set_paired(False)
    fake.set_pairing(PASSWORD, 2)
    with pytest.raises(bshb.PairingError):
        await bshb.pair(HOST, certificate, "wrong", attempts=3, delay=0)
    await bshb.pair(HOST, certificate, PASSWORD, attempts=3, delay=0)
    assert fake.paired


async def test_snapshot_and_values(fake: FakeController) -> None:
    hub = await connect()
    assert hub.controller_id == ROOT
    assert hub.online
    snapshot = hub.snapshot()
    assert snapshot["controller"]["id"] == ROOT
    assert snapshot["controller"]["sw_version"] == "10.17.2"
    assert len(snapshot["devices"]) == 22
    platforms = {e["platform"] for e in snapshot["entities"]}
    assert {"sensor", "binary_sensor", "switch", "climate", "button"} <= platforms
    for entity in snapshot["entities"]:
        value = hub.value(entity["unique_id"])
        assert value is None or isinstance(value, bool | float | str | dict)
    assert hub.value(GUESTS) is False
    assert hub.value("unknown") is None
    assert not hub.available("hdm:ZigBee:0000000000000005"), "unavailable in the fixture"
    assert hub.available(ROOT)
    diagnostics = hub.diagnostics()
    assert ROOT not in str(diagnostics)
    await hub.close()


async def test_updates_and_commands(fake: FakeController) -> None:
    hub = await connect()
    stream = hub.updates()
    first = await next_update(stream)
    assert first.online
    assert first.changed
    assert first.refreshed

    switch = switch_entity(hub)
    before = hub.value(switch["unique_id"])
    command: bshb.types.Command = {"command": "turn_off" if before else "turn_on"}
    await hub.command(switch["unique_id"], command)
    update = await next_update(stream)
    assert switch["unique_id"] in update.changed
    assert not update.refreshed
    assert hub.value(switch["unique_id"]) is (not before)
    request = fake.requests()[-1]
    assert request["method"] == "PUT"
    assert request["path"].endswith("/services/PowerSwitch/state")

    await hub.command(GUESTS, {"command": "turn_on"})
    assert GUESTS in (await next_update(stream)).changed
    assert hub.value(GUESTS) is True

    await hub.command(MOVIE, {"command": "press"})
    assert fake.requests()[-1]["path"] == "/smarthome/scenarios/s1/triggers"

    with pytest.raises(bshb.CommandError):
        await hub.command(switch["unique_id"], {"command": "press"})
    with pytest.raises(bshb.CommandError):
        await hub.command(switch["unique_id"], {"command": "fly"})
    with pytest.raises(bshb.CommandError):
        await hub.command("unknown", {"command": "press"})
    with pytest.raises(bshb.UsageError):
        hub.updates()

    await hub.close()
    with pytest.raises(StopAsyncIteration):
        await next_update(stream)
    assert fake.subscribers() == 0


async def test_outage_and_recovery(fake: FakeController) -> None:
    hub = await connect()
    stream = hub.updates()
    await next_update(stream)
    fake.set_reachable(False)
    update = await next_update(stream)
    assert not update.online
    assert update.error
    assert not hub.online
    assert hub.last_error
    fake.set_reachable(True)
    assert (await next_update(stream)).online
    fake.set_paired(False)
    update = await next_update(stream)
    assert update.not_paired
    assert hub.not_paired
    await hub.close()


async def test_new_devices_change_the_structure(fake: FakeController) -> None:
    hub = await connect()
    stream = hub.updates()
    await next_update(stream)
    fake.push_event(
        {
            "@type": "device",
            "id": "hdm:ZigBee:00000000000000ff",
            "rootDeviceId": ROOT,
            "deviceModel": "PLUG_COMPACT",
            "name": "New plug",
            "status": "AVAILABLE",
            "deviceServiceIds": ["PowerSwitch"],
        }
    )
    assert (await next_update(stream)).structure_changed
    await hub.close()


async def test_connect_errors(fake: FakeController) -> None:
    certificate = await bshb.generate_certificate()
    fake.set_paired(False)
    with pytest.raises(bshb.NotPaired):
        await bshb.Hub.connect(HOST, certificate)
    fake.set_reachable(False)
    with pytest.raises(bshb.CannotConnect):
        await bshb.Hub.connect(HOST, certificate)
    with pytest.raises(bshb.UsageError):
        await bshb.Hub.connect(HOST, certificate, timeout=-1)
