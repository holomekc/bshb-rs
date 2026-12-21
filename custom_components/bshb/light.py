"""Lights: brightness, color temperature and color, as the device supports."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.light import (
    ATTR_BRIGHTNESS,
    ATTR_COLOR_TEMP_KELVIN,
    ATTR_RGB_COLOR,
    ColorMode,
    LightEntity,
)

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
    """Add the lights."""
    async_add_entities(
        BshbLight(entry, description) for description in entry.runtime_data.entities("light")
    )


def _color_mode(value: object) -> ColorMode | None:
    try:
        return ColorMode(value) if isinstance(value, str) else None
    except ValueError:
        return None


class BshbLight(BshbEntity, LightEntity):
    """A light."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        modes: set[ColorMode] = set()
        features = description["features"]
        if features["kind"] == "light":
            modes = {m for m in (_color_mode(m) for m in features["color_modes"]) if m}
            if features["min_color_temp_kelvin"] is not None:
                self._attr_min_color_temp_kelvin = features["min_color_temp_kelvin"]
            if features["max_color_temp_kelvin"] is not None:
                self._attr_max_color_temp_kelvin = features["max_color_temp_kelvin"]
        self._attr_supported_color_modes = modes or {ColorMode.ONOFF}

    @property
    def is_on(self) -> bool | None:
        """On, off or unknown."""
        value = self._dict().get("on")
        return value if isinstance(value, bool) else None

    @property
    def color_mode(self) -> ColorMode | None:
        """The active color mode; the only one if the light has one."""
        supported = self._attr_supported_color_modes or set()
        mode = _color_mode(self._dict().get("color_mode"))
        if mode in supported:
            return mode
        return next(iter(supported)) if len(supported) == 1 else None

    @property
    def brightness(self) -> int | None:
        """Brightness, 0..255."""
        value = self._dict().get("brightness")
        return value if isinstance(value, int) else None

    @property
    def color_temp_kelvin(self) -> int | None:
        """Color temperature."""
        value = self._dict().get("color_temp_kelvin")
        return value if isinstance(value, int) else None

    @property
    def rgb_color(self) -> tuple[int, int, int] | None:
        """Color."""
        value = self._dict().get("rgb")
        if isinstance(value, list) and len(value) == 3:
            return (int(value[0]), int(value[1]), int(value[2]))
        return None

    async def async_turn_on(self, **kwargs: Any) -> None:
        """Turn on, optionally with brightness, color temperature or color."""
        rgb = kwargs.get(ATTR_RGB_COLOR)
        await self._async_command(
            {
                "command": "light_on",
                "value": {
                    "brightness": kwargs.get(ATTR_BRIGHTNESS),
                    "color_temp_kelvin": kwargs.get(ATTR_COLOR_TEMP_KELVIN),
                    "rgb": list(rgb) if rgb is not None else None,
                },
            }
        )

    async def async_turn_off(self, **kwargs: Any) -> None:
        """Turn off."""
        await self._async_command({"command": "turn_off"})
