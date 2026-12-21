# 003 – Follow-ups after the system features

Goal: close the loose ends left by plan 002 and get the repository ready to go public.

- [ ] MQTT entity ids of the temperature-drop switches come out doubled (`switch.<room>_<room>_temperaturabsenkung…`) although name and device name are right: find why and fix.
- [ ] Repair issue placeholders show raw `surveillanceEvents` JSON with millisecond timestamps: render readable text.
- [ ] CommunicationQuality reports `UNKNOWN`: map it (or treat as unknown value) instead of an odd state.
- [ ] `include_str!` of files outside the crate (schema, translations) vs `cargo package`: make the crates packageable.
- [ ] Light colour mode: decide how to report it (the controller does not report the active mode).
- [ ] Wheel: version is `0.0.0` and `bshb.testing` ships in the wheel; set the real version, keep testing helpers out.
- [ ] `quality_scale.yaml` for the integration.
- [ ] Pairing retries: review attempts/delay and user feedback.
- [ ] Review the ignores in `deny.toml`.
- [ ] Remove the unused workspace dependency `bshb-model`.
- [ ] Repair flow texts (fix_flow confirm/abort) per issue instead of one generic text.
- [ ] Climate: drop the legacy `current_temperature`/`target_temperature` properties once HA ≥ 2026.12 is required.
- [ ] bshb-ha: let `SystemStates::apply_event` return the changed path so the hub no longer diffs cloned documents.
- [ ] Before going public: recreate the repository (orphaned SHAs) and grep everything for private data.
