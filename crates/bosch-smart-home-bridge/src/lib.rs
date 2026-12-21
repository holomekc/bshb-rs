//! Client for the local API of the Bosch Smart Home Controller.

mod cert;
mod error;

pub use cert::{CertificateOptions, ClientCertificate, KeyAlgorithm};
pub use error::{Error, Result, ShcError};
