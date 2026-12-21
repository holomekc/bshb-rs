//! Python exceptions, defined in `bshb._errors`. All derive from `bshb.BshbError`.
//!
//! An [`Error`] becomes a lazy [`PyErr`]: only the message is kept, and Python builds the
//! exception when it is raised. So errors can be made on tokio workers without the GIL.

use bshb_hub::{ControllerError, HubError};
use pyo3::PyErr;
use pyo3::import_exception;

import_exception!(bshb._errors, CannotConnect);
import_exception!(bshb._errors, TlsError);
import_exception!(bshb._errors, NotPaired);
import_exception!(bshb._errors, PairingError);
import_exception!(bshb._errors, CommandError);
import_exception!(bshb._errors, InvalidCertificate);
import_exception!(bshb._errors, UsageError);

/// Same name as the Rust type, so in its own module.
mod controller {
    pyo3::import_exception!(bshb._errors, ControllerError);
}
use controller::ControllerError as PyControllerError;

/// A failure, turned into the matching Python exception.
#[derive(Debug, Clone)]
pub(crate) enum Error {
    Controller(ControllerError),
    /// Pairing failed after all attempts.
    Pairing(String),
    /// A command that cannot be executed; nothing was sent.
    Command(String),
    InvalidCertificate(String),
    /// Wrong use of the API.
    Usage(String),
}

impl From<ControllerError> for Error {
    fn from(error: ControllerError) -> Self {
        Self::Controller(error)
    }
}

impl From<HubError> for Error {
    fn from(error: HubError) -> Self {
        match error {
            HubError::UnknownEntity(_) | HubError::UnknownIssue(_) | HubError::Command(_) => {
                Self::Command(error.to_string())
            }
            HubError::Controller(error) => Self::Controller(error),
            HubError::Usage(message) => Self::Usage(message),
        }
    }
}

impl From<Error> for PyErr {
    fn from(error: Error) -> Self {
        match error {
            Error::Controller(error) => {
                let message = error.to_string();
                match error {
                    ControllerError::Unreachable(_) => CannotConnect::new_err(message),
                    ControllerError::Tls(_) => TlsError::new_err(message),
                    ControllerError::NotPaired(_) => NotPaired::new_err(message),
                    _ => PyControllerError::new_err(message),
                }
            }
            Error::Pairing(message) => PairingError::new_err(message),
            Error::Command(message) => CommandError::new_err(message),
            Error::InvalidCertificate(message) => InvalidCertificate::new_err(message),
            Error::Usage(message) => UsageError::new_err(message),
        }
    }
}
