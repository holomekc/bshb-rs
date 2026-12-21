//! Light values carry the color mode Home Assistant needs.

use bshb_ha::{ColorMode, HaValue, LightValue, ServiceStates, entities, value};
use serde_json::{Value, json};

const D: &str = "hdm:HUE:light-1";

fn light_value(services: &[&str], documents: &[Value]) -> Option<HaValue> {
    let device = json!({"id": D, "deviceModel": "HUE_LIGHT", "deviceServiceIds": services});
    let light = entities(&device, documents)
        .into_iter()
        .find(|e| e.role == "light")?;
    Some(value(&light, &ServiceStates::for_device(D, documents)))
}

fn doc(id: &str, state: &Value) -> Value {
    json!({"id": id, "deviceId": D, "state": state})
}

#[test]
fn color_light_reports_rgb_mode() {
    let documents = [
        doc("BinarySwitch", &json!({"on": true})),
        doc("MultiLevelSwitch", &json!({"level": 100})),
        doc("HueColorTemperature", &json!({"colorTemperature": 250})),
        doc("HSBColorActuator", &json!({"rgb": 0x00FF_0000})),
    ];
    let services = [
        "BinarySwitch",
        "MultiLevelSwitch",
        "HueColorTemperature",
        "HSBColorActuator",
    ];
    assert_eq!(
        light_value(&services, &documents),
        Some(HaValue::Light(LightValue {
            on: Some(true),
            brightness: Some(255),
            color_mode: Some(ColorMode::Rgb),
            color_temp_kelvin: Some(4000),
            rgb: Some([255, 0, 0]),
        }))
    );
}

#[test]
fn single_mode_lights() {
    let documents = [
        doc("BinarySwitch", &json!({"on": false})),
        doc("MultiLevelSwitch", &json!({"level": 50})),
        doc("HueColorTemperature", &json!({"colorTemperature": 500})),
    ];
    let mode = |services: &[&str]| match light_value(services, &documents) {
        Some(HaValue::Light(v)) => v.color_mode,
        _ => None,
    };
    assert_eq!(
        mode(&["BinarySwitch", "MultiLevelSwitch", "HueColorTemperature"]),
        Some(ColorMode::ColorTemp)
    );
    assert_eq!(
        mode(&["BinarySwitch", "MultiLevelSwitch"]),
        Some(ColorMode::Brightness)
    );
    assert_eq!(mode(&["BinarySwitch"]), Some(ColorMode::Onoff));
}
