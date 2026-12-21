//! Motion, smoke and presence simulation entities.

use bshb_ha::{
    Command, EntityDescription, HaCommand, HaValue, Platform, ServiceStates, entities, expires_at,
    value,
};
use serde_json::{Value, json};

const D: &str = "hdm:ZigBee:0000000000000001";
/// 2026-12-21T10:00:00Z in milliseconds since the epoch.
const MOTION_AT: u64 = 1_797_847_200_000;
const HOLD: u64 = 180_000;

fn device(model: &str, services: &[&str]) -> Value {
    json!({"id": D, "deviceModel": model, "profile": "GENERIC", "deviceServiceIds": services})
}

fn service(id: &str, state: &Value) -> Value {
    json!({"@type": "DeviceServiceData", "id": id, "deviceId": D, "state": state})
}

fn find(device: &Value, services: &[Value], role: &str) -> Option<EntityDescription> {
    entities(device, services)
        .into_iter()
        .find(|e| e.role == role)
}

fn motion_services(detected: &str) -> Vec<Value> {
    vec![service(
        "LatestMotion",
        &json!({"@type": "latestMotionState", "latestMotionDetected": detected}),
    )]
}

fn motion_at(services: &[Value], now: Option<u64>) -> (HaValue, Option<u64>) {
    let md = device("MD", &["LatestMotion"]);
    let Some(sensor) = find(&md, services, "motion_detected") else {
        return (HaValue::Unknown, None);
    };
    let mut states = ServiceStates::for_device(D, services);
    if let Some(now) = now {
        states.set_now(now);
    }
    (value(&sensor, &states), expires_at(&sensor, &states))
}

#[test]
fn motion_sensor_is_a_device_named_motion_binary_sensor() {
    let md = device("MD", &["LatestMotion"]);
    let sensor = find(&md, &[], "motion_detected").expect("motion sensor");
    assert_eq!(sensor.platform, Platform::BinarySensor);
    assert_eq!(sensor.device_class.as_deref(), Some("motion"));
    assert!(sensor.use_device_name);
    assert_eq!(
        sensor.unique_id,
        format!("{D}_LatestMotion_motion_detected")
    );
    // the motion event stays
    let event = find(&md, &[], "motion").expect("motion event");
    assert_eq!(event.platform, Platform::Event);
}

#[test]
fn motion_is_on_for_the_hold_time_after_the_latest_motion() {
    let services = motion_services("2026-12-21T10:00:00.000Z");
    assert_eq!(
        motion_at(&services, Some(MOTION_AT)),
        (HaValue::Bool(true), Some(MOTION_AT + HOLD))
    );
    assert_eq!(
        motion_at(&services, Some(MOTION_AT + HOLD - 1)),
        (HaValue::Bool(true), Some(MOTION_AT + HOLD))
    );
    assert_eq!(
        motion_at(&services, Some(MOTION_AT + HOLD)),
        (HaValue::Bool(false), None)
    );
    // a refresh hours later does not fake a motion
    assert_eq!(
        motion_at(&services, Some(MOTION_AT + 3_600_000)),
        (HaValue::Bool(false), None)
    );
}

#[test]
fn motion_timestamps_in_other_shapes() {
    for detected in [
        "2026-12-21T10:00:00Z",
        "2026-12-21T11:00:00+01:00",
        "2026-12-21T09:30:00.000-00:30",
        "2026-12-21T10:00:00",
    ] {
        assert_eq!(
            motion_at(&motion_services(detected), Some(MOTION_AT + 1000)),
            (HaValue::Bool(true), Some(MOTION_AT + HOLD)),
            "{detected}"
        );
    }
    assert_eq!(
        motion_at(
            &motion_services("2026-12-21T10:00:00.5Z"),
            Some(MOTION_AT + HOLD)
        ),
        (HaValue::Bool(true), Some(MOTION_AT + HOLD + 500))
    );
}

#[test]
fn motion_without_data_or_clock() {
    // never moved: the state has no timestamp
    let never = vec![service(
        "LatestMotion",
        &json!({"@type": "latestMotionState"}),
    )];
    assert_eq!(
        motion_at(&never, Some(MOTION_AT)),
        (HaValue::Bool(false), None)
    );
    // no service state at all, garbage, or a consumer that sets no clock
    assert_eq!(motion_at(&[], Some(MOTION_AT)), (HaValue::Unknown, None));
    for garbage in [
        "soon",
        "2026-13-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-12-21T25:00:00Z",
        "",
    ] {
        assert_eq!(
            motion_at(&motion_services(garbage), Some(MOTION_AT)),
            (HaValue::Unknown, None),
            "{garbage}"
        );
    }
    assert_eq!(
        motion_at(&motion_services("2026-12-21T10:00:00Z"), None),
        (HaValue::Unknown, None)
    );
}

