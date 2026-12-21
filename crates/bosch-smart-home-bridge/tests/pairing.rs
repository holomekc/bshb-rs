//! Pairing flow against a local mock controller.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use base64::Engine as _;
use bosch_smart_home_bridge::{Error, Pairing, generate_identifier};
use serde_json::json;
use support::{ClientAuth, MockShc, Pki, Reply, client_for, test_certificate};

fn pairing() -> Pairing {
    Pairing::new("Bridge", "0f1e2d", "s3cret pass")
        .attempts(5)
        .delay(Duration::from_millis(10))
}

fn created() -> Reply {
    let mut reply = Reply::json(json!({"url": "https://shc/clients/oss_0f1e2d", "token": "tok"}));
    reply.status = 201;
    reply
}

#[tokio::test]
async fn pairing_posts_client_with_system_password() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |_| created()).await;
    let cert = test_certificate();
    let client = client_for(&mock, &pki, &cert);

    let response = client.pair(&pairing()).await.unwrap();

    assert_eq!(response.token.as_deref(), Some("tok"));
    assert_eq!(
        response.url.as_deref(),
        Some("https://shc/clients/oss_0f1e2d")
    );
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/smarthome/clients")
    );
    assert_eq!(
        request.client_cert, None,
        "pairing must not present the client certificate"
    );
    let password = base64::engine::general_purpose::STANDARD.encode("s3cret pass");
    assert_eq!(request.header("systempassword"), Some(password.as_str()));
    assert_eq!(request.header("api-version"), Some("3.12"));
    let body = request.json();
    assert_eq!(body["@type"], "client");
    assert_eq!(body["id"], "oss_0f1e2d");
    assert_eq!(body["name"], "OSS Bridge");
    assert_eq!(body["primaryRole"], "ROLE_RESTRICTED_CLIENT");
    assert_eq!(body["deleted"], false);
    let sent_cert = body["certificate"].as_str().unwrap();
    assert!(sent_cert.starts_with("-----BEGIN CERTIFICATE-----\r\n"));
    assert!(sent_cert.ends_with("-----END CERTIFICATE-----\r\n"));
}

#[tokio::test]
async fn prefixes_are_not_duplicated() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |_| created()).await;
    let client = client_for(&mock, &pki, &test_certificate());

    client
        .pair(&Pairing::new("OSS Bridge", "oss_abc", "pw"))
        .await
        .unwrap();

    let body = mock.last().json();
    assert_eq!(body["id"], "oss_abc");
    assert_eq!(body["name"], "OSS Bridge");
}

#[tokio::test]
async fn retries_until_the_button_is_pressed() {
    let pki = Pki::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let mock = MockShc::start(&pki, ClientAuth::Optional, move |_| {
        if counter.fetch_add(1, Ordering::SeqCst) < 2 {
            Reply::status(
                401,
                r#"{"@type":"JsonRestExceptionResponseEntity","errorCode":"PAIRING_NOT_ACTIVE"}"#,
            )
        } else {
            created()
        }
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    client.pair(&pairing()).await.unwrap();

    assert_eq!(mock.requests().len(), 3);
}

#[tokio::test]
async fn gives_up_after_the_configured_attempts() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |_| Reply::empty(401)).await;
    let client = client_for(&mock, &pki, &test_certificate());

    let err = client.pair(&pairing().attempts(3)).await.unwrap_err();

    assert_eq!(err.status(), Some(401));
    assert_eq!(mock.requests().len(), 3);
}

#[tokio::test]
async fn pair_if_needed_skips_pairing_when_already_paired() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |r| match r.path.as_str() {
        "/smarthome/rooms" => Reply::json(json!([])),
        _ => created(),
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    let response = client.pair_if_needed(&pairing()).await.unwrap();

    assert!(response.is_none());
    assert!(mock.requests().iter().all(|r| r.method == "GET"));
}

#[tokio::test]
async fn pair_if_needed_pairs_when_not_paired() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |r| match r.path.as_str() {
        "/smarthome/rooms" => Reply::empty(401),
        _ => created(),
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    let response = client.pair_if_needed(&pairing()).await.unwrap();

    assert_eq!(response.and_then(|r| r.token).as_deref(), Some("tok"));
}

#[tokio::test]
async fn pair_if_needed_pairs_when_the_controller_rejects_the_certificate() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::RejectPresented, |_| created()).await;
    let client = client_for(&mock, &pki, &test_certificate());

    let response = client.pair_if_needed(&pairing()).await.unwrap();

    assert!(response.is_some());
    assert_eq!(mock.requests().len(), 1);
    assert_eq!(mock.last().path, "/smarthome/clients");
}

#[tokio::test]
async fn pair_if_needed_returns_other_errors_without_pairing() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |r| match r.path.as_str() {
        "/smarthome/rooms" => Reply::empty(503),
        _ => created(),
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    let err = client.pair_if_needed(&pairing()).await.unwrap_err();

    assert_eq!(err.status(), Some(503));
    assert!(mock.requests().iter().all(|r| r.method == "GET"));
}

#[tokio::test]
async fn pairing_succeeds_on_any_2xx_body() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |_| {
        Reply::status(201, "created")
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    let response = client.pair(&pairing()).await.unwrap();

    assert!(response.token.is_none());
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test]
async fn pairing_needs_a_client_certificate() {
    let client = bosch_smart_home_bridge::BshcClient::builder("127.0.0.1")
        .build()
        .unwrap();
    let err = client.pair(&pairing()).await.unwrap_err();
    assert!(matches!(err, Error::MissingClientCertificate), "{err:?}");
}

#[test]
fn debug_hides_the_system_password() {
    let debug = format!("{:?}", pairing());
    assert!(!debug.contains("s3cret"), "{debug}");
}

#[test]
fn identifiers_are_unique() {
    assert_ne!(generate_identifier(), generate_identifier());
}
