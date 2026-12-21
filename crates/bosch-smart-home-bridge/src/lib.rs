//! Client for the local API of the Bosch Smart Home Controller (SHC).
//!
//! - [`ClientCertificate`]: generate or load the client certificate and key (PEM).
//! - [`BshcClient::pair`]: register the certificate at the controller (press its button).
//! - [`BshcClient`]: typed REST methods over mutual TLS, plus
//!   [`request`](BshcClient::request) for everything else.
//! - [`BshcClient::events`]: endless [`Stream`](futures_core::Stream) of controller events
//!   via long polling, with automatic resubscribe and backoff.
//!
//! Responses are decoded into any `serde` type; use `serde_json::Value` for raw JSON.
//! How the controller certificate is verified is described in [`tls`].
//!
//! ```no_run
//! # async fn run() -> bosch_smart_home_bridge::Result<()> {
//! use bosch_smart_home_bridge::{BshcClient, ClientCertificate, Pairing, PollItem, generate_identifier};
//! use futures_util::StreamExt as _;
//! use serde_json::Value;
//!
//! let certificate = ClientCertificate::generate()?;
//! let client = BshcClient::builder("192.0.2.10").client_certificate(certificate.clone()).build()?;
//! client.pair_if_needed(&Pairing::new("My Bridge", generate_identifier(), "system password")).await?;
//! // persist certificate.certificate_pem() and certificate.private_key_pem()
//!
//! let devices: Value = client.devices().await?;
//! let mut events = client.events();
//! while let Some(item) = events.next().await {
//!     if let PollItem::Event(event) = item {
//!         println!("{event}");
//!     }
//! }
//! # Ok(()) }
//! ```

mod api;
mod cert;
mod client;
mod error;
mod pairing;
mod polling;
pub mod tls;

pub use cert::{CertificateOptions, ClientCertificate, KeyAlgorithm};
pub use client::{
    BshcClient, BshcClientBuilder, DEFAULT_API_VERSION, DEFAULT_REQUEST_TIMEOUT, Ports,
};
pub use error::{Error, Result, ShcError};
pub use pairing::{Pairing, PairingResponse, generate_identifier};
pub use polling::{EventStream, LongPollConfig, PollItem};
pub use reqwest::Method;
pub use tls::{BOSCH_SHC_ROOT_CA_PEM, ServerVerification};
