"""Covers: shutters, blinds and awnings."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from homeassistant.components.cover import (
    ATTR_POSITION,
    CoverDeviceClass,
    CoverEntity,
    CoverEntityFeature,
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
    """Add the covers."""
    async_add_entities(
        BshbCover(entry, description) for description in entry.runtime_data.entities("cover")
    )


class BshbCover(BshbEntity, CoverEntity):
    """A cover; position 0 is closed, 100 open."""

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        try:
            if description["device_class"]:
                self._attr_device_class = CoverDeviceClass(description["device_class"])
        except ValueError:
            self._attr_device_class = None
        supported = CoverEntityFeature.OPEN | CoverEntityFeature.CLOSE
        features = description["features"]
        if features["kind"] == "cover":
            if features["set_position"]:
                supported |= CoverEntityFeature.SET_POSITION
            if features["stop"]:
                supported |= CoverEntityFeature.STOP
        self._attr_supported_features = supported

    @property
    def current_cover_position(self) -> int | None:
        """Position in percent."""
        value = self._dict().get("position")
        return value if isinstance(value, int) else None

    @property
    def is_closed(self) -> bool | None:
        """Whether the cover is closed."""
        state = self._dict().get("state")
        return None if state is None else state == "closed"

    @property
    def is_opening(self) -> bool:
        """Whether the cover moves up."""
        return bool(self._dict().get("state") == "opening")

    @property
    def is_closing(self) -> bool:
        """Whether the cover moves down."""
        return bool(self._dict().get("state") == "closing")

    async def async_open_cover(self, **kwargs: Any) -> None:
        """Open."""
        await self._async_command({"command": "open_cover"})

    async def async_close_cover(self, **kwargs: Any) -> None:
        """Close."""
        await self._async_command({"command": "close_cover"})

    async def async_stop_cover(self, **kwargs: Any) -> None:
        """Stop."""
        await self._async_command({"command": "stop_cover"})

    async def async_set_cover_position(self, **kwargs: Any) -> None:
        """Move to a position."""
        await self._async_command(
            {"command": "set_cover_position", "value": int(kwargs[ATTR_POSITION])}
        )
