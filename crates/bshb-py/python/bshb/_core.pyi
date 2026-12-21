"""The Rust extension. Import from `bshb` instead."""

from collections.abc import AsyncIterator
from typing import Any, Self, final

from bshb.types import Command, DeviceTrigger, RepairIssue, Snapshot, Value

__version__: str
__all__ = [
    "Certificate",
    "FakeController",
    "Hub",
    "Update",
    "UpdateStream",
    "__version__",
    "generate_certificate",
    "pair",
    "public_information",
]

@final
class Certificate:
    """A client certificate with its private key, both PEM."""

    def __new__(cls, certificate_pem: str, private_key_pem: str) -> Self: ...
    def __eq__(self, other: object, /) -> bool: ...
    @property
    def certificate_pem(self) -> str: ...
    @property
    def private_key_pem(self) -> str: ...

async def generate_certificate() -> Certificate:
    """A new self-signed client certificate."""

async def public_information(
    host: str, *, verify_certificate: bool = True, timeout: float = 10.0
) -> dict[str, Any]:
    """The controller's public information (`macAddress`, `shcGeneration`, ...); no pairing
    needed."""

async def pair(
    host: str,
    certificate: Certificate,
    system_password: str,
    *,
    name: str = "Home Assistant",
    identifier: str | None = None,
    attempts: int = 24,
    delay: float = 5.0,
    verify_certificate: bool = True,
    timeout: float = 10.0,
) -> None:
    """Registers `certificate` with the controller; the user has to press its button.
    Retries `attempts` times, `delay` seconds apart."""

@final
class Update:
    """What changed since the previous update."""

    @property
    def changed(self) -> set[str]: ...
    @property
    def structure_changed(self) -> bool: ...
    @property
    def refreshed(self) -> bool:
        """All states were reloaded: changed values are the current state, not new events."""
    @property
    def online(self) -> bool: ...
    @property
    def error(self) -> str | None: ...
    @property
    def not_paired(self) -> bool: ...

@final
class UpdateStream(AsyncIterator[Update]):
    def __aiter__(self) -> UpdateStream: ...
    async def __anext__(self) -> Update: ...

@final
class Hub:
    """A connected controller."""

    @staticmethod
    async def connect(
        host: str,
        certificate: Certificate,
        *,
        verify_certificate: bool = True,
        timeout: float = 10.0,
        probe_interval: float = 30.0,
    ) -> Hub: ...
    @property
    def controller_id(self) -> str: ...
    @property
    def online(self) -> bool: ...
    @property
    def last_error(self) -> str | None: ...
    @property
    def not_paired(self) -> bool: ...
    def snapshot(self) -> Snapshot: ...
    def value(self, unique_id: str) -> Value: ...
    def available(self, device_id: str) -> bool: ...
    def attributes(self, unique_id: str) -> dict[str, Any] | None:
        """Extra state attributes (empty when the entity has none); `None` if unknown."""
    def repair_issues(self) -> list[RepairIssue]:
        """Controller messages as Home Assistant repair issues."""
    async def fix_issue(self, issue_id: str) -> None:
        """Deletes the issue's message on the controller."""
    def device_triggers(self, device_id: str) -> list[DeviceTrigger]: ...
    async def command(self, unique_id: str, command: Command) -> None: ...
    def updates(self) -> UpdateStream: ...
    async def close(self) -> None: ...
    def diagnostics(self) -> dict[str, Any]: ...

@final
class FakeController:
    """An in-memory controller, see `bshb.testing`."""

    def __new__(cls, host: str, installation: dict[str, Any]) -> Self:
        """`installation`: `devices`, `services`, `rooms`, optionally `scenarios`,
        `userdefinedstates`, `information` and `system` (system source path → document)."""
    @property
    def host(self) -> str: ...
    @property
    def paired(self) -> bool: ...
    def remove(self) -> None: ...
    def set_public_information(self, information: dict[str, Any]) -> None: ...
    def set_pairing(self, system_password: str, presses_needed: int) -> None: ...
    def set_reachable(self, reachable: bool) -> None: ...
    def set_paired(self, paired: bool) -> None: ...
    def set_apply_commands(self, apply: bool) -> None: ...
    def push_event(self, event: dict[str, Any]) -> None: ...
    def push_error(self, message: str) -> None: ...
    def resubscribe(self) -> None: ...
    def set_service_state(self, device_id: str, service_id: str, state: dict[str, Any]) -> None: ...
    def requests(self) -> list[dict[str, Any]]: ...
    def clear_requests(self) -> None: ...
    def subscribers(self) -> int: ...
