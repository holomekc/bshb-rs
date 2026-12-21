//! Commands produce the expected SHC requests.

use bshb_ha::{
    Command, CommandError, EntityDescription, HaCommand, HvacMode, LightOn, Method, entities,
    scenario_entities, user_defined_state_entities,
};
use serde_json::{Value, json};

fn device(id: &str, model: &str, services: &[&str]) -> Value {
    json!({"id": id, "deviceModel": model, "profile": "GENERIC", "deviceServiceIds": services})
}

#[expect(clippy::expect_used, reason = "test helper")]
fn entity(device: &Value, services: &[Value], role: &str) -> EntityDescription {
    entities(device, services)
        .into_iter()
        .find(|e| e.role == role)
        .expect("entity with role")
}

fn put(device_id: &str, service_id: &str, patch: Value) -> Command {
    Command::PutState {
        device_id: device_id.into(),
        service_id: service_id.into(),
        patch,
    }
}

const D: &str = "hdm:ZigBee:0000000000000001";

#[test]
fn switches_write_their_enum_or_flag() {
    let plug = device(D, "PLUG_COMPACT", &["PowerSwitch", "EnergySavingMode"]);
    let switch = entity(&plug, &[], "switch");
    assert_eq!(
        bshb_ha::command(&switch, &HaCommand::TurnOn),
        Ok(vec![put(
            D,
            "PowerSwitch",
            json!({"@type": "powerSwitchState", "switchState": "ON"})
        )])
    );
    assert_eq!(
        bshb_ha::command(&switch, &HaCommand::TurnOff),
        Ok(vec![put(
            D,
            "PowerSwitch",
            json!({"@type": "powerSwitchState", "switchState": "OFF"})
        )])
    );
    let saving = entity(&plug, &[], "energy_saving_mode");
    assert_eq!(
        bshb_ha::command(&saving, &HaCommand::TurnOn),
        Ok(vec![put(
            D,
            "EnergySavingMode",
            json!({"@type": "energySavingModeState", "energySavingModeEnabled": true})
        )])
    );
    let trv = device(D, "TRV_GEN2", &["Thermostat"]);
    assert_eq!(
        bshb_ha::command(&entity(&trv, &[], "child_lock"), &HaCommand::TurnOn),
        Ok(vec![put(
            D,
            "Thermostat",
            json!({"@type": "childLockState", "childLock": "ON"})
        )])
    );
}

#[test]
fn numbers_respect_range_and_integer_fields() {
    let trv = device(
        D,
        "TRV_GEN2",
        &["TemperatureOffset", "DisplayConfiguration"],
    );
    let services = vec![
        json!({"id": "TemperatureOffset", "deviceId": D, "state": {"offset": 0.0, "minOffset": -3.0, "maxOffset": 3.0, "stepSize": 0.5}}),
        json!({"id": "DisplayConfiguration", "deviceId": D, "state": {"displayBrightness": 70}}),
    ];
    let offset = entity(&trv, &services, "temperature_offset");
    assert_eq!(
        bshb_ha::command(&offset, &HaCommand::SetValue(1.5)),
        Ok(vec![put(
            D,
            "TemperatureOffset",
            json!({"@type": "temperatureOffsetState", "offset": 1.5})
        )])
    );
    assert_eq!(
        bshb_ha::command(&offset, &HaCommand::SetValue(4.0)),
        Err(CommandError::OutOfRange {
            value: 4.0,
            min: -3.0,
            max: 3.0
        })
    );
    assert!(bshb_ha::command(&offset, &HaCommand::SetValue(f64::NAN)).is_err());
    let brightness = entity(&trv, &services, "display_brightness");
    assert_eq!(
        bshb_ha::command(&brightness, &HaCommand::SetValue(50.0)),
        Ok(vec![put(
            D,
            "DisplayConfiguration",
            json!({"@type": "displayConfigurationState", "displayBrightness": 50})
        )])
    );
}

#[test]
fn selects_map_option_keys_to_schema_values() {
    let trv = device(D, "TRV_GEN2", &["DisplayedTemperatureConfiguration"]);
    let select = entity(&trv, &[], "displayed_temperature");
    assert_eq!(select.options, ["measured", "setpoint"]);
    assert_eq!(
        bshb_ha::command(&select, &HaCommand::SelectOption("setpoint".into())),
        Ok(vec![put(
            D,
            "DisplayedTemperatureConfiguration",
            json!({"@type": "displayedTemperatureConfigurationState", "displayedTemperature": "SETPOINT"})
        )])
    );
    assert_eq!(
        bshb_ha::command(&select, &HaCommand::SelectOption("SETPOINT".into())),
        Err(CommandError::InvalidOption("SETPOINT".into()))
    );
}

