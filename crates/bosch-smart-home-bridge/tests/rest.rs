//! Typed REST methods against a local mock controller.

mod support;

use bosch_smart_home_bridge::{BshcClient, Error, Method};
use serde::Deserialize;
use serde_json::{Value, json};
use support::{ClientAuth, MockShc, Pki, Recorded, Reply, client_for, test_certificate};

/// Mock that answers every request with `reply` and a client for it.
async fn setup(
    reply: impl Fn(&Recorded) -> Reply + Send + Sync + 'static,
) -> (MockShc, BshcClient) {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, reply).await;
    let client = client_for(&mock, &pki, &test_certificate());
    (mock, client)
}

const DEVICE: &str = "hdm:ZigBee:0011223344556677";

#[tokio::test]
async fn get_endpoints_hit_expected_paths() {
    let (mock, client) = setup(|_| Reply::json(json!({"ok": true}))).await;

    let _: Value = client.information().await.unwrap();
    let _: Value = client.devices().await.unwrap();
    let _: Value = client.device(DEVICE).await.unwrap();
    let _: Value = client.services().await.unwrap();
    let _: Value = client.device_services(DEVICE).await.unwrap();
    let _: Value = client
        .device_service(DEVICE, "TemperatureLevel")
        .await
        .unwrap();
    let _: Value = client
        .device_service_state(DEVICE, "TemperatureLevel")
        .await
        .unwrap();
    let _: Value = client.rooms().await.unwrap();
    let _: Value = client.room("hz_1").await.unwrap();
    let _: Value = client.scenarios().await.unwrap();
    let _: Value = client.messages().await.unwrap();
    let _: Value = client.intrusion_system_state().await.unwrap();

    let paths: Vec<_> = mock
        .requests()
        .into_iter()
        .map(|r| (r.method, r.path))
        .collect();
    let expected = [
        "/smarthome/information",
        "/smarthome/devices",
        "/smarthome/devices/hdm:ZigBee:0011223344556677",
        "/smarthome/services",
        "/smarthome/devices/hdm:ZigBee:0011223344556677/services",
        "/smarthome/devices/hdm:ZigBee:0011223344556677/services/TemperatureLevel",
        "/smarthome/devices/hdm:ZigBee:0011223344556677/services/TemperatureLevel/state",
        "/smarthome/rooms",
        "/smarthome/rooms/hz_1",
        "/smarthome/scenarios",
        "/smarthome/messages",
        "/smarthome/intrusion/states/system",
    ];
    assert_eq!(
        paths,
        expected
            .iter()
            .map(|p| ("GET".to_owned(), (*p).to_owned()))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn sends_api_version_and_json_headers() {
    let (mock, client) = setup(|_| Reply::json(json!([]))).await;
    let _: Value = client.rooms().await.unwrap();
    let request = mock.last();
    assert_eq!(request.header("api-version"), Some("3.12"));
    assert_eq!(request.header("accept"), Some("application/json"));
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert_eq!(request.header("systempassword"), None);
}

#[tokio::test]
async fn decodes_into_caller_types() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Room {
        id: String,
        name: String,
    }
    let (_mock, client) = setup(|_| {
        Reply::json(json!([{"@type": "room", "id": "hz_1", "name": "Living", "iconId": "icon_room_living_room"}]))
    })
    .await;

    let rooms: Vec<Room> = client.rooms().await.unwrap();

    assert_eq!(
        rooms,
        vec![Room {
            id: "hz_1".to_owned(),
            name: "Living".to_owned()
        }]
    );
}

#[tokio::test]
async fn device_ids_are_percent_encoded_where_needed() {
    let (mock, client) = setup(|_| Reply::json(json!({}))).await;
    let _: Value = client.device("hdm:HomeMaticIP:3014F7#2").await.unwrap();
    assert_eq!(
        mock.last().path,
        "/smarthome/devices/hdm:HomeMaticIP:3014F7%232"
    );
}

#[tokio::test]
async fn put_device_service_state_sends_body() {
    let (mock, client) = setup(|_| Reply::empty(204)).await;
    let state = json!({"@type": "powerSwitchState", "switchState": "ON"});

    client
        .put_device_service_state(DEVICE, "PowerSwitch", &state)
        .await
        .unwrap();

    let request = mock.last();
    assert_eq!(request.method, "PUT");
    assert_eq!(
        request.path,
        format!("/smarthome/devices/{DEVICE}/services/PowerSwitch/state")
    );
    assert_eq!(request.json(), state);
}

#[tokio::test]
async fn operations_post_positional_arguments() {
    let (mock, client) = setup(|_| Reply::empty(204)).await;

    let _: Value = client
        .device_service_operation(DEVICE, "ShutterControl", "incrementOpenLevel", None::<&()>)
        .await
        .unwrap();
    let _: Value = client
        .device_service_operation(
            DEVICE,
            "PowerSwitchProgram",
            "turnOnTemporarily",
            Some(&json!([600])),
        )
        .await
        .unwrap();

    let requests = mock.requests();
    assert_eq!(requests[0].method, "POST");
    assert_eq!(
        requests[0].path,
        format!("/smarthome/devices/{DEVICE}/services/ShutterControl/operation/incrementOpenLevel")
    );
    assert!(requests[0].body.is_empty());
    assert_eq!(requests[0].header("content-length"), Some("0"));
    assert_eq!(requests[1].json(), json!([600]));
}

#[tokio::test]
async fn trigger_scenario_posts_to_triggers() {
    let (mock, client) = setup(|_| Reply::empty(204)).await;
    client.trigger_scenario("abc-123").await.unwrap();
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/smarthome/scenarios/abc-123/triggers")
    );
}

