"""Climate: room climate controls."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.climate import (
    ATTR_HVAC_MODE,
    ClimateEntity,
    ClimateEntityFeature,
    HVACAction,
    HVACMode,
)
from homeassistant.const import ATTR_TEMPERATURE, UnitOfTemperature

from .entity import BshbEntity

if TYPE_CHECKING:
    from bshb.types import EntityDescription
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
    """A room climate control."""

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

    @property
    def current_temperature(self) -> float | None:
        """Measured room temperature."""
        value = self._dict().get("current_temperature")
        return float(value) if isinstance(value, int | float) else None

    @property
    def target_temperature(self) -> float | None:
        """Set point."""
        value = self._dict().get("target_temperature")
        return float(value) if isinstance(value, int | float) else None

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