#[test]
fn supported_values_narrow_select_options() {
    let plug = device(D, "PLUG_COMPACT", &["PowerSwitchConfiguration"]);
    let services = vec![json!({"id": "PowerSwitchConfiguration", "deviceId": D,
        "state": {"supportedStatesAfterPowerOutage": ["ON", "OFF"]}})];
    let select = entity(&plug, &services, "state_after_power_outage");
    assert_eq!(select.options, ["off", "on"]);
    assert_eq!(
        bshb_ha::command(&select, &HaCommand::SelectOption("last_state".into())),
        Err(CommandError::InvalidOption("last_state".into()))
    );
}

#[test]
fn buttons() {
    let plug = device(D, "PLUG_COMPACT", &["PowerMeter"]);
    let services =
        vec![json!({"id": "PowerMeter", "deviceId": D, "operations": ["resetEnergySummation"]})];
    let reset = entity(&plug, &services, "reset_energy");
    assert_eq!(
        bshb_ha::command(&reset, &HaCommand::Press),
        Ok(vec![Command::Operation {
            device_id: D.into(),
            service_id: "PowerMeter".into(),
            operation: "resetEnergySummation".into(),
            body: Some(json!([])),
        }])
    );
    // without the operation there is no button
    assert!(
        entities(&plug, &[])
            .iter()
            .all(|e| e.role != "reset_energy")
    );

    let smoke = device(
        "smokeDetectionSystem",
        "SMOKE_DETECTION_SYSTEM",
        &["SmokeDetectionControl"],
    );
    assert_eq!(
        bshb_ha::command(&entity(&smoke, &[], "mute"), &HaCommand::Press),
        Ok(vec![put(
            "smokeDetectionSystem",
            "SmokeDetectionControl",
            json!({"@type": "smokeDetectionControlState", "value": "REQUEST_MUTE_SECONDARY_ALARMS"})
        )])
    );
    let ids = device(
        "intrusionDetectionSystem",
        "INTRUSION_DETECTION_SYSTEM",
        &["IntrusionDetectionControl"],
    );
    assert_eq!(
        bshb_ha::command(&entity(&ids, &[], "mute"), &HaCommand::Press),
        Ok(vec![Command::Rest {
            method: Method::Post,
            path: "/intrusion/actions/mute".into(),
            body: None,
        }])
    );
}

#[test]
fn read_only_entities_reject_commands() {
    let trv = device(D, "TRV_GEN2", &["TemperatureLevel"]);
    let temperature = entity(&trv, &[], "temperature");
    assert!(matches!(
        bshb_ha::command(&temperature, &HaCommand::TurnOn),
        Err(CommandError::Unsupported { .. })
    ));
    // a forged description cannot write a read-only field
    let mut forged = temperature;
    forged.service_id = "ValveTappet".into();
    forged.role = "child_lock".into();
    assert!(bshb_ha::command(&forged, &HaCommand::TurnOn).is_err());
}

#[test]
fn climate_commands() {
    let rcc = device(
        "roomClimateControl_hz_1",
        "ROOM_CLIMATE_CONTROL",
        &[
            "RoomClimateControl",
            "TemperatureLevel",
            "ThermostatSupportedControlMode",
        ],
    );
    let services = vec![
        json!({"id": "RoomClimateControl", "deviceId": "roomClimateControl_hz_1", "state": {"supportsBoostMode": true}}),
        json!({"id": "ThermostatSupportedControlMode", "deviceId": "roomClimateControl_hz_1", "state": {"supportedControlModes": ["OFF", "HEATING"]}}),
    ];
    let climate = entity(&rcc, &services, "climate");
    let rcc_put = |patch: Value| {
        Ok(vec![put(
            "roomClimateControl_hz_1",
            "RoomClimateControl",
            patch,
        )])
    };
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetTemperature(21.5)),
        rcc_put(json!({"@type": "climateControlState", "setpointTemperature": 21.5}))
    );
    assert!(matches!(
        bshb_ha::command(&climate, &HaCommand::SetTemperature(31.0)),
        Err(CommandError::OutOfRange { .. })
    ));
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetHvacMode(HvacMode::Auto)),
        rcc_put(
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING", "operationMode": "AUTOMATIC"})
        )
    );
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetHvacMode(HvacMode::Heat)),
        rcc_put(
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING", "operationMode": "MANUAL"})
        )
    );
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetHvacMode(HvacMode::Off)),
        rcc_put(json!({"@type": "climateControlState", "roomControlMode": "OFF"}))
    );
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::TurnOff),
        rcc_put(json!({"@type": "climateControlState", "roomControlMode": "OFF"}))
    );
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::TurnOn),
        rcc_put(
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING"})
        )
    );
    // cooling is not supported by this room
    assert!(matches!(
        bshb_ha::command(&climate, &HaCommand::SetHvacMode(HvacMode::Cool)),
        Err(CommandError::InvalidOption(_))
    ));
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetPresetMode("boost".into())),
        rcc_put(json!({"@type": "climateControlState", "boostMode": true}))
    );
    assert_eq!(
        bshb_ha::command(&climate, &HaCommand::SetPresetMode("none".into())),
        rcc_put(json!({"@type": "climateControlState", "boostMode": false}))
    );
    assert!(bshb_ha::command(&climate, &HaCommand::SetPresetMode("eco".into())).is_err());
    assert!(bshb_ha::command(&climate, &HaCommand::Press).is_err());
}