#[test]
fn other_entities_never_expire() {
    let md = device("MD", &["LatestMotion"]);
    let services = motion_services("2026-12-21T10:00:00Z");
    let mut states = ServiceStates::for_device(D, &services);
    states.set_now(MOTION_AT);
    let last = find(&md, &services, "last_motion").expect("last motion");
    assert_eq!(expires_at(&last, &states), None);
}

#[test]
fn smoke_detectors_report_their_own_primary_alarm() {
    let sd = device("SD", &["Alarm"]);
    let smoke = find(&sd, &[], "smoke").expect("smoke");
    assert_eq!(smoke.platform, Platform::BinarySensor);
    assert_eq!(smoke.device_class.as_deref(), Some("smoke"));
    for (alarm, on) in [
        ("PRIMARY_ALARM", true),
        ("SECONDARY_ALARM", false),
        ("IDLE_OFF", false),
    ] {
        let services = vec![service(
            "Alarm",
            &json!({"@type": "alarmState", "value": alarm}),
        )];
        assert_eq!(
            value(&smoke, &ServiceStates::for_device(D, &services)),
            HaValue::Bool(on),
            "{alarm}"
        );
    }
}

#[test]
fn twinguards_have_no_alarm_of_their_own() {
    let twinguard = device(
        "TWINGUARD",
        &["AirQualityLevel", "SmokeDetectorCheck", "SmokeSensitivity"],
    );
    assert!(find(&twinguard, &[], "smoke").is_none());
}

#[test]
fn the_smoke_detection_system_reports_smoke_of_all_detectors() {
    let system = device(
        "SMOKE_DETECTION_SYSTEM",
        &["SurveillanceAlarm", "SmokeDetectionControl"],
    );
    let smoke = find(&system, &[], "smoke").expect("smoke");
    assert_eq!(smoke.platform, Platform::BinarySensor);
    assert_eq!(smoke.device_class.as_deref(), Some("smoke"));
    assert!(smoke.use_device_name);
    for (alarm, on) in [
        ("ALARM_ON", true),
        ("ALARM_MUTED", true),
        ("PRE_ALARM", false),
        ("ALARM_OFF", false),
    ] {
        let services = vec![service(
            "SurveillanceAlarm",
            &json!({"@type": "surveillanceAlarmState", "value": alarm, "incidents": []}),
        )];
        assert_eq!(
            value(&smoke, &ServiceStates::for_device(D, &services)),
            HaValue::Bool(on),
            "{alarm}"
        );
    }
    // the intrusion system's alarm is no smoke
    let intrusion = device(
        "INTRUSION_DETECTION_SYSTEM",
        &["SurveillanceAlarm", "IntrusionDetectionControl"],
    );
    assert!(find(&intrusion, &[], "smoke").is_none());
}

#[test]
fn presence_simulation_is_a_switch() {
    let service_device = json!({
        "id": "presenceSimulationService",
        "deviceModel": "PRESENCE_SIMULATION_SERVICE",
        "deviceServiceIds": ["PresenceSimulationConfiguration"],
    });
    let switch = entities(&service_device, &[])
        .into_iter()
        .find(|e| e.role == "presence_simulation")
        .expect("presence simulation");
    assert_eq!(switch.platform, Platform::Switch);
    assert_eq!(
        switch.unique_id,
        "presenceSimulationService_PresenceSimulationConfiguration_presence_simulation"
    );
    let state = json!({
        "id": "PresenceSimulationConfiguration",
        "deviceId": "presenceSimulationService",
        "state": {"@type": "presenceSimulationConfigurationState", "enabled": true},
    });
    let services = [state];
    assert_eq!(
        value(
            &switch,
            &ServiceStates::for_device("presenceSimulationService", &services)
        ),
        HaValue::Bool(true)
    );
    for (cmd, enabled) in [(HaCommand::TurnOn, true), (HaCommand::TurnOff, false)] {
        assert_eq!(
            bshb_ha::command(&switch, &cmd),
            Ok(vec![Command::PutState {
                device_id: "presenceSimulationService".into(),
                service_id: "PresenceSimulationConfiguration".into(),
                patch: json!({
                    "@type": "presenceSimulationConfigurationState",
                    "enabled": enabled,
                }),
            }])
        );
    }
}

#[test]
fn air_quality_ratings_are_enabled() {
    let twinguard = device("TWINGUARD", &["AirQualityLevel"]);
    for role in ["temperature_rating", "humidity_rating", "purity_rating"] {
        let rating = find(&twinguard, &[], role).expect("rating");
        assert!(rating.enabled_by_default, "{role}");
    }
}
