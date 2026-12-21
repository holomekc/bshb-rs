//! Client for the local API of the Bosch Smart Home Controller.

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
