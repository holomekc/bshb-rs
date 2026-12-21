//! The client certificate the controller knows this client by.

use bosch_smart_home_bridge::ClientCertificate;
use pyo3::prelude::*;
use pyo3_async_runtimes::tokio::future_into_py;

use crate::errors::Error;

/// A client certificate with its private key, both PEM. Store both: the controller accepts
/// only the certificate it was paired with.
#[pyclass(frozen, module = "bshb", eq)]
#[derive(Clone, PartialEq, Eq)]
pub struct Certificate {
    pub(crate) inner: ClientCertificate,
}

impl std::fmt::Debug for Certificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Certificate").finish_non_exhaustive()
    }
}

#[pymethods]
impl Certificate {
    /// Loads a certificate and its key (PEM). Raises `InvalidCertificate` if they cannot be
    /// parsed.
    #[new]
    fn new(certificate_pem: &str, private_key_pem: &str) -> PyResult<Self> {
        ClientCertificate::from_pem(certificate_pem, private_key_pem)
            .map(|inner| Self { inner })
            .map_err(|e| Error::InvalidCertificate(e.to_string()).into())
    }

    #[getter]
    fn certificate_pem(&self) -> &str {
        self.inner.certificate_pem()
    }

    #[getter]
    fn private_key_pem(&self) -> &str {
        self.inner.private_key_pem()
    }

    #[expect(clippy::unused_self, reason = "a Python method")]
    fn __repr__(&self) -> &'static str {
        "Certificate(...)"
    }
}

/// Generates a new self-signed client certificate (runs off the event loop).
#[pyfunction]
pub(crate) fn generate_certificate(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    future_into_py(py, async move {
        let generated = tokio::task::spawn_blocking(ClientCertificate::generate)
            .await
            .map_err(|e| Error::Usage(format!("certificate generation failed: {e}")))?;
        generated
            .map(|inner| Certificate { inner })
            .map_err(|e| Error::InvalidCertificate(e.to_string()).into())
    })
}
