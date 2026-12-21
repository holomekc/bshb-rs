//! Behaviour of the generated service states, enums and metadata.

use bshb_model::services::{
    AirQualityLevelCombinedRating, AirQualityLevelHumidityRating, AirQualityLevelState,
    BoilerHeatingState, ImpulseSwitchState, PowerSwitchState, PowerSwitchSwitchState,
    RoomClimateControlOperationMode, RoomClimateControlState,
};
use bshb_model::types::ComfortZone;
use bshb_model::{
    Access, FieldKind, SERVICES, ServiceState, StateModel, service_ids, service_meta,
};
use serde_json::json;

#[test]
fn decodes_states_by_type() {
    let state =
        ServiceState::from_value(json!({"@type": "powerSwitchState", "switchState": "OFF"}));
    let ServiceState::PowerSwitch(power) = &state else {
        panic!("{state:?}")
    };
    assert_eq!(power.switch_state, Some(PowerSwitchSwitchState::Off));
    assert_eq!(state.state_type(), Some("powerSwitchState"));
    assert_eq!(state.meta().map(|m| m.id), Some("PowerSwitch"));
    assert_eq!(PowerSwitchState::from_service_state(&state), Some(power));
}

#[test]
fn state_type_differs_from_service_id() {
    // The `RoomClimateControl` state is a `climateControlState`.
    let state = ServiceState::from_value(
        json!({"@type": "climateControlState", "operationMode": "manual"}),
    );
    let ServiceState::RoomClimateControl(rcc) = &state else {
        panic!("{state:?}")
    };
    assert_eq!(
        rcc.operation_mode,
        Some(RoomClimateControlOperationMode::Manual)
    );
}

#[test]
fn unknown_state_types_are_kept() {
    let raw = json!({"@type": "brandNewState", "x": 1});
    let state = ServiceState::from_value(raw.clone());
    assert_eq!(
        state,
        ServiceState::Unknown {
            state_type: Some("brandNewState".to_owned()),
            raw: raw.clone()
        }
    );
    assert!(state.is_unknown());
    assert_eq!(state.state_type(), Some("brandNewState"));
    assert_eq!(serde_json::to_value(&state).unwrap(), raw);
}

#[test]
fn state_without_type_is_decoded_by_service() {
    let state = ServiceState::from_value_for_service("PowerSwitch", json!({"switchState": "ON"}));
    assert!(matches!(state, ServiceState::PowerSwitch(_)), "{state:?}");
    // Without a service hint the type is unknown.
    assert!(ServiceState::from_value(json!({"switchState": "ON"})).is_unknown());
    // An unknown service stays unknown.
    assert!(ServiceState::from_value_for_service("Nope", json!({"a": 1})).is_unknown());
}

#[test]
fn service_without_recorded_type_keeps_the_observed_type() {
    assert_eq!(BoilerHeatingState::STATE_TYPE, None);
    let raw = json!({"@type": "boilerHeatingState"});
    let state = ServiceState::from_value_for_service("BoilerHeating", raw.clone());
    assert!(matches!(state, ServiceState::BoilerHeating(_)), "{state:?}");
    assert_eq!(state.state_type(), Some("boilerHeatingState"));
    assert_eq!(serde_json::to_value(&state).unwrap(), raw);
}

#[test]
fn a_state_of_another_service_type_is_not_forced() {
    let state = ServiceState::from_value_for_service("PowerSwitch", json!({"@type": "otherState"}));
    assert!(state.is_unknown());
}

#[test]
fn unknown_fields_and_misfits_are_preserved() {
    let raw = json!({"@type": "powerSwitchState", "switchState": "ON", "automaticPowerOffTime": "soon", "new": [1]});
    let state: PowerSwitchState = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(state.automatic_power_off_time, None);
    assert_eq!(
        state.extra.get("automaticPowerOffTime"),
        Some(&json!("soon"))
    );
    assert_eq!(state.extra.get("new"), Some(&json!([1])));
    assert_eq!(serde_json::to_value(&state).unwrap(), raw);
}

