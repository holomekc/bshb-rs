"""Bosch Smart Home Controller client for Home Assistant, implemented in Rust."""

from bshb._core import Certificate as Certificate
from bshb._core import Hub as Hub
from bshb._core import Update as Update
from bshb._core import UpdateStream as UpdateStream
from bshb._core import __version__ as __version__
from bshb._core import generate_certificate as generate_certificate
from bshb._core import pair as pair
from bshb._core import public_information as public_information
from bshb._errors import BshbError as BshbError
from bshb._errors import CannotConnect as CannotConnect
from bshb._errors import CommandError as CommandError
from bshb._errors import ControllerError as ControllerError
from bshb._errors import InvalidCertificate as InvalidCertificate
from bshb._errors import NotPaired as NotPaired
from bshb._errors import PairingError as PairingError
from bshb._errors import TlsError as TlsError
from bshb._errors import UsageError as UsageError

__all__ = [
    "BshbError",
    "CannotConnect",
    "Certificate",
    "CommandError",
    "ControllerError",
    "Hub",
    "InvalidCertificate",
    "NotPaired",
    "PairingError",
    "TlsError",
    "Update",
    "UpdateStream",
    "UsageError",
    "generate_certificate",
    "pair",
    "public_information",
]
