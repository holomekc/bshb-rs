# Coverage: services → entities

Unique id suffix = `<service>_<role>`. Abbreviations: cfg = entity category config, diag = diagnostic, off = disabled by default, main = named after the device.

## Composite entities
| Service | Role | Platform | Rules |
|---|---|---|---|
| RoomClimateControl | climate | climate (main) | current temp from TemperatureLevel; HVAC modes from ThermostatSupportedControlMode `supportedControlModes` (empty → auto, heat, off; `COOLING` adds cool); summer mode or `roomControlMode OFF` → off, `COOLING` → cool, `operationMode AUTOMATIC` → auto, `MANUAL` → heat; action heating/cooling when `hasDemand`, else idle; presets `none`/`boost` only if `supportsBoostMode`; setpoint 5-30 °C step 0.5 (fixed, not in the schema); every mode except off also clears `summerMode` |
| IntrusionDetectionControl | alarm_control_panel | alarm_control_panel (main) | SurveillanceAlarm `ALARM_ON`/`ALARM_MUTED` → triggered, `PRE_ALARM` → pending; `SYSTEM_ARMED` + `activeProfile` `0` away, `1` home, else custom bypass; arm = `POST /intrusion/actions/arm` `{"@type":"armRequest","profileId":…}`; disarm via `/intrusion/actions/disarm`; no code |
| ShutterControl | cover | cover (main) | class awning (MICROMODULE_AWNING), blind (MICROMODULE_BLINDS), else shutter; `level` 0.0-1.0 ↔ position 0-100; `operationState` OPENING/CLOSING; stop = `operationState STOPPED`; set_position + stop |
| BinarySwitch / PowerSwitch | light | light (main) | only for HUE_LIGHT, LEDVANCE_LIGHT, MICROMODULE_DIMMER, MICROMODULE_LIGHT_ATTACHED, MICROMODULE_LIGHT_CONTROL; anchor BinarySwitch (`on`) else PowerSwitch (`switchState`); MultiLevelSwitch `level` 0-100 ↔ brightness 0-255 (non-zero brightness never writes level 0); HueColorTemperature mired ↔ kelvin (range from `colorTemperatureRange`); HSBColorActuator `rgb` integer; color mode rgb if supported, else color_temp, brightness or onoff |
| Keypad | button | event | event types `<keyName>_<eventType>` (lowercase, all schema combinations); event id = `eventTimestamp` |
| LatestMotion | motion | event | type `motion`, id = `latestMotionDetected` |
| scenario (pseudo) | scenario | button | name = scenario name; `POST /scenarios/{id}/triggers` |
| user-defined state (pseudo) | user_defined_state | switch | `PUT /userdefinedstates/{id}/state` with `true`/`false` |

