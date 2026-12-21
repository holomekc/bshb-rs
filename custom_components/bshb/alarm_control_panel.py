"""Alarm control panel: the intrusion detection system."""

from __future__ import annotations

from typing import TYPE_CHECKING

from homeassistant.components.alarm_control_panel import (
    AlarmControlPanelEntity,
    AlarmControlPanelEntityFeature,
    AlarmControlPanelState,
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
    """Add the alarm control panels."""
    async_add_entities(
        BshbAlarm(entry, description)
        for description in entry.runtime_data.entities("alarm_control_panel")
    )


class BshbAlarm(BshbEntity, AlarmControlPanelEntity):
    """The intrusion detection system. Arming needs no code."""

    _attr_code_arm_required = False

    def __init__(self, entry: BshbConfigEntry, description: EntityDescription) -> None:
        """Initialize."""
        super().__init__(entry, description)
        supported = AlarmControlPanelEntityFeature(0)
        features = description["features"]
        if features["kind"] == "alarm_control_panel":
            if features["arm_home"]:
                supported |= AlarmControlPanelEntityFeature.ARM_HOME
            if features["arm_away"]:
                supported |= AlarmControlPanelEntityFeature.ARM_AWAY
            if features["arm_custom_bypass"]:
                supported |= AlarmControlPanelEntityFeature.ARM_CUSTOM_BYPASS
            self._attr_code_arm_required = features["code_arm_required"]
        self._attr_supported_features = supported

    @property
    def alarm_state(self) -> AlarmControlPanelState | None:
        """The state."""
        value = self._value
        try:
            return AlarmControlPanelState(value) if isinstance(value, str) else None
        except ValueError:
            return None

    async def async_alarm_disarm(self, code: str | None = None) -> None:
        """Disarm."""
        await self._async_command({"command": "disarm"})

    async def async_alarm_arm_home(self, code: str | None = None) -> None:
        """Arm with the partial protection profile."""
        await self._async_command({"command": "arm_home"})

    async def async_alarm_arm_away(self, code: str | None = None) -> None:
        """Arm with the full protection profile."""
        await self._async_command({"command": "arm_away"})

    async def async_alarm_arm_custom_bypass(self, code: str | None = None) -> None:
        """Arm with the individual protection profile."""
        await self._async_command({"command": "arm_custom_bypass"})