#[test]
fn alarm_panel_commands() {
    let ids = device(
        "intrusionDetectionSystem",
        "INTRUSION_DETECTION_SYSTEM",
        &["SurveillanceAlarm", "IntrusionDetectionControl"],
    );
    let panel = entity(&ids, &[], "alarm_control_panel");
    let arm = |profile: &str| {
        Ok(vec![Command::Rest {
            method: Method::Post,
            path: "/intrusion/actions/arm".into(),
            body: Some(json!({"@type": "armRequest", "profileId": profile})),
        }])
    };
    assert_eq!(bshb_ha::command(&panel, &HaCommand::ArmAway), arm("0"));
    assert_eq!(bshb_ha::command(&panel, &HaCommand::ArmHome), arm("1"));
    assert_eq!(
        bshb_ha::command(&panel, &HaCommand::ArmCustomBypass),
        arm("2")
    );
    assert_eq!(
        bshb_ha::command(&panel, &HaCommand::Disarm),
        Ok(vec![Command::Rest {
            method: Method::Post,
            path: "/intrusion/actions/disarm".into(),
            body: None,
        }])
    );
    assert!(bshb_ha::command(&panel, &HaCommand::TurnOn).is_err());
}

#[test]
fn cover_commands() {
    let shutter = device(D, "MICROMODULE_SHUTTER", &["ShutterControl"]);
    let cover = entity(&shutter, &[], "cover");
    assert_eq!(cover.device_class.as_deref(), Some("shutter"));
    let level = |l: f64| {
        Ok(vec![put(
            D,
            "ShutterControl",
            json!({"@type": "shutterControlState", "level": l}),
        )])
    };
    assert_eq!(bshb_ha::command(&cover, &HaCommand::OpenCover), level(1.0));
    assert_eq!(bshb_ha::command(&cover, &HaCommand::CloseCover), level(0.0));
    assert_eq!(
        bshb_ha::command(&cover, &HaCommand::SetCoverPosition(25)),
        level(0.25)
    );
    assert_eq!(
        bshb_ha::command(&cover, &HaCommand::StopCover),
        Ok(vec![put(
            D,
            "ShutterControl",
            json!({"@type": "shutterControlState", "operationState": "STOPPED"})
        )])
    );
    assert!(bshb_ha::command(&cover, &HaCommand::SetCoverPosition(101)).is_err());
}

