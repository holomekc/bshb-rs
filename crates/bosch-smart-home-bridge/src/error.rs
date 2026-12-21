//! Error type of the client.

use std::error::Error as StdError;
use std::fmt;

use serde::Deserialize;
use serde_json::{Map, Value};

/// Result alias with the crate [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors returned by the client.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The controller answered with a non-success HTTP status.
    ///
    /// `shc` holds the decoded error body if the controller sent one
    /// (`@type: JsonRestExceptionResponseEntity`).
    #[error("controller responded with HTTP {status}{}", ShcErrorSuffix(shc.as_ref()))]
    Http {
        /// HTTP status code.
        status: u16,
        /// Decoded controller error body, if any.
        shc: Option<ShcError>,
        /// Raw response body (lossy UTF-8).
        body: String,
    },
    /// The controller answered a JSON-RPC call (long polling) with an error object.
    #[error("JSON-RPC error {code}: {message}")]
    JsonRpc {
        /// JSON-RPC error code, e.g. `-32001` for an unknown poll id.
        code: i64,
        /// Error message of the controller.
        message: String,
    },
    /// TLS failure, e.g. the controller certificate is not trusted or the client
    /// certificate was rejected.
    #[error("TLS error: {0}")]
    Tls(#[source] rustls::Error),
    /// The request did not complete in time.
    #[error("request to the controller timed out")]
    Timeout(#[source] reqwest::Error),
    /// Connection or protocol failure below HTTP.
    #[error("transport error: {0}")]
    Transport(#[source] reqwest::Error),
    /// Local I/O failure, e.g. reading certificate files.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A body could not be encoded or decoded as JSON.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Certificate or key material could not be generated or parsed.
    #[error("certificate error: {0}")]
    Certificate(String),
    /// The host or a request path cannot be turned into a valid URL.
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    /// The call needs a client certificate but the client was built without one.
    #[error("no client certificate configured")]
    MissingClientCertificate,
    /// The controller sent a response that does not match the protocol.
    #[error("unexpected response from the controller: {0}")]
    UnexpectedResponse(String),
}

impl Error {
    /// The controller error code (`errorCode`) if this is an HTTP error with a decoded body.
    pub fn error_code(&self) -> Option<&str> {
        match self {
            Self::Http { shc: Some(shc), .. } => Some(shc.error_code.as_str()),
            _ => None,
        }
    }

    /// The HTTP status if this is an HTTP error.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Classifies a `reqwest` error: timeouts, TLS failures and other transport errors.
    pub(crate) fn from_reqwest(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::Timeout(error);
        }
        if let Some(tls) = find_rustls_error(&error) {
            return Self::Tls(tls.clone());
        }
        Self::Transport(error)
    }

    /// Builds an HTTP error from status and body, decoding the controller error body.
    pub(crate) fn from_http(status: u16, body: &[u8]) -> Self {
        let shc = serde_json::from_slice::<ShcError>(body).ok();
        Self::Http {
            status,
            shc,
            body: String::from_utf8_lossy(body).into_owned(),
        }
    }
}

/// Walks the source chain, including the payload of `std::io::Error` (whose `source()`
/// skips the wrapped error), looking for a `rustls::Error`.
fn find_rustls_error<'a>(error: &'a (dyn StdError + 'static)) -> Option<&'a rustls::Error> {
    let mut current: Option<&'a (dyn StdError + 'static)> = Some(error);
    while let Some(err) = current {
        if let Some(tls) = err.downcast_ref::<rustls::Error>() {
            return Some(tls);
        }
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && let Some(inner) = io.get_ref()
            && let Some(tls) = find_rustls_error(inner)
        {
            return Some(tls);
        }
        current = err.source();
    }
    None
}

/// Error body of the controller (`@type: JsonRestExceptionResponseEntity`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ShcError {
    /// Error code, e.g. `ENTITY_NOT_FOUND`.
    #[serde(rename = "errorCode")]
    pub error_code: String,
    /// HTTP status repeated by the controller, if present.
    #[serde(rename = "statusCode", default)]
    pub status_code: Option<u16>,
    /// All other fields of the body (including `@type`).
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

struct ShcErrorSuffix<'a>(Option<&'a ShcError>);

impl fmt::Display for ShcErrorSuffix<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(shc) => write!(f, " ({})", shc.error_code),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_error_decodes_controller_error_body() {
        let body = br#"{"@type":"JsonRestExceptionResponseEntity","errorCode":"ENTITY_NOT_FOUND","statusCode":404}"#;
        let err = Error::from_http(404, body);
        assert_eq!(err.status(), Some(404));
        assert_eq!(err.error_code(), Some("ENTITY_NOT_FOUND"));
        let Error::Http { shc: Some(shc), .. } = &err else {
            panic!("expected decoded error body, got {err:?}");
        };
        assert_eq!(shc.status_code, Some(404));
        assert_eq!(
            shc.other.get("@type"),
            Some(&Value::from("JsonRestExceptionResponseEntity"))
        );
        assert_eq!(
            err.to_string(),
            "controller responded with HTTP 404 (ENTITY_NOT_FOUND)"
        );
    }

    #[test]
    fn http_error_keeps_non_json_body() {
        let err = Error::from_http(503, b"starting");
        assert_eq!(err.error_code(), None);
        let Error::Http { body, shc, .. } = &err else {
            panic!("expected HTTP error");
        };
        assert_eq!(body, "starting");
        assert!(shc.is_none());
        assert_eq!(err.to_string(), "controller responded with HTTP 503");
    }

    #[test]
    fn finds_rustls_error_wrapped_in_io_error() {
        let tls = rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer);
        let io = std::io::Error::other(tls);
        let found = find_rustls_error(&io);
        assert!(matches!(
            found,
            Some(rustls::Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer
            ))
        ));
    }
}
