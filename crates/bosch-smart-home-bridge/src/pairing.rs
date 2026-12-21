//! Pairing: registering the client certificate at the controller.
//!
//! Pairing posts the client certificate to `/smarthome/clients` on the pairing port
//! (8443) with the controller's system password in the `Systempassword` header (base64).
//! The controller only accepts it while pairing mode is active: press the button on
//! the controller until its lights flash (Controller I: about 3 s, Controller II:
//! about 1 s). The client retries until then.

use std::fmt;
use std::time::Duration;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::client::{BshcClient, Call, Port, decode};
use crate::error::{Error, Result};

const CLIENT_ID_PREFIX: &str = "oss_";
const CLIENT_NAME_PREFIX: &str = "OSS ";

/// Parameters of a pairing request.
#[derive(Clone)]
pub struct Pairing {
    name: String,
    identifier: String,
    system_password: String,
    attempts: u32,
    delay: Duration,
}

impl fmt::Debug for Pairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pairing")
            .field("name", &self.name)
            .field("identifier", &self.identifier)
            .field("system_password", &"<redacted>")
            .field("attempts", &self.attempts)
            .field("delay", &self.delay)
            .finish()
    }
}

impl Pairing {
    /// Pairing as client `name` (shown in the controller's client list with the prefix
    /// `OSS `) with the unique `identifier` (sent with the prefix `oss_`, see
    /// [`generate_identifier`]). Prefixes already present are not added twice.
    ///
    /// Defaults: 50 attempts, 5 s apart.
    pub fn new(
        name: impl Into<String>,
        identifier: impl Into<String>,
        system_password: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            identifier: identifier.into(),
            system_password: system_password.into(),
            attempts: 50,
            delay: Duration::from_secs(5),
        }
    }

    /// Maximum number of pairing requests (at least one).
    #[must_use]
    pub fn attempts(mut self, attempts: u32) -> Self {
        self.attempts = attempts.max(1);
        self
    }

    /// Delay between attempts, giving the user time to press the button.
    #[must_use]
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Client id as registered at the controller (`oss_…`).
    pub fn client_id(&self) -> String {
        prefixed(CLIENT_ID_PREFIX, &self.identifier)
    }

    /// Client name as registered at the controller (`OSS …`).
    pub fn client_name(&self) -> String {
        prefixed(CLIENT_NAME_PREFIX, &self.name)
    }
}

fn prefixed(prefix: &str, value: &str) -> String {
    if value.starts_with(prefix) {
        value.to_owned()
    } else {
        format!("{prefix}{value}")
    }
}

/// A random identifier for [`Pairing::new`] (UUID v4).
pub fn generate_identifier() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Response of a successful pairing.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PairingResponse {
    /// URL of the registered client, if sent.
    #[serde(default)]
    pub url: Option<String>,
    /// Token of the registered client, if sent.
    #[serde(default)]
    pub token: Option<String>,
    /// All other fields.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Serialize)]
struct ClientRegistration<'a> {
    #[serde(rename = "@type")]
    kind: &'static str,
    id: String,
    name: String,
    #[serde(rename = "primaryRole")]
    primary_role: &'static str,
    certificate: &'a str,
    deleted: bool,
}

impl BshcClient {
    /// Pairs the configured client certificate with the controller, retrying while the
    /// user has not pressed the pairing button yet. Returns the last error after all
    /// attempts failed.
    pub async fn pair(&self, pairing: &Pairing) -> Result<PairingResponse> {
        let certificate = self
            .client_certificate()
            .ok_or(Error::MissingClientCertificate)?
            .pairing_pem()?;
        let body = serde_json::to_vec(&ClientRegistration {
            kind: "client",
            id: pairing.client_id(),
            name: pairing.client_name(),
            primary_role: "ROLE_RESTRICTED_CLIENT",
            certificate: &certificate,
            deleted: false,
        })?;
        let url = self.url(Port::Pairing, &["smarthome", "clients"])?;

        let mut attempt = 1;
        loop {
            tracing::info!(
                attempt,
                attempts = pairing.attempts,
                "pairing: press the button on the controller until its lights flash"
            );
            let result = self
                .execute(Call {
                    port: Port::Pairing,
                    method: Method::POST,
                    url: url.clone(),
                    body: Some(body.clone()),
                    timeout: self.inner.request_timeout,
                    system_password: Some(&pairing.system_password),
                })
                .await;
            match result {
                Ok(bytes) => {
                    tracing::info!(client_id = %pairing.client_id(), "pairing successful");
                    // The controller accepted the certificate; an odd body must not turn
                    // that into an error.
                    return Ok(decode::<Option<PairingResponse>>(&bytes)
                        .ok()
                        .flatten()
                        .unwrap_or(PairingResponse {
                            url: None,
                            token: None,
                            other: Map::new(),
                        }));
                }
                Err(error) if attempt < pairing.attempts => {
                    tracing::debug!(%error, "pairing attempt failed, retrying");
                    attempt += 1;
                    tokio::time::sleep(pairing.delay).await;
                }
                Err(error) => {
                    tracing::warn!(%error, "pairing failed; was the button on the controller pressed?");
                    return Err(error);
                }
            }
        }
    }

    /// Pairs only if the client certificate is not accepted yet: probes with a rooms
    /// request first. Returns `None` if already paired. Pairs only when the controller
    /// rejects the certificate (TLS alert, HTTP 401 or 403); other probe errors such as
    /// timeouts are returned unchanged.
    pub async fn pair_if_needed(&self, pairing: &Pairing) -> Result<Option<PairingResponse>> {
        match self.rooms::<Value>().await {
            Ok(_) => {
                tracing::info!(client_id = %pairing.client_id(), "already paired");
                Ok(None)
            }
            Err(error) if is_not_paired(&error) => {
                tracing::info!(%error, "not paired yet");
                self.pair(pairing).await.map(Some)
            }
            Err(error) => Err(error),
        }
    }
}

/// Whether an API error means the controller does not know the client certificate.
fn is_not_paired(error: &Error) -> bool {
    match error {
        Error::Tls(rustls::Error::AlertReceived(_)) => true,
        Error::Http { status, .. } => matches!(status, 401 | 403),
        _ => false,
    }
}
