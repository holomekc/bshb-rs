//! The boundary to the controller: REST requests and the event feed.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bosch_smart_home_bridge::{BshcClient, EventStream, PollItem};
use bshb_ha::Method;
use futures_core::Stream;
use serde_json::Value;

/// A boxed, sendable future.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Item of an [`EventFeed`].
#[derive(Debug, Clone, PartialEq)]
pub enum FeedItem {
    /// A (new) subscription: events may have been missed before it, refresh cached state.
    Subscribed,
    /// One event document, e.g. a `DeviceServiceData` with a new state.
    Event(Value),
    /// Subscribing or polling failed; the feed retries on its own.
    Error(ControllerError),
}

/// Endless stream of controller events.
pub trait EventFeed: Stream<Item = FeedItem> + Send + Unpin {
    /// Ends the subscription and waits for the controller's answer (best effort).
    fn close(self: Box<Self>) -> BoxFuture<'static, ()>;
}

/// What the hub needs from a controller. Paths are absolute (`/smarthome/devices`).
pub trait Controller: Send + Sync + fmt::Debug {
    /// `GET` a JSON document.
    fn get<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Value, ControllerError>>;

    /// `POST` or `PUT` with an optional JSON body; the response body is ignored.
    fn send<'a>(
        &'a self,
        method: Method,
        path: &'a str,
        body: Option<&'a Value>,
    ) -> BoxFuture<'a, Result<(), ControllerError>>;

    /// Subscribes to events. The first item is [`FeedItem::Subscribed`] once that worked.
    fn feed(&self) -> Box<dyn EventFeed>;
}

/// Why a request to the controller failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControllerError {
    /// No answer: connection refused, timeout, network failure.
    #[error("controller not reachable: {0}")]
    Unreachable(String),
    /// The TLS connection failed, e.g. the controller certificate is not trusted.
    #[error("TLS error: {0}")]
    Tls(String),
    /// The controller does not accept the client certificate: pair (again).
    #[error("client certificate not accepted by the controller: {0}")]
    NotPaired(String),
    /// The controller answered with an error status.
    #[error("controller responded with HTTP {status}{}", code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default())]
    Http {
        /// HTTP status code.
        status: u16,
        /// Error code of the controller, e.g. `ENTITY_NOT_FOUND`.
        code: Option<String>,
    },
    /// Certificate or key cannot be used, or the host is invalid.
    #[error("invalid configuration: {0}")]
    Config(String),
    /// The answer does not match the protocol.
    #[error("unexpected response from the controller: {0}")]
    Protocol(String),
}

impl From<bosch_smart_home_bridge::Error> for ControllerError {
    fn from(error: bosch_smart_home_bridge::Error) -> Self {
        use bosch_smart_home_bridge::Error as E;
        let message = error.to_string();
        match error {
            E::Http {
                status: 401 | 403, ..
            } => Self::NotPaired(message),
            E::Http { status, .. } => Self::Http {
                status,
                code: error.error_code().map(str::to_owned),
            },
            // The controller aborts the handshake with an alert when it does not know the
            // client certificate.
            E::Tls(rustls_error) => match rustls_error {
                rustls::Error::AlertReceived(_) => Self::NotPaired(message),
                _ => Self::Tls(message),
            },
            E::Timeout(_) | E::Transport(_) | E::Io(_) => Self::Unreachable(message),
            E::Certificate(_) | E::InvalidUrl(_) | E::MissingClientCertificate => {
                Self::Config(message)
            }
            _ => Self::Protocol(message),
        }
    }
}

/// [`Controller`] over a real [`BshcClient`].
#[derive(Debug, Clone)]
pub struct ShcController {
    client: BshcClient,
}

impl ShcController {
    pub fn new(client: BshcClient) -> Self {
        Self { client }
    }

    pub fn client(&self) -> &BshcClient {
        &self.client
    }
}

impl Controller for ShcController {
    fn get<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Value, ControllerError>> {
        Box::pin(async move {
            self.client
                .request::<Value>(bosch_smart_home_bridge::Method::GET, path, None::<&Value>)
                .await
                .map_err(ControllerError::from)
        })
    }

    fn send<'a>(
        &'a self,
        method: Method,
        path: &'a str,
        body: Option<&'a Value>,
    ) -> BoxFuture<'a, Result<(), ControllerError>> {
        let method = match method {
            Method::Post => bosch_smart_home_bridge::Method::POST,
            Method::Put => bosch_smart_home_bridge::Method::PUT,
            Method::Delete => bosch_smart_home_bridge::Method::DELETE,
        };
        Box::pin(async move {
            self.client
                .request::<Value>(method, path, body)
                .await
                .map(drop)
                .map_err(ControllerError::from)
        })
    }

    fn feed(&self) -> Box<dyn EventFeed> {
        Box::new(ShcFeed(self.client.events()))
    }
}

struct ShcFeed(EventStream);

impl Stream for ShcFeed {
    type Item = FeedItem;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<FeedItem>> {
        Pin::new(&mut self.0).poll_next(cx).map(|item| {
            item.map(|item| match item {
                PollItem::Subscribed { .. } => FeedItem::Subscribed,
                PollItem::Event(event) => FeedItem::Event(event),
                PollItem::Error(error) => FeedItem::Error(error.into()),
                // Future variants: nothing to apply.
                _ => FeedItem::Error(ControllerError::Protocol("unknown poll item".to_owned())),
            })
        })
    }
}

impl EventFeed for ShcFeed {
    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(self.0.close())
    }
}

#[cfg(test)]
mod tests {
    use bosch_smart_home_bridge::Error as E;

    use super::*;

    #[test]
    fn rejected_certificates_mean_not_paired() {
        let http = |status: u16, body: &[u8]| -> ControllerError {
            // Built through the public error type, as the client does.
            E::Http {
                status,
                shc: serde_json::from_slice(body).ok(),
                body: String::from_utf8_lossy(body).into_owned(),
            }
            .into()
        };
        assert!(matches!(http(401, b""), ControllerError::NotPaired(_)));
        assert!(matches!(http(403, b""), ControllerError::NotPaired(_)));
        assert_eq!(
            http(404, br#"{"errorCode":"ENTITY_NOT_FOUND"}"#),
            ControllerError::Http {
                status: 404,
                code: Some("ENTITY_NOT_FOUND".to_owned())
            }
        );
        assert_eq!(
            http(500, b"x").to_string(),
            "controller responded with HTTP 500"
        );
        let alert = E::Tls(rustls::Error::AlertReceived(
            rustls::AlertDescription::CertificateUnknown,
        ));
        assert!(matches!(
            ControllerError::from(alert),
            ControllerError::NotPaired(_)
        ));
        let untrusted = E::Tls(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        ));
        assert!(matches!(
            ControllerError::from(untrusted),
            ControllerError::Tls(_)
        ));
        assert!(matches!(
            ControllerError::from(E::MissingClientCertificate),
            ControllerError::Config(_)
        ));
        assert!(matches!(
            ControllerError::from(E::UnexpectedResponse("x".into())),
            ControllerError::Protocol(_)
        ));
    }
}
