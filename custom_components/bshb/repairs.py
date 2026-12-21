"""Repair flows: fixing a controller message issue deletes the message on the controller."""

from __future__ import annotations

from typing import TYPE_CHECKING

import bshb
from homeassistant.components.repairs import RepairsFlow
from homeassistant.config_entries import ConfigEntryState
import probatio as vol

from .const import DOMAIN

if TYPE_CHECKING:
    from homeassistant.components.repairs import RepairsFlowResult
    from homeassistant.core import HomeAssistant

    from .hub import BshbConfigEntry


async def async_create_fix_flow(
    hass: HomeAssistant, issue_id: str, data: dict[str, str | int | float | None] | None
) -> RepairsFlow:
    """The flow of a fixable issue (only controller messages are fixable)."""
    return MessageRepairFlow()


class MessageRepairFlow(RepairsFlow):
    """Confirm, then delete the message; the issue goes with it."""

    async def async_step_init(self, user_input: dict[str, str] | None = None) -> RepairsFlowResult:
        """Start with the confirmation."""
        return await self.async_step_confirm()

    async def async_step_confirm(
        self, user_input: dict[str, str] | None = None
    ) -> RepairsFlowResult:
        """Ask, then delete the message on the controller."""
        if user_input is None:
            return self.async_show_form(step_id="confirm", data_schema=vol.Schema({}))
        data = self.data or {}
        entry: BshbConfigEntry | None = self.hass.config_entries.async_get_entry(
            str(data.get("entry_id"))
        )
        if entry is None or entry.domain != DOMAIN or entry.state is not ConfigEntryState.LOADED:
            return self.async_abort(reason="fix_failed")
        try:
            await entry.runtime_data.hub.async_fix_issue(str(data.get("message_id")))
        except bshb.BshbError:
            return self.async_abort(reason="fix_failed")
        return self.async_create_entry(data={})
