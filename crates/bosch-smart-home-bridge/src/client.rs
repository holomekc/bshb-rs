//! HTTP client core: configuration, URL building, request execution.

use std::net::Ipv6Addr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, HeaderValue};
use reqwest::{Method, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::cert::ClientCertificate;
use crate::error::{Error, Result};
use crate::tls::{self, ServerVerification};

/// `api-version` header sent with every request (same as the TypeScript library).
pub const DEFAULT_API_VERSION: &str = "3.12";

/// Default timeout of regular requests.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Ports of the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    /// Pairing of new clients (`/smarthome/clients`), TLS without client certificate.
    pub pairing: u16,
    /// Regular API and long polling, mutual TLS.
    pub api: u16,
    /// Public information, TLS without client certificate.
    pub public: u16,
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            pairing: 8443,
            api: 8444,
            public: 8446,
        }
    }
}

/// Which controller port a request goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Port {
    Pairing,
    Api,
    Public,
}

/// Builder for [`BshcClient`].
#[derive(Debug, Clone)]
pub struct BshcClientBuilder {
    host: String,
    certificate: Option<ClientCertificate>,
    verification: ServerVerification,
    ports: Ports,
    api_version: String,
    request_timeout: Duration,
    connect_timeout: Duration,
    pool_idle_timeout: Duration,
}

impl BshcClientBuilder {
    /// Client certificate for mutual TLS. Required for everything except pairing and
    /// public information.
    #[must_use]
    pub fn client_certificate(mut self, certificate: ClientCertificate) -> Self {
        self.certificate = Some(certificate);
        self
    }

    /// How the controller certificate is verified (default: Bosch root CA, no hostname check).
    #[must_use]
    pub fn server_verification(mut self, verification: ServerVerification) -> Self {
        self.verification = verification;
        self
    }

    /// Controller ports (default 8443/8444/8446).
    #[must_use]
    pub fn ports(mut self, ports: Ports) -> Self {
        self.ports = ports;
        self
    }

    /// Value of the `api-version` header (default [`DEFAULT_API_VERSION`]).
    #[must_use]
    pub fn api_version(mut self, api_version: impl Into<String>) -> Self {
        self.api_version = api_version.into();
        self
    }

    /// Timeout of regular requests (default [`DEFAULT_REQUEST_TIMEOUT`]). Long polls use
    /// their own timeout.
    #[must_use]
    pub fn request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// TCP connect timeout (default 10 s).
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// How long idle connections are kept for reuse (default 15 s). The controller closes
    /// idle keep-alive connections silently, so this is kept short.
    #[must_use]
    pub fn pool_idle_timeout(mut self, timeout: Duration) -> Self {
        self.pool_idle_timeout = timeout;
        self
    }

    /// Builds the client.
    pub fn build(self) -> Result<BshcClient> {
        let host = url_host(&self.host)?;
        let api_version = HeaderValue::from_str(&self.api_version).map_err(|_| {
            Error::InvalidUrl(format!("invalid api-version header: {}", self.api_version))
        })?;
        let http = |identity: Option<&ClientCertificate>| -> Result<reqwest::Client> {
            let config = tls::client_config(&self.verification, identity)?;
            reqwest::Client::builder()
                .use_preconfigured_tls(config)
                .http1_only()
                .connect_timeout(self.connect_timeout)
                .pool_idle_timeout(self.pool_idle_timeout)
                .build()
                .map_err(Error::from_reqwest)
        };
        let mtls = match &self.certificate {
            Some(certificate) => Some(http(Some(certificate))?),
            None => None,
        };
        let plain = http(None)?;
        Ok(BshcClient {
            inner: Arc::new(Inner {
                host,
                ports: self.ports,
                api_version,
                request_timeout: self.request_timeout,
                mtls,
                plain,
                certificate: self.certificate,
            }),
        })
    }
}

/// Client of one Bosch Smart Home Controller.
///
/// Cheap to clone; clones share connections.
///
/// ```no_run
/// # async fn run() -> bosch_smart_home_bridge::Result<()> {
/// use bosch_smart_home_bridge::{BshcClient, ClientCertificate};
/// use serde_json::Value;
///
/// let certificate = ClientCertificate::from_pem_files("client-cert.pem", "client-key.pem")?;
/// let client = BshcClient::builder("192.0.2.10").client_certificate(certificate).build()?;
/// let devices: Value = client.devices().await?;
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct BshcClient {
    pub(crate) inner: Arc<Inner>,
}

#[derive(Debug)]
pub(crate) struct Inner {
    host: String,
    ports: Ports,
    api_version: HeaderValue,
    pub(crate) request_timeout: Duration,
    mtls: Option<reqwest::Client>,
    plain: reqwest::Client,
    pub(crate) certificate: Option<ClientCertificate>,
}

