"""Constants of the Bosch Smart Home (local) integration."""

from __future__ import annotations

from datetime import timedelta
from typing import Final

from homeassistant.const import Platform

DOMAIN: Final = "bshb"
MANUFACTURER: Final = "Bosch"

# Entry data: the client certificate the controller was paired with, and its key (PEM).
CONF_CERTIFICATE: Final = "certificate"
CONF_PRIVATE_KEY: Final = "private_key"
# Config flow only, never stored.
CONF_SYSTEM_PASSWORD: Final = "system_password"
CONF_CLIENT_NAME: Final = "client_name"
# Option: verify the controller's certificate against the Bosch root CA.
CONF_VERIFY_CERTIFICATE: Final = "verify_certificate"

DEFAULT_CLIENT_NAME: Final = "Home Assistant"
DEFAULT_VERIFY_CERTIFICATE: Final = True

# Requests to the controller; the event feed has its own long-poll timeout.
REQUEST_TIMEOUT: Final = 10.0
# While the controller is unreachable, the library probes it this often (seconds).
PROBE_INTERVAL: Final = 30.0
# Pairing: the user presses the button on the controller within attempts * delay.
PAIRING_ATTEMPTS: Final = 24
PAIRING_DELAY: Final = 5.0

# How long the controller may be offline before a repair issue says so.
OFFLINE_ISSUE_DELAY: Final = timedelta(minutes=30)
# Least delay before reloading an entry whose update stream ended unexpectedly.
RELOAD_DELAY: Final = 60.0

PLATFORMS: Final = [
    Platform.ALARM_CONTROL_PANEL,
    Platform.BINARY_SENSOR,
    Platform.BUTTON,
    Platform.CLIMATE,
    Platform.COVER,
    Platform.EVENT,
    Platform.LIGHT,
    Platform.NUMBER,
    Platform.SELECT,
    Platform.SENSOR,
    Platform.SWITCH,
    Platform.UPDATE,
]

# Entity service of climate entities: hold a temperature for a while, then follow the schedule.
SERVICE_SET_TEMPORARY_TEMPERATURE: Final = "set_temporary_temperature"
ATTR_DURATION: Final = "duration"
ATTR_UNTIL: Final = "until"