#[test]
fn light_commands() {
    let hue = device(
        D,
        "HUE_LIGHT",
        &[
            "BinarySwitch",
            "MultiLevelSwitch",
            "HueColorTemperature",
            "HSBColorActuator",
        ],
    );
    let light = entity(&hue, &[], "light");
    assert_eq!(light.service_id, "BinarySwitch");
    let on = put(
        D,
        "BinarySwitch",
        json!({"@type": "binarySwitchState", "on": true}),
    );
    let off = put(
        D,
        "BinarySwitch",
        json!({"@type": "binarySwitchState", "on": false}),
    );
    assert_eq!(
        bshb_ha::command(&light, &HaCommand::TurnOn),
        Ok(vec![on.clone()])
    );
    assert_eq!(
        bshb_ha::command(&light, &HaCommand::TurnOff),
        Ok(vec![off.clone()])
    );
    let cmd = HaCommand::LightOn(LightOn {
        brightness: Some(128),
        color_temp_kelvin: Some(2000),
        rgb: Some([255, 0, 16]),
    });
    assert_eq!(
        bshb_ha::command(&light, &cmd),
        Ok(vec![
            on,
            put(
                D,
                "MultiLevelSwitch",
                json!({"@type": "multiLevelSwitchState", "level": 50})
            ),
            put(
                D,
                "HueColorTemperature",
                json!({"@type": "colorTemperatureState", "colorTemperature": 500})
            ),
            put(
                D,
                "HSBColorActuator",
                json!({"@type": "colorState", "rgb": 0x00FF_0010})
            ),
        ])
    );
    let zero = HaCommand::LightOn(LightOn {
        brightness: Some(0),
        ..LightOn::default()
    });
    assert_eq!(bshb_ha::command(&light, &zero), Ok(vec![off]));

    // light micromodule switched by PowerSwitch, no dimming
    let module = device(D, "MICROMODULE_LIGHT_ATTACHED", &["PowerSwitch"]);
    let light = entity(&module, &[], "light");
    let cmd = HaCommand::LightOn(LightOn {
        brightness: Some(10),
        ..LightOn::default()
    });
    assert_eq!(
        bshb_ha::command(&light, &cmd),
        Ok(vec![put(
            D,
            "PowerSwitch",
            json!({"@type": "powerSwitchState", "switchState": "ON"})
        )])
    );
    assert!(
        entities(&module, &[])
            .iter()
            .all(|e| e.platform != bshb_ha::Platform::Switch)
    );
}

#[test]
fn scenarios_and_user_defined_states() {
    let controller = "00-00-00-00-00-01";
    let scenarios = vec![
        json!({"@type": "scenario", "id": "a/b", "name": "Movie"}),
        json!({"name": "no id"}),
    ];
    let buttons = scenario_entities(controller, &scenarios);
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0].unique_id, "00-00-00-00-00-01_scenario_a/b");
    assert_eq!(buttons[0].name.as_deref(), Some("Movie"));
    assert_eq!(
        bshb_ha::command(&buttons[0], &HaCommand::Press),
        Ok(vec![Command::Rest {
            method: Method::Post,
            path: "/scenarios/a%2Fb/triggers".into(),
            body: None,
        }])
    );
    let states = vec![
        json!({"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": true}),
        json!({"@type": "userDefinedState", "id": "u2", "name": "Old", "state": false, "deleted": true}),
    ];
    let switches = user_defined_state_entities(controller, &states);
    assert_eq!(switches.len(), 1);
    assert_eq!(
        bshb_ha::command(&switches[0], &HaCommand::TurnOff),
        Ok(vec![Command::Rest {
            method: Method::Put,
            path: "/userdefinedstates/u1/state".into(),
            body: Some(json!(false)),
        }])
    );
    assert!(bshb_ha::command(&switches[0], &HaCommand::Press).is_err());
}

#[test]
fn climate_modes_leave_summer_mode() {
    let rcc = device("rcc", "ROOM_CLIMATE_CONTROL", &["RoomClimateControl"]);
    let climate = entity(&rcc, &[], "climate");
    for (cmd, patch) in [
        (
            HaCommand::SetHvacMode(HvacMode::Heat),
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING", "operationMode": "MANUAL"}),
        ),
        (
            HaCommand::SetHvacMode(HvacMode::Auto),
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING", "operationMode": "AUTOMATIC"}),
        ),
        (
            HaCommand::TurnOn,
            json!({"@type": "climateControlState", "summerMode": false, "roomControlMode": "HEATING"}),
        ),
    ] {
        assert_eq!(
            bshb_ha::command(&climate, &cmd),
            Ok(vec![put("rcc", "RoomClimateControl", patch)])
        );
    }
}

#[test]
fn lowest_brightness_keeps_the_light_on() {
    let hue = device(D, "HUE_LIGHT", &["BinarySwitch", "MultiLevelSwitch"]);
    let light = entity(&hue, &[], "light");
    let cmd = HaCommand::LightOn(LightOn {
        brightness: Some(1),
        ..LightOn::default()
    });
    assert_eq!(
        bshb_ha::command(&light, &cmd),
        Ok(vec![
            put(
                D,
                "BinarySwitch",
                json!({"@type": "binarySwitchState", "on": true})
            ),
            put(
                D,
                "MultiLevelSwitch",
                json!({"@type": "multiLevelSwitchState", "level": 1})
            ),
        ])
    );
}
