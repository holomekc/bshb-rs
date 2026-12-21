"""Climate: room climate controls."""

from __future__ import annotations

from datetime import datetime, timedelta
from typing import TYPE_CHECKING, Any

from homeassistant.components.climate import (
    ATTR_HVAC_MODE,
    ClimateEntity,
    ClimateEntityFeature,
    HVACAction,
    HVACMode,
)
from homeassistant.const import ATTR_TEMPERATURE, UnitOfTemperature
from homeassistant.exceptions import ServiceValidationError
from homeassistant.util import dt as dt_util
from homeassistant.util.unit_conversion import TemperatureConverter

from .const import DOMAIN
from .entity import BshbEntity

if TYPE_CHECKING:
    from bshb.types import EntityDescription, TemporaryTemperature
    from homeassistant.core import HomeAssistant
    from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback

    from .hub import BshbConfigEntry

PARALLEL_UPDATES = 0


async def async_setup_entry(
    hass: HomeAssistant,
    entry: BshbConfigEntry,
    async_add_entities: AddConfigEntryEntitiesCallback,
) -> None:
    """Add the climate entities."""
    async_add_entities(
        BshbClimate(entry, description) for description in entry.runtime_data.entities("climate")
    )


def _enum[T: (HVACMode, HVACAction)](kind: type[T], value: object) -> T | None:
    try:
        return kind(value) if isinstance(value, str) else None
    except ValueError:
        return None


class BshbClimate(BshbEntity, ClimateEntity):
    """A room climate control.

    Home Assistant 2026.12 reads the `native_` temperature names and reports entities that
    provide only the old ones; older versions read only the old ones, which forward here.
    Drop the old names once the integration requires 2026.12.
    """

    _attr_native_temperature_unit = UnitOfTemperature.CELSIUS
    _attr_temperature_unit = UnitOfTemperature.CELSIUS

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        features = description["features"]
        modes: list[HVACMode] = []
        presets: list[str] = []
        if features["kind"] == "climate":
            modes = [m for m in (_enum(HVACMode, m) for m in features["hvac_modes"]) if m]
            presets = list(features["preset_modes"])
            self._attr_min_temp = features["min_temp"]
            self._attr_max_temp = features["max_temp"]
            self._attr_target_temperature_step = features["target_temperature_step"]
        self._attr_hvac_modes = modes or [HVACMode.HEAT]
        supported = ClimateEntityFeature.TARGET_TEMPERATURE
        if presets:
            self._attr_preset_modes = presets
            supported |= ClimateEntityFeature.PRESET_MODE
        if HVACMode.OFF in modes and len(modes) > 1:
            supported |= ClimateEntityFeature.TURN_OFF | ClimateEntityFeature.TURN_ON
        self._attr_supported_features = supported

    def _temperature(self, key: str) -> float | None:
        value = self._dict().get(key)
        return float(value) if isinstance(value, int | float) else None

    @property
    def native_current_temperature(self) -> float | None:
        """Measured room temperature."""
        return self._temperature("current_temperature")

    @property
    def native_target_temperature(self) -> float | None:
        """Set point."""
        return self._temperature("target_temperature")

    @property
    def current_temperature(self) -> float | None:
        """Measured room temperature (Home Assistant before 2026.12)."""
        return self.native_current_temperature

    @property
    def target_temperature(self) -> float | None:
        """Set point (Home Assistant before 2026.12)."""
        return self.native_target_temperature

    @property
    def hvac_mode(self) -> HVACMode | None:
        """Current mode."""
        return _enum(HVACMode, self._dict().get("hvac_mode"))

    @property
    def hvac_action(self) -> HVACAction | None:
        """What the valves do."""
        return _enum(HVACAction, self._dict().get("hvac_action"))

    @property
    def preset_mode(self) -> str | None:
        """Current preset."""
        value = self._dict().get("preset_mode")
        return value if isinstance(value, str) else None

    async def async_set_temperature(self, **kwargs: Any) -> None:
        """Set the set point (and the mode, if given)."""
        if (mode := kwargs.get(ATTR_HVAC_MODE)) is not None:
            await self.async_set_hvac_mode(mode)
        if (temperature := kwargs.get(ATTR_TEMPERATURE)) is not None:
            await self._async_command({"command": "set_temperature", "value": temperature})

    async def async_set_temporary_temperature(
        self,
        temperature: float,
        duration: timedelta | None = None,
        until: datetime | None = None,
    ) -> None:
        """Hold a temperature for a while, then follow the schedule again.

        `temperature` is in the unit of Home Assistant; `until` without zone is in the
        zone of Home Assistant.
        """
        now = dt_util.now()
        if until is None:
            end = now + (duration or timedelta(0))
        else:
            end = until if until.tzinfo else until.replace(tzinfo=dt_util.get_default_time_zone())
        if end <= now:
            raise ServiceValidationError(
                translation_domain=DOMAIN,
                translation_key="end_in_the_past",
                translation_placeholders={"until": dt_util.as_local(end).isoformat()},
            )
        value: TemporaryTemperature = {
            "temperature": TemperatureConverter.convert(
                temperature,
                self.hass.config.units.temperature_unit,
                UnitOfTemperature.CELSIUS,
            ),
            "until": dt_util.as_local(end).replace(microsecond=0).isoformat(),
        }
        await self._async_command({"command": "set_temporary_temperature", "value": value})

    async def async_set_hvac_mode(self, hvac_mode: HVACMode) -> None:
        """Set the mode."""
        await self._async_command({"command": "set_hvac_mode", "value": str(hvac_mode)})

    async def async_set_preset_mode(self, preset_mode: str) -> None:
        """Set the preset."""
        await self._async_command({"command": "set_preset_mode", "value": preset_mode})

    async def async_turn_on(self) -> None:
        """Back to heating: automatic if supported."""
        mode = next(
            (m for m in (HVACMode.AUTO, HVACMode.HEAT) if m in self._attr_hvac_modes),
            HVACMode.HEAT,
        )
        await self.async_set_hvac_mode(mode)

    async def async_turn_off(self) -> None:
        """Off."""
        await self.async_set_hvac_mode(HVACMode.OFF)