#[tokio::test]
async fn delete_messages_posts_ids() {
    let (mock, client) = setup(|_| Reply::empty(204)).await;
    client.delete_messages(&["m1", "m2"]).await.unwrap();
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/smarthome/messages/batchDelete")
    );
    assert_eq!(request.json(), json!(["m1", "m2"]));
}

#[tokio::test]
async fn intrusion_actions() {
    let (mock, client) = setup(|_| Reply::empty(204)).await;

    client.arm_intrusion_system(None).await.unwrap();
    client.arm_intrusion_system(Some("1")).await.unwrap();
    client.disarm_intrusion_system().await.unwrap();
    client.mute_intrusion_system().await.unwrap();

    let requests = mock.requests();
    let paths: Vec<_> = requests
        .iter()
        .map(|r| (r.method.as_str(), r.path.as_str()))
        .collect();
    assert_eq!(
        paths,
        [
            ("POST", "/smarthome/intrusion/actions/arm"),
            ("POST", "/smarthome/intrusion/actions/arm"),
            ("POST", "/smarthome/intrusion/actions/disarm"),
            ("POST", "/smarthome/intrusion/actions/mute"),
        ]
    );
    assert!(requests[0].body.is_empty());
    assert_eq!(
        requests[1].json(),
        json!({"@type": "armRequest", "profileId": "1"})
    );
}

#[tokio::test]
async fn generic_request_escape_hatch() {
    let (mock, client) = setup(|_| Reply::json(json!([{"id": "u1"}]))).await;

    let states: Value = client
        .request(Method::GET, "/smarthome/userdefinedstates", None::<&()>)
        .await
        .unwrap();
    let _: Value = client
        .request(
            Method::PUT,
            "/smarthome/userdefinedstates/u1",
            Some(&json!({"@type": "userDefinedState", "state": true})),
        )
        .await
        .unwrap();

    assert_eq!(states, json!([{"id": "u1"}]));
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("PUT", "/smarthome/userdefinedstates/u1")
    );
    assert_eq!(request.json()["state"], json!(true));
}

#[tokio::test]
async fn controller_errors_are_typed() {
    let (_mock, client) = setup(|_| {
        Reply::status(
            404,
            r#"{"@type":"JsonRestExceptionResponseEntity","errorCode":"ENTITY_NOT_FOUND","statusCode":404}"#,
        )
    })
    .await;

    let err = client.device::<Value>("missing").await.unwrap_err();

    assert_eq!(err.status(), Some(404));
    assert_eq!(err.error_code(), Some("ENTITY_NOT_FOUND"));
}

#[tokio::test]
async fn invalid_json_is_a_json_error() {
    let (_mock, client) = setup(|_| Reply::status(200, "{not json")).await;
    let err = client.devices::<Value>().await.unwrap_err();
    assert!(matches!(err, Error::Json(_)), "{err:?}");
}

#[tokio::test]
async fn slow_controller_times_out() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, |_| {
        Reply::json(json!([])).delayed(std::time::Duration::from_secs(5))
    })
    .await;
    let client = BshcClient::builder("127.0.0.1")
        .client_certificate(test_certificate())
        .server_verification(pki.verification())
        .ports(mock.ports())
        .request_timeout(std::time::Duration::from_millis(200))
        .build()
        .unwrap();

    let err = client.rooms::<Value>().await.unwrap_err();

    assert!(matches!(err, Error::Timeout(_)), "{err:?}");
}

#[tokio::test]
async fn generic_request_cannot_leave_the_controller() {
    let (mock, client) = setup(|_| Reply::json(json!([]))).await;

    for path in [
        "/\\\\evil.invalid/x",
        "/\\evil.invalid/x",
        "//evil.invalid/x",
        "https://evil.invalid/",
    ] {
        let err = client
            .request::<Value>(Method::GET, path, None::<&()>)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::InvalidUrl(_)), "{path}: {err:?}");
    }
    assert!(mock.requests().is_empty());
}