/// One request to the controller.
#[derive(Debug)]
pub(crate) struct Call<'a> {
    pub(crate) port: Port,
    pub(crate) method: Method,
    pub(crate) url: Url,
    pub(crate) body: Option<Vec<u8>>,
    pub(crate) timeout: Duration,
    pub(crate) system_password: Option<&'a str>,
}

impl BshcClient {
    /// Starts building a client for the controller at `host` (IP address or host name).
    pub fn builder(host: impl Into<String>) -> BshcClientBuilder {
        BshcClientBuilder {
            host: host.into(),
            certificate: None,
            verification: ServerVerification::default(),
            ports: Ports::default(),
            api_version: DEFAULT_API_VERSION.to_owned(),
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            connect_timeout: Duration::from_secs(10),
            pool_idle_timeout: Duration::from_secs(15),
        }
    }

    /// The client certificate this client presents, if any.
    pub fn client_certificate(&self) -> Option<&ClientCertificate> {
        self.inner.certificate.as_ref()
    }

    /// Generic escape hatch for endpoints without a typed method: sends `body` as JSON to
    /// `path` on the API port (mutual TLS) and decodes the response.
    ///
    /// `path` is the absolute, already percent-encoded path including the prefix, e.g.
    /// `/smarthome/userdefinedstates` or `/remote/json-rpc`. An empty response decodes
    /// like JSON `null` (use `()`, `Option<_>` or `serde_json::Value`).
    pub async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&(impl Serialize + ?Sized)>,
    ) -> Result<T> {
        let url = self.raw_url(Port::Api, path)?;
        let body = body.map(serde_json::to_vec).transpose()?;
        let bytes = self
            .execute(Call {
                port: Port::Api,
                method,
                url,
                body,
                timeout: self.inner.request_timeout,
                system_password: None,
            })
            .await?;
        decode(&bytes)
    }

    /// GET on the API port, path given as raw segments (each percent-encoded).
    pub(crate) async fn get<T: DeserializeOwned>(&self, segments: &[&str]) -> Result<T> {
        self.call_json(Port::Api, Method::GET, segments, None::<&()>)
            .await
    }

    /// Request with JSON body on the given port; segments are percent-encoded.
    pub(crate) async fn call_json<T: DeserializeOwned>(
        &self,
        port: Port,
        method: Method,
        segments: &[&str],
        body: Option<&(impl Serialize + ?Sized)>,
    ) -> Result<T> {
        let url = self.url(port, segments)?;
        let body = body.map(serde_json::to_vec).transpose()?;
        let bytes = self
            .execute(Call {
                port,
                method,
                url,
                body,
                timeout: self.inner.request_timeout,
                system_password: None,
            })
            .await?;
        decode(&bytes)
    }

    /// URL from path segments; every segment is percent-encoded (`/`, `#`, `?`, `%` and
    /// spaces are escaped, `:` is kept as the controller expects it in device ids).
    pub(crate) fn url(&self, port: Port, segments: &[&str]) -> Result<Url> {
        let mut url = self.base_url(port)?;
        url.path_segments_mut()
            .map_err(|()| Error::InvalidUrl("host cannot carry a path".to_owned()))?
            .clear()
            .extend(segments);
        Ok(url)
    }

    fn raw_url(&self, port: Port, path: &str) -> Result<Url> {
        if !path.starts_with('/') || path.starts_with("//") || path.contains('\\') {
            return Err(Error::InvalidUrl(format!("path must be absolute: {path}")));
        }
        let base = self.base_url(port)?;
        let url = base
            .join(path)
            .map_err(|e| Error::InvalidUrl(format!("{path}: {e}")))?;
        if url.origin() != base.origin() {
            return Err(Error::InvalidUrl(format!(
                "path leaves the controller: {path}"
            )));
        }
        Ok(url)
    }

    fn base_url(&self, port: Port) -> Result<Url> {
        let number = match port {
            Port::Pairing => self.inner.ports.pairing,
            Port::Api => self.inner.ports.api,
            Port::Public => self.inner.ports.public,
        };
        Url::parse(&format!("https://{}:{number}/", self.inner.host))
            .map_err(|e| Error::InvalidUrl(format!("{}: {e}", self.inner.host)))
    }

    /// Executes a call and returns the body of a successful response.
    pub(crate) async fn execute(&self, call: Call<'_>) -> Result<Vec<u8>> {
        let http = match call.port {
            Port::Api => self
                .inner
                .mtls
                .as_ref()
                .ok_or(Error::MissingClientCertificate)?,
            Port::Pairing | Port::Public => &self.inner.plain,
        };
        let has_body = call.body.is_some();
        let mut request = http
            .request(call.method.clone(), call.url.clone())
            .timeout(call.timeout)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .header("api-version", self.inner.api_version.clone());
        if let Some(password) = call.system_password {
            let encoded = base64::engine::general_purpose::STANDARD.encode(password);
            let mut value = HeaderValue::from_str(&encoded)
                .map_err(|_| Error::InvalidUrl("invalid system password header".to_owned()))?;
            value.set_sensitive(true);
            request = request.header("Systempassword", value);
        }
        // Send an explicit empty body (Content-Length: 0) on POST/PUT without payload.
        if let Some(body) = call.body {
            request = request.body(body);
        } else if call.method != Method::GET && call.method != Method::DELETE {
            request = request.header(CONTENT_LENGTH, "0").body(Vec::new());
        }

        tracing::debug!(method = %call.method, path = call.url.path(), has_body, "request to controller");
        let response = request.send().await.map_err(Error::from_reqwest)?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(Error::from_reqwest)?;
        tracing::debug!(
            method = %call.method,
            path = call.url.path(),
            status = status.as_u16(),
            bytes = bytes.len(),
            "response from controller"
        );
        if !status.is_success() {
            return Err(Error::from_http(status.as_u16(), &bytes));
        }
        Ok(bytes.to_vec())
    }
}

