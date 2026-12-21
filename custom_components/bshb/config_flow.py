"""Config flow: controller address, pairing or an existing client certificate, options."""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, Any

import bshb
from homeassistant.config_entries import (
    ConfigFlow,
    ConfigFlowResult,
    OptionsFlowWithReload,
)
from homeassistant.const import CONF_HOST
from homeassistant.core import callback
from homeassistant.helpers.device_registry import format_mac
from homeassistant.helpers.selector import (
    BooleanSelector,
    TextSelector,
    TextSelectorConfig,
    TextSelectorType,
)
import probatio as vol

from . import async_connect
from .const import (
    CONF_CERTIFICATE,
    CONF_CLIENT_NAME,
    CONF_PRIVATE_KEY,
    CONF_SYSTEM_PASSWORD,
    CONF_VERIFY_CERTIFICATE,
    DEFAULT_CLIENT_NAME,
    DEFAULT_VERIFY_CERTIFICATE,
    DOMAIN,
    PAIRING_ATTEMPTS,
    PAIRING_DELAY,
    REQUEST_TIMEOUT,
)

# Controllers announce themselves as HTTP service with this name.
_ZEROCONF_NAME_PREFIX = "bosch shc"

if TYPE_CHECKING:
    import asyncio
    from collections.abc import Mapping

    from homeassistant.helpers.service_info.zeroconf import ZeroconfServiceInfo

    from .hub import BshbConfigEntry

_LOGGER = logging.getLogger(__name__)

_PASSWORD = TextSelector(TextSelectorConfig(type=TextSelectorType.PASSWORD))
_MULTILINE = TextSelector(TextSelectorConfig(multiline=True))

_USER_SCHEMA = vol.Schema(
    {
        vol.Required(CONF_HOST): str,
        vol.Required(CONF_VERIFY_CERTIFICATE, default=DEFAULT_VERIFY_CERTIFICATE): (
            BooleanSelector()
        ),
    }
)
_PAIR_SCHEMA = vol.Schema(
    {
        vol.Required(CONF_SYSTEM_PASSWORD): _PASSWORD,
        vol.Required(CONF_CLIENT_NAME, default=DEFAULT_CLIENT_NAME): str,
    }
)
_CERTIFICATE_SCHEMA = vol.Schema(
    {
        vol.Required(CONF_CERTIFICATE): _MULTILINE,
        vol.Required(CONF_PRIVATE_KEY): _MULTILINE,
    }
)
_RECONFIGURE_SCHEMA = vol.Schema({vol.Required(CONF_HOST): str})


async def _async_information(host: str, verify: bool) -> tuple[dict[str, Any] | None, str | None]:
    """The controller's public information, or the error key."""
    try:
        info = await bshb.public_information(
            host, verify_certificate=verify, timeout=REQUEST_TIMEOUT
        )
    except bshb.TlsError:
        return None, "tls_error"
    except bshb.BshbError:
        return None, "cannot_connect"
    except Exception:
        _LOGGER.exception("Unexpected error while reading the controller's information")
        return None, "unknown"
    if not isinstance(info.get("macAddress"), str):
        return None, "not_a_controller"
    return info, None


async def _async_validate(host: str, certificate: bshb.Certificate, verify: bool) -> str | None:
    """Connect once with the certificate; the error key if that fails."""
    try:
        hub = await async_connect(host, certificate, verify)
    except bshb.NotPaired:
        return "certificate_not_accepted"
    except bshb.TlsError:
        return "tls_error"
    except bshb.BshbError:
        return "cannot_connect"
    except Exception:
        _LOGGER.exception("Unexpected error while connecting to the controller")
        return "unknown"
    await hub.close()
    return None


