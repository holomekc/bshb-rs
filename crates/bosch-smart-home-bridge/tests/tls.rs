//! Mutual TLS against a local mock controller.

mod support;

use bosch_smart_home_bridge::{BshcClient, Error, ServerVerification};
use serde_json::{Value, json};
use support::{ClientAuth, MockShc, Pki, Reply, client_for, test_certificate};

#[tokio::test]
async fn presents_client_certificate_and_ignores_hostname() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, |_| Reply::json(json!([]))).await;
    let cert = test_certificate();
    let client = client_for(&mock, &pki, &cert);

    let rooms: Value = client.rooms().await.unwrap();

    assert_eq!(rooms, json!([]));
    let request = mock.last();
    let expected =
        rustls_pki_types::pem::PemObject::from_pem_slice(cert.certificate_pem().as_bytes())
            .map(|c: rustls_pki_types::CertificateDer<'static>| c.as_ref().to_vec())
            .unwrap();
    assert_eq!(request.client_cert, Some(expected));
}

#[tokio::test]
async fn rejects_controller_not_signed_by_bosch_root_ca() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, |_| Reply::json(json!([]))).await;
    let client = BshcClient::builder("127.0.0.1")
        .client_certificate(test_certificate())
        .ports(mock.ports())
        .build()
        .unwrap();

    let err = client.rooms::<Value>().await.unwrap_err();

    assert!(
        matches!(
            err,
            Error::Tls(rustls::Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer
            ))
        ),
        "{err:?}"
    );
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn insecure_mode_skips_controller_verification() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, |_| {
        Reply::json(json!([{"id": "hz_1"}]))
    })
    .await;
    let client = BshcClient::builder("127.0.0.1")
        .client_certificate(test_certificate())
        .server_verification(ServerVerification::Insecure)
        .ports(mock.ports())
        .build()
        .unwrap();

    let rooms: Value = client.rooms().await.unwrap();

    assert_eq!(rooms, json!([{"id": "hz_1"}]));
}

#[tokio::test]
async fn public_information_is_fetched_without_client_certificate() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Optional, |_| {
        Reply::json(json!({"shcIpAddress": "x"}))
    })
    .await;
    let client = client_for(&mock, &pki, &test_certificate());

    let info: Value = client.public_information().await.unwrap();

    assert_eq!(info, json!({"shcIpAddress": "x"}));
    let request = mock.last();
    assert_eq!(request.path, "/smarthome/public/information");
    assert_eq!(request.client_cert, None);
}

#[tokio::test]
async fn public_information_works_without_any_certificate_configured() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::None, |_| Reply::json(json!({}))).await;
    let client = BshcClient::builder("127.0.0.1")
        .server_verification(pki.verification())
        .ports(mock.ports())
        .build()
        .unwrap();

    let _: Value = client.public_information().await.unwrap();
}