/// Decodes a JSON body; an empty body decodes like `null`.
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(serde_json::from_slice(b"null")?);
    }
    Ok(serde_json::from_slice(bytes)?)
}

/// Host as it appears in a URL: IPv6 addresses get brackets.
fn url_host(host: &str) -> Result<String> {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.is_empty() {
        return Err(Error::InvalidUrl("empty host".to_owned()));
    }
    let host = if trimmed.parse::<Ipv6Addr>().is_ok() {
        format!("[{trimmed}]")
    } else {
        trimmed.to_owned()
    };
    Url::parse(&format!("https://{host}/"))
        .map_err(|e| Error::InvalidUrl(format!("{host}: {e}")))?;
    Ok(host)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn client(host: &str) -> BshcClient {
        BshcClient::builder(host).build().unwrap()
    }

    #[test]
    fn segments_are_percent_encoded_but_colons_kept() {
        let c = client("192.0.2.10");
        let url = c
            .url(
                Port::Api,
                &[
                    "smarthome",
                    "devices",
                    "hdm:ZigBee:0011#2",
                    "services",
                    "a/b c",
                ],
            )
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://192.0.2.10:8444/smarthome/devices/hdm:ZigBee:0011%232/services/a%2Fb%20c"
        );
    }

    #[test]
    fn ports_map_to_controller_defaults() {
        let c = client("shc.local");
        assert_eq!(c.url(Port::Pairing, &["x"]).unwrap().port(), Some(8443));
        assert_eq!(c.url(Port::Api, &["x"]).unwrap().port(), Some(8444));
        assert_eq!(c.url(Port::Public, &["x"]).unwrap().port(), Some(8446));
    }

    #[test]
    fn ipv6_hosts_get_brackets() {
        let c = client("fe80::1");
        assert_eq!(
            c.url(Port::Api, &["a"]).unwrap().as_str(),
            "https://[fe80::1]:8444/a"
        );
        let c = client("[fe80::1]");
        assert_eq!(
            c.url(Port::Api, &["a"]).unwrap().as_str(),
            "https://[fe80::1]:8444/a"
        );
    }

    #[test]
    fn rejects_invalid_hosts() {
        assert!(matches!(
            BshcClient::builder("").build(),
            Err(Error::InvalidUrl(_))
        ));
        assert!(matches!(
            BshcClient::builder("a b").build(),
            Err(Error::InvalidUrl(_))
        ));
    }

    #[test]
    fn raw_paths_must_be_absolute() {
        let c = client("192.0.2.10");
        assert!(c.raw_url(Port::Api, "smarthome/rooms").is_err());
        assert!(c.raw_url(Port::Api, "//evil.example/x").is_err());
        assert_eq!(
            c.raw_url(Port::Api, "/smarthome/rooms?x=1")
                .unwrap()
                .as_str(),
            "https://192.0.2.10:8444/smarthome/rooms?x=1"
        );
    }

    #[test]
    fn empty_body_decodes_as_null() {
        assert_eq!(decode::<Value>(b"").unwrap(), Value::Null);
        decode::<()>(b" \n").unwrap();
        assert_eq!(decode::<Option<u8>>(b"").unwrap(), None);
        assert_eq!(decode::<Vec<u8>>(b"[1]").unwrap(), vec![1]);
    }

    #[tokio::test]
    async fn api_calls_without_certificate_fail_early() {
        let c = client("192.0.2.10");
        let err = c.get::<Value>(&["smarthome", "rooms"]).await.unwrap_err();
        assert!(matches!(err, Error::MissingClientCertificate), "{err:?}");
    }
}