## Table entities (`SPECS`)
| Service | Role | Platform | Notes |
|---|---|---|---|
| TemperatureLevel | temperature | sensor | °C, measurement |
| HumidityLevel | humidity | sensor | %, measurement |
| ValveTappet | valve_position / valve_status | sensor / enum sensor | %; status diag |
| Thermostat | child_lock | switch | cfg, ON/OFF |
| TemperatureOffset | temperature_offset | number | cfg, `offset`, bounds `minOffset`/`maxOffset`/`stepSize` |
| DisplayConfiguration | display_brightness, display_on_time | number | cfg; `humidity_warning` switch if field present |
| DisplayDirection | display_direction | select | cfg |
| DisplayedTemperatureConfiguration | displayed_temperature | select | cfg |
| SilentMode | silent_mode | switch | cfg, MODE_SILENT/MODE_NORMAL |
| WallThermostatConfiguration | heater_type, valve_type / decalcification_protection | select / switch | cfg; heater types narrowed by `supportedHeaterTypes` |
| TerminalConfiguration | terminal_type / floor_temperature | select / sensor | cfg select narrowed by `supportedTypes`; floor temp if field present |
| RoomClimateControl | summer_mode / ventilation, heat_demand | switch / binary_sensor | summer cfg; window, heat classes |
| ShutterContact | contact | binary_sensor (main) | door for profiles ENTRANCE_DOOR, FRENCH_WINDOW, else window; on = OPEN |
| Bypass | bypass | switch | BYPASS_ACTIVE/INACTIVE |
| VibrationSensor | vibration / vibration_detection / vibration_sensitivity | binary_sensor / switch / select | detection + sensitivity cfg |
| SurveillanceAlarm | alarm_state / smoke | enum sensor / binary_sensor (main, smoke) | smoke only on SMOKE_DETECTION_SYSTEM: on = ALARM_ON, ALARM_MUTED (all detectors incl. Twinguards) |
| IntrusionDetectionControl | mute | button | `POST /intrusion/actions/mute` |
| SmokeDetectionControl | mute | button | PUT `value REQUEST_MUTE_SECONDARY_ALARMS` |
| BatteryLevel | battery | binary_sensor | diag, fault LOW_BATTERY / CRITICALLY_LOW_BATTERY |
| DeviceDefect | defect | binary_sensor | diag, problem, any fault |
| CommunicationQuality | communication_quality | enum sensor | diag, off |
| ChildProtection | child_lock | binary_sensor | diag, read-only |
| Routing | routing | switch | cfg, off, ENABLED/DISABLED |
| PowerSwitch | switch | switch (main) | outlet for PLUG_COMPACT, PLUG_COMPACT_DUAL, PSM, BSM; switch for all non-outlet, non-light models |
| PowerMeter | power, energy / energy_yield / reset_energy | sensor / sensor / button | W, Wh total_increasing; yield if field present; reset cfg off if operation `resetEnergySummation` |
| PowerSwitchProgram | switch_program | select | cfg |
| PowerSwitchConfiguration | state_after_power_outage | select | cfg, narrowed by `supportedStatesAfterPowerOutage` |
| EnergySavingMode | energy_saving_mode | switch | cfg |
| LedBrightnessConfiguration | led_brightness | number | cfg, % |
| AirQualityLevel | temperature, humidity | sensor | only if the device lacks TemperatureLevel / HumidityLevel |
| AirQualityLevel | purity / air_quality, air_quality_description / *_rating | sensor / enum sensors | ppm CO2 |
| SmokeDetectorCheck | smoke_test | enum sensor | diag; no test button (only `access: r` fields) |
| SmokeSensitivity | smoke_sensitivity / pre_alarm | select / switch | cfg |
| TwinguardNightlyPromise | nightly_promise | switch | cfg |
| Alarm | smoke / smoke_alarm_state | binary_sensor (main) / enum sensor | plain smoke detectors (Twinguards lack it); on = PRIMARY_ALARM |
| LatestMotion | motion_detected / last_motion | binary_sensor (main, motion) / sensor | on for 3 min after `latestMotionDetected` (`Recent`) / timestamp |
| MultiLevelSensor | illuminance | sensor | lx |
| OccupancyDetection | occupancy | binary_sensor | |
| LatestTamper | tamper / tamper_protection | binary_sensor / switch | diag / cfg |
| PirSensorConfiguration | motion_sensitivity | select | cfg |
| PetImmunity | pet_immunity | switch | cfg |
| WaterLeakageSensor | leakage / mute | binary_sensor (main, moisture) / button | mute if operation `mute` |
| WaterLeakageSensorCheck | leakage_test / start_leakage_test | enum sensor / button | diag; button if operation `triggerCheck` |
| WaterLeakageSensorTilt | acoustic_signal, push_notifications | switch | cfg |
| PrivacyMode | privacy_mode | binary_sensor | on = ENABLED |
| CameraNotification | camera_notifications | switch | cfg |
| CameraLight | camera_light | switch | ON/OFF |
| PresenceSimulationConfiguration | presence_simulation | switch | `enabled` (writable despite the schema) |
| VentilationDelay | ventilation_delay | sensor | diag |
| OutdoorSirenPowerSupply | battery_level | sensor | diag, % |

## System entities
Controller-level unless noted; each only when its source answers (`src/system/<module>.rs`).
| Feature (module) | Source | Entities |
|---|---|---|
| Firmware (`software`) | `/information` | `update` (install = `startSoftwareUpdate`), restart button (cfg, off) |
| Doors/windows (`doors_windows`) | `/doors-windows/openwindows` | `open_doors`/`open_windows`/`open_others` count sensors (lists in attributes), `any_open` binary sensor |
| Intrusion (`intrusion`) | `/intrusion/states/system`, `/intrusion/profiles` | security gaps sensor + problem binary sensor, `arming_time_remaining`, incidents event, profile names for the alarm panel |
| Smoke/water systems (`alarms`) | `/smoke/states/system`, `/wateralarm` | state sensors, mute buttons |
| Messages (`messages`) | `/messages` | count sensor + event entity; repair issues (native only) |
| Heating (`heating`) | `/schedule/meta`, `/climate/temperaturedropservice`, `/heatsurplus/status` | per room: `next_setpoint`, `next_change`, schedule select, temperature drop switch; `away_mode` switch; heat surplus; temporary temperature = climate command |
| Automations (`automation`) | `/automation/rules`, `/motionlights`, `/airquality/airpurityguardian` | per rule enable switch + trigger button; per device motion light / air purity guardian switch |
| Device triggers (`triggers`) | Keypad / universal switch events | `button_short_press`, `button_long_press` per key |

## Known schema gaps
- Room climate setpoint range/step is not in the schema (fixed 5-30 °C, 0.5).
- Virtual devices (INTRUSION_DETECTION_SYSTEM, SMOKE_DETECTION_SYSTEM, VENTILATION_SERVICE) have no service list in the schema `devices`; coverage tests add them by hand.
- Schema read-only flags can be wrong: presence simulation `enabled` is writable (`WRITABLE_DESPITE_SCHEMA`); SmokeDetectorCheck, ChildProtection, PrivacyMode are writable services with only `access: r` fields.
- Services without `stateType` (BoilerHeating, ChildProtection, DimmerConfiguration, ElectricalFaults, ImpulseSwitch, SwitchConfiguration) can never be written.
- The controller does not report the active light color mode.
