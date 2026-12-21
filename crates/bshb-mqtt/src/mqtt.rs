//! MQTT boundary: the [`Publisher`] trait and its rumqttc implementation.

use std::sync::Arc;
use std::time::Duration;

use rumqttc::{
    AsyncClient, ClientError, ConnectReturnCode, Event, EventLoop, LastWill, MqttOptions, Outgoing,
    Packet, QoS, TlsConfiguration, Transport,
};
use rustls::RootCertStore;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
use tokio::sync::mpsc;

use crate::config::{MqttConfig, Secret};

/// Requests that can be queued while the broker is unreachable.
const REQUEST_CAPACITY: usize = 16 * 1024;
/// Discovery configs can be a few kilobytes.
const MAX_PACKET_SIZE: usize = 256 * 1024;
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Error of a [`Publisher`] call.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct PublishError(pub String);

impl From<ClientError> for PublishError {
    fn from(error: ClientError) -> Self {
        Self(error.to_string())
    }
}

/// Outgoing side of the MQTT connection. Calls queue the request and never block.
pub trait Publisher {
    fn publish(&self, topic: &str, payload: &str, retain: bool) -> Result<(), PublishError>;
    fn subscribe(&self, filter: &str) -> Result<(), PublishError>;
    fn unsubscribe(&self, filter: &str) -> Result<(), PublishError>;
}

impl Publisher for AsyncClient {
    fn publish(&self, topic: &str, payload: &str, retain: bool) -> Result<(), PublishError> {
        self.try_publish(topic, QoS::AtLeastOnce, retain, payload.as_bytes().to_vec())
            .map_err(Into::into)
    }

    fn subscribe(&self, filter: &str) -> Result<(), PublishError> {
        self.try_subscribe(filter, QoS::AtLeastOnce)
            .map_err(Into::into)
    }

    fn unsubscribe(&self, filter: &str) -> Result<(), PublishError> {
        self.try_unsubscribe(filter).map_err(Into::into)
    }
}

/// What the connection task reports to the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MqttEvent {
    Connected,
    Disconnected,
    Message {
        topic: String,
        payload: Vec<u8>,
        /// Delivered from the broker's retained store.
        retain: bool,
    },
}

/// Error while setting up the MQTT client.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("cannot read CA file {path}: {source}")]
    CaFile {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid CA certificate in {0}")]
    InvalidCa(String),
    #[error("TLS setup failed: {0}")]
    Tls(#[from] rustls::Error),
}

/// Client options with last will `offline` on `will_topic`.
pub fn options(config: &MqttConfig, will_topic: &str) -> Result<MqttOptions, SetupError> {
    let mut options = MqttOptions::new(&config.client_id, &config.host, config.port);
    options
        .set_keep_alive(Duration::from_secs(30))
        .set_clean_session(true)
        .set_max_packet_size(MAX_PACKET_SIZE, MAX_PACKET_SIZE)
        .set_last_will(LastWill::new(will_topic, "offline", QoS::AtLeastOnce, true));
    if let Some(username) = &config.username {
        options.set_credentials(
            username,
            config
                .password
                .as_ref()
                .map(Secret::expose)
                .unwrap_or_default(),
        );
    }
    if config.tls {
        let tls = tls_config(config)?;
        options.set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(
            Arc::new(tls),
        )));
    }
    Ok(options)
}

#[expect(
    deprecated,
    reason = "ring provider is deprecated only for lacking post-quantum key exchange"
)]
fn tls_config(config: &MqttConfig) -> Result<rustls::ClientConfig, SetupError> {
    let mut roots = RootCertStore::empty();
    match &config.ca_file {
        Some(path) => {
            let display = path.display().to_string();
            let pem = std::fs::read(path).map_err(|source| SetupError::CaFile {
                path: display.clone(),
                source,
            })?;
            let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&pem)
                .collect::<Result<_, _>>()
                .map_err(|_| SetupError::InvalidCa(display.clone()))?;
            let (added, _) = roots.add_parsable_certificates(certs);
            if added == 0 {
                return Err(SetupError::InvalidCa(display));
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

/// Creates the client and spawns the task driving the connection. The task reconnects with
/// backoff and ends after a disconnect was sent.
pub fn connect(
    options: MqttOptions,
) -> (
    AsyncClient,
    mpsc::Receiver<MqttEvent>,
    tokio::task::JoinHandle<()>,
) {
    let (client, eventloop) = AsyncClient::new(options, REQUEST_CAPACITY);
    let (tx, rx) = mpsc::channel(1024);
    let task = tokio::spawn(drive(eventloop, tx));
    (client, rx, task)
}

async fn drive(mut eventloop: EventLoop, tx: mpsc::Sender<MqttEvent>) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let event = match eventloop.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(ack))) => {
                if ack.code == ConnectReturnCode::Success {
                    backoff = Duration::from_secs(1);
                    Some(MqttEvent::Connected)
                } else {
                    tracing::error!(code = ?ack.code, "broker refused the connection");
                    None
                }
            }
            Ok(Event::Incoming(Packet::Publish(publish))) => Some(MqttEvent::Message {
                topic: publish.topic,
                payload: publish.payload.to_vec(),
                retain: publish.retain,
            }),
            Ok(Event::Outgoing(Outgoing::Disconnect)) => {
                tracing::debug!("MQTT disconnect sent");
                return;
            }
            Ok(_) => None,
            Err(error) => {
                tracing::warn!(%error, retry_in = ?backoff, "MQTT connection failed");
                if tx.send(MqttEvent::Disconnected).await.is_err() {
                    return;
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                None
            }
        };
        if let Some(event) = event
            && tx.send(event).await.is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> MqttConfig {
        MqttConfig {
            host: "broker.test".into(),
            port: 1883,
            username: Some("user".into()),
            password: Some(Secret::from("secret")),
            client_id: "bshb-test".into(),
            tls: false,
            ca_file: None,
        }
    }

    #[test]
    fn options_carry_last_will_and_credentials() {
        let options = options(&config(), "bshb/bridge/state").unwrap();
        assert_eq!(options.client_id(), "bshb-test");
        assert_eq!(options.broker_address(), ("broker.test".to_owned(), 1883));
        let will = options.last_will().unwrap();
        assert_eq!(will.topic, "bshb/bridge/state");
        assert_eq!(&will.message[..], b"offline");
        assert!(will.retain);
        let login = options.credentials().unwrap();
        assert_eq!(
            (login.username.as_str(), login.password.as_str()),
            ("user", "secret")
        );
    }

    #[test]
    fn tls_uses_bundled_roots_or_a_ca_file() {
        let mut c = config();
        c.tls = true;
        assert!(options(&c, "t").is_ok());
        c.ca_file = Some("does/not/exist.pem".into());
        assert!(matches!(options(&c, "t"), Err(SetupError::CaFile { .. })));
        let dir = std::env::temp_dir().join(format!("bshb-mqtt-ca-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.pem");
        std::fs::write(&bad, "not a certificate").unwrap();
        c.ca_file = Some(bad);
        assert!(matches!(options(&c, "t"), Err(SetupError::InvalidCa(_))));
        let good = dir.join("good.pem");
        std::fs::write(&good, bosch_smart_home_bridge::BOSCH_SHC_ROOT_CA_PEM).unwrap();
        c.ca_file = Some(good);
        assert!(options(&c, "t").is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