#[test]
fn enums_are_case_insensitive_and_tolerant() {
    let state: PowerSwitchState =
        serde_json::from_value(json!({"@type": "powerSwitchState", "switchState": "on"})).unwrap();
    assert_eq!(state.switch_state, Some(PowerSwitchSwitchState::On));
    assert_eq!(
        serde_json::to_value(&state).unwrap()["switchState"],
        json!("ON")
    );

    let state: PowerSwitchState =
        serde_json::from_value(json!({"@type": "powerSwitchState", "switchState": "DIMMED"}))
            .unwrap();
    assert_eq!(
        state.switch_state,
        Some(PowerSwitchSwitchState::Unknown("DIMMED".to_owned()))
    );
    assert_eq!(
        serde_json::to_value(&state).unwrap()["switchState"],
        json!("DIMMED")
    );
}

#[test]
fn identical_enums_share_one_type() {
    let rating: AirQualityLevelHumidityRating = AirQualityLevelCombinedRating::Good;
    assert_eq!(rating.as_str(), "GOOD");
}

#[test]
fn compound_object_fields_are_typed() {
    let state: AirQualityLevelState = serde_json::from_value(json!({
        "@type": "airQualityLevelState",
        "comfortZone": {"name": "CUSTOM", "minTemperature": 20.0, "maxPurity": 2800}
    }))
    .unwrap();
    let zone = state.comfort_zone.as_ref().unwrap();
    assert_eq!(zone.min_temperature, Some(20.0));
    assert_eq!(zone.max_purity, Some(2800));
    assert_eq!(
        AirQualityLevelState::META
            .field("comfortZone")
            .map(|f| f.kind),
        Some(FieldKind::Object {
            type_name: Some("comfortZone")
        })
    );
    // Nested objects get no `@type` added.
    let zone = ComfortZone::default().with_custom(true);
    assert_eq!(
        serde_json::to_value(&zone).unwrap(),
        json!({"custom": true})
    );
}

#[test]
fn odd_wire_keys_are_kept_exactly() {
    let raw = json!({"@type": "impulseSwitchState", " instantOfLastImpulse": "a", "instantOfLastImpulse": "b"});
    let state = ServiceState::from_value_for_service("ImpulseSwitch", raw.clone());
    let ServiceState::ImpulseSwitch(impulse) = &state else {
        panic!("{state:?}")
    };
    assert_eq!(impulse.instant_of_last_impulse.as_deref(), Some("b"));
    assert_eq!(impulse.instant_of_last_impulse_2.as_deref(), Some("a"));
    assert!(
        ImpulseSwitchState::META
            .field(" instantOfLastImpulse")
            .is_some()
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), raw);
}

#[test]
fn patches_serialize_only_set_fields() {
    let patch = RoomClimateControlState::default()
        .with_setpoint_temperature(21.5)
        .with_boost_mode(true);
    assert_eq!(
        serde_json::to_value(&patch).unwrap(),
        json!({"@type": "climateControlState", "setpointTemperature": 21.5, "boostMode": true})
    );
}

#[test]
fn metadata_describes_services() {
    let meta = RoomClimateControlState::META;
    assert_eq!(meta.id, service_ids::ROOM_CLIMATE_CONTROL);
    assert_eq!(meta.state_type, Some("climateControlState"));
    assert!(meta.writable);
    assert!(
        meta.operations
            .contains(&RoomClimateControlState::OP_START_AWAY_MODE)
    );
    assert_eq!(RoomClimateControlState::OP_START_AWAY_MODE, "startAwayMode");
    let field = meta.field("operationMode").unwrap();
    assert!(matches!(field.kind, FieldKind::Enum { values } if values.contains(&"MANUAL")));
    assert_eq!(service_meta("RoomClimateControl"), Some(meta));
    assert!(SERVICES.len() > 50);
    assert!(
        SERVICES
            .iter()
            .flat_map(|m| m.fields)
            .any(|f| f.access == Access::Read)
    );
}

#[test]
fn typed_objects_carry_their_type() {
    use bshb_model::meta::Tagged;
    use bshb_model::types::{ArmRequest, ArmingState, TypedObject};

    let request = ArmRequest::default().with_profile_id("0");
    assert_eq!(
        serde_json::to_value(Tagged(&request)).unwrap(),
        json!({"@type": "armRequest", "profileId": "0"})
    );
    let object = TypedObject::from(ArmingState::default());
    let value = serde_json::to_value(&object).unwrap();
    assert_eq!(value, json!({"@type": "armingState"}));
    assert_eq!(
        serde_json::from_value::<TypedObject>(value).unwrap(),
        object
    );
}
