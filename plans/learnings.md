# Learnings (for flow:cleanup)
- [hass] `SystemSource::live` must mean "the controller pushes an event when it changes": temperature drop and heat surplus send none (live cho), so they are now `live: false`; the hub re-reads non-live sources a command wrote right away (Notify in Shared) -> bshb-ha-mapping (non-live list), bshb-hass