class BshbConfigFlow(ConfigFlow, domain=DOMAIN):
    """Set up a Bosch Smart Home Controller."""

    VERSION = 1
    MINOR_VERSION = 1

    def __init__(self) -> None:
        """Initialize."""
        self._host = ""
        self._verify = DEFAULT_VERIFY_CERTIFICATE
        self._title = "Bosch Smart Home Controller"
        self._certificate: bshb.Certificate | None = None
        self._system_password = ""
        self._client_name = DEFAULT_CLIENT_NAME
        self._pairing: asyncio.Task[None] | None = None
        self._pairing_error: str | None = None

    @staticmethod
    @callback
    def async_get_options_flow(config_entry: BshbConfigEntry) -> BshbOptionsFlow:
        """Options of an entry."""
        return BshbOptionsFlow()

    async def async_step_user(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Ask for the controller's address and identify it."""
        errors: dict[str, str] = {}
        if user_input is not None:
            host = user_input[CONF_HOST].strip()
            verify = bool(user_input[CONF_VERIFY_CERTIFICATE])
            info, error = await _async_information(host, verify)
            if info is None:
                errors["base"] = error or "unknown"
            else:
                await self.async_set_unique_id(format_mac(info["macAddress"]))
                self._abort_if_unique_id_configured(updates={CONF_HOST: host})
                self._host, self._verify = host, verify
                return await self.async_step_credentials()
        return self.async_show_form(
            step_id="user",
            data_schema=self.add_suggested_values_to_schema(_USER_SCHEMA, user_input or {}),
            errors=errors,
        )

    async def async_step_zeroconf(self, discovery_info: ZeroconfServiceInfo) -> ConfigFlowResult:
        """A controller announced itself: identify it, then ask as for a manual setup."""
        if not discovery_info.name.lower().startswith(_ZEROCONF_NAME_PREFIX):
            return self.async_abort(reason="not_a_controller")
        host = discovery_info.host
        info, error = await _async_information(host, DEFAULT_VERIFY_CERTIFICATE)
        if info is None:
            return self.async_abort(reason=error or "unknown")
        await self.async_set_unique_id(format_mac(info["macAddress"]))
        self._abort_if_unique_id_configured(updates={CONF_HOST: host})
        self.context["title_placeholders"] = {"host": host}
        return self.async_show_form(
            step_id="user",
            data_schema=self.add_suggested_values_to_schema(_USER_SCHEMA, {CONF_HOST: host}),
        )

    async def async_step_credentials(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Pair a new client certificate or use an existing one."""
        return self.async_show_menu(step_id="credentials", menu_options=["pair", "certificate"])

    async def async_step_pair(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Ask for the system password, then wait for the button."""
        errors: dict[str, str] = {}
        if self._pairing_error is not None:
            errors["base"], self._pairing_error = self._pairing_error, None
        if user_input is not None:
            self._system_password = user_input[CONF_SYSTEM_PASSWORD]
            self._client_name = user_input[CONF_CLIENT_NAME].strip() or DEFAULT_CLIENT_NAME
            return await self.async_step_pair_wait()
        return self.async_show_form(
            step_id="pair",
            data_schema=self.add_suggested_values_to_schema(
                _PAIR_SCHEMA, {CONF_CLIENT_NAME: self._client_name}
            ),
            errors=errors,
            description_placeholders={"host": self._host},
        )

    async def async_step_pair_wait(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Pair while the user presses the button on the controller."""
        if self._pairing is None:
            self._pairing = self.hass.async_create_task(self._async_pair())
        if not self._pairing.done():
            return self.async_show_progress(
                step_id="pair_wait",
                progress_action="press_button",
                progress_task=self._pairing,
                description_placeholders={"host": self._host},
            )
        task, self._pairing = self._pairing, None
        self._system_password = ""
        try:
            task.result()
        except bshb.PairingError:
            self._pairing_error = "pairing_failed"
            return self.async_show_progress_done(next_step_id="pair")
        except bshb.TlsError:
            self._pairing_error = "tls_error"
            return self.async_show_progress_done(next_step_id="pair")
        except bshb.BshbError:
            self._pairing_error = "cannot_connect"
            return self.async_show_progress_done(next_step_id="pair")
        except Exception:
            _LOGGER.exception("Unexpected error while pairing")
            self._pairing_error = "unknown"
            return self.async_show_progress_done(next_step_id="pair")
        return self.async_show_progress_done(next_step_id="finish")

    async def _async_pair(self) -> None:
        self._certificate = await bshb.generate_certificate()
        await bshb.pair(
            self._host,
            self._certificate,
            self._system_password,
            name=self._client_name,
            attempts=PAIRING_ATTEMPTS,
            delay=PAIRING_DELAY,
            verify_certificate=self._verify,
            timeout=REQUEST_TIMEOUT,
        )

    async def async_step_finish(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Check the paired certificate and create (or update) the entry."""
        if self._certificate is None:
            return self.async_abort(reason="unknown")
        error = await _async_validate(self._host, self._certificate, self._verify)
        if error is not None:
            self._pairing_error = error
            return await self.async_step_pair()
        return self._async_finish(self._certificate)

    async def async_step_certificate(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Use a client certificate the controller already knows."""
        errors: dict[str, str] = {}
        if user_input is not None:
            try:
                certificate = bshb.Certificate(
                    user_input[CONF_CERTIFICATE].strip(), user_input[CONF_PRIVATE_KEY].strip()
                )
            except bshb.InvalidCertificate:
                errors["base"] = "invalid_certificate"
            except Exception:
                _LOGGER.exception("Unexpected error while reading the certificate")
                errors["base"] = "invalid_certificate"
            else:
                error = await _async_validate(self._host, certificate, self._verify)
                if error is None:
                    return self._async_finish(certificate)
                errors["base"] = error
        return self.async_show_form(
            step_id="certificate",
            data_schema=_CERTIFICATE_SCHEMA,
            errors=errors,
            description_placeholders={"host": self._host},
        )

    @callback
    def _async_finish(self, certificate: bshb.Certificate) -> ConfigFlowResult:
        data = {
            CONF_CERTIFICATE: certificate.certificate_pem,
            CONF_PRIVATE_KEY: certificate.private_key_pem,
        }
        if self.source == "reauth":
            return self.async_update_reload_and_abort(self._get_reauth_entry(), data_updates=data)
        return self.async_create_entry(
            title=self._title,
            data={CONF_HOST: self._host, **data},
            options={CONF_VERIFY_CERTIFICATE: self._verify},
        )

    async def async_step_reauth(self, entry_data: Mapping[str, Any]) -> ConfigFlowResult:
        """The controller no longer accepts the client certificate."""
        entry = self._get_reauth_entry()
        self._host = entry.data[CONF_HOST]
        self._verify = entry.options.get(CONF_VERIFY_CERTIFICATE, DEFAULT_VERIFY_CERTIFICATE)
        # Another controller at the old address must not take over the entry. If none
        # answers, pairing fails later anyway.
        info, _ = await _async_information(self._host, self._verify)
        if info is not None and format_mac(info["macAddress"]) != entry.unique_id:
            return self.async_abort(reason="wrong_controller")
        return await self.async_step_reauth_confirm()

    async def async_step_reauth_confirm(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Pair again or enter another certificate."""
        return self.async_show_menu(
            step_id="reauth_confirm",
            menu_options=["pair", "certificate"],
            description_placeholders={"host": self._host},
        )

    async def async_step_reconfigure(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Change the controller's address; it must be the same controller."""
        entry = self._get_reconfigure_entry()
        verify = entry.options.get(CONF_VERIFY_CERTIFICATE, DEFAULT_VERIFY_CERTIFICATE)
        errors: dict[str, str] = {}
        if user_input is not None:
            host = user_input[CONF_HOST].strip()
            info, error = await _async_information(host, verify)
            if info is None:
                errors["base"] = error or "unknown"
            else:
                await self.async_set_unique_id(format_mac(info["macAddress"]))
                self._abort_if_unique_id_mismatch(reason="wrong_controller")
                return self.async_update_reload_and_abort(entry, data_updates={CONF_HOST: host})
        return self.async_show_form(
            step_id="reconfigure",
            data_schema=self.add_suggested_values_to_schema(
                _RECONFIGURE_SCHEMA, user_input or {CONF_HOST: entry.data[CONF_HOST]}
            ),
            errors=errors,
        )


class BshbOptionsFlow(OptionsFlowWithReload):
    """Options; the entry reloads when they change."""

    async def async_step_init(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Certificate verification."""
        if user_input is not None:
            return self.async_create_entry(data=user_input)
        schema = vol.Schema(
            {
                vol.Required(
                    CONF_VERIFY_CERTIFICATE,
                    default=self.config_entry.options.get(
                        CONF_VERIFY_CERTIFICATE, DEFAULT_VERIFY_CERTIFICATE
                    ),
                ): BooleanSelector()
            }
        )
        return self.async_show_form(step_id="init", data_schema=schema)
