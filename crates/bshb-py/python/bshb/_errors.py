"""Exceptions of bshb. All derive from `BshbError`.

They are defined in Python, so the Rust extension can raise them without holding the GIL:
it hands over the message, and Python builds the exception when it is raised.
"""

__all__ = [
    "BshbError",
    "CannotConnect",
    "CommandError",
    "ControllerError",
    "InvalidCertificate",
    "NotPaired",
    "PairingError",
    "TlsError",
    "UsageError",
]


class BshbError(Exception):
    """Base class of all bshb errors."""


class CannotConnect(BshbError):
    """The controller cannot be reached (connection refused, timeout, network failure)."""


class TlsError(BshbError):
    """The TLS connection failed, e.g. the controller certificate is not trusted."""


class NotPaired(BshbError):
    """The controller does not accept the client certificate: pair (again)."""


class PairingError(BshbError):
    """Pairing failed: wrong system password, or the button was not pressed in time."""


class ControllerError(BshbError):
    """The controller rejected a request or answered unexpectedly."""


class CommandError(BshbError, ValueError):
    """A command the entity does not support or with an invalid value; nothing was sent."""


class InvalidCertificate(BshbError, ValueError):
    """The client certificate or its key cannot be read."""


class UsageError(BshbError, RuntimeError):
    """The API was used in a way it does not support, such as iterating `updates()` twice."""
