//! `bshb.testing.FakeController`: an in-memory controller for tests.
//!
//! A fake registers itself under a host ending in `.invalid` (RFC 6761: never resolves), and
//! `public_information`, `pair` and `Hub.connect` talk to it instead of the network. So tests
//! of the integration run the real library end to end.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use bshb_hub::ControllerError;
use bshb_hub::Documents;
use bshb_hub::testing::FakeController as Fake;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::convert::{from_py, to_py};
use crate::errors::Error;

/// Hosts of fakes end with this (RFC 6761).
const FAKE_SUFFIX: &str = ".invalid";

fn registry() -> MutexGuard<'static, HashMap<String, Fake>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Fake>>> = OnceLock::new();
    REGISTRY
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The fake registered for `host`, if `host` is a fake host. A fake host without fake is
/// unreachable.
pub(crate) fn lookup(host: &str) -> Option<Result<Fake, Error>> {
    if !host.to_ascii_lowercase().ends_with(FAKE_SUFFIX) {
        return None;
    }
    Some(registry().get(host).cloned().ok_or_else(|| {
        Error::Controller(ControllerError::Unreachable(format!(
            "no fake controller at {host}"
        )))
    }))
}

/// An in-memory controller, reachable as `host` (must end in `.invalid`).
#[pyclass(frozen, module = "bshb.testing")]
#[derive(Debug)]
pub struct FakeController {
    host: String,
    fake: Fake,
}

#[pymethods]
impl FakeController {
    /// Serves `installation`: a dict with `devices`, `services`, `rooms` and optionally
    /// `scenarios`, `userdefinedstates`, `information` and `system` (system source paths
    /// such as `/messages` and their documents; others answer 404). Replaces a fake of the
    /// same host.
    #[new]
    fn new(host: String, installation: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !host.to_ascii_lowercase().ends_with(FAKE_SUFFIX) {
            return Err(PyValueError::new_err(format!(
                "fake hosts must end in {FAKE_SUFFIX}"
            )));
        }
        let fake = Fake::new(Documents::from_value(&from_py(installation)?));
        registry().insert(host.clone(), fake.clone());
        Ok(Self { host, fake })
    }

    #[getter]
    fn host(&self) -> &str {
        &self.host
    }

    /// Makes the host unreachable again.
    fn remove(&self) {
        let mut registry = registry();
        if registry.get(&self.host).is_some_and(|f| f.same(&self.fake)) {
            registry.remove(&self.host);
        }
    }

    /// The public information document (`macAddress`, `shcGeneration`, …).
    fn set_public_information(&self, information: &Bound<'_, PyAny>) -> PyResult<()> {
        self.fake.set_public_information(from_py(information)?);
        Ok(())
    }

    /// The system password pairing expects, and how many attempts fail before the button
    /// counts as pressed.
    fn set_pairing(&self, system_password: &str, presses_needed: u32) {
        self.fake.set_pairing(system_password, presses_needed);
    }

    fn set_reachable(&self, reachable: bool) {
        self.fake.set_reachable(reachable);
    }

    fn set_paired(&self, paired: bool) {
        self.fake.set_paired(paired);
    }

    #[getter]
    fn paired(&self) -> bool {
        self.fake.is_paired()
    }

    /// Whether state changes sent by commands are applied and pushed back as events.
    fn set_apply_commands(&self, apply: bool) {
        self.fake.set_apply_commands(apply);
    }

    /// Applies an event document and pushes it to every subscription.
    fn push_event(&self, event: &Bound<'_, PyAny>) -> PyResult<()> {
        self.fake.push_event(from_py(event)?);
        Ok(())
    }

    /// Fails the current poll of every subscription (the controller stays reachable).
    fn push_error(&self, message: &str) {
        self.fake
            .push_error(ControllerError::Unreachable(message.to_owned()));
    }

    /// Tells every subscription it subscribed anew, as after a controller restart.
    fn resubscribe(&self) {
        self.fake.resubscribe();
    }

    /// Changes a service state silently (seen with the next refresh).
    fn set_service_state(
        &self,
        device_id: &str,
        service_id: &str,
        state: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        self.fake
            .set_service_state(device_id, service_id, from_py(state)?);
        Ok(())
    }

    /// `POST`/`PUT`/`DELETE` requests received, as dicts with `method`, `path` and `body`.
    fn requests(&self, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        self.fake
            .requests()
            .into_iter()
            .map(|r| {
                let value = serde_json::json!({
                    "method": r.method.as_str(),
                    "path": r.path,
                    "body": r.body,
                });
                to_py(py, &value)
            })
            .collect()
    }

    fn clear_requests(&self) {
        self.fake.clear_requests();
    }

    /// Number of active subscriptions.
    fn subscribers(&self) -> usize {
        self.fake.subscribers()
    }

    fn __repr__(&self) -> String {
        format!("FakeController(host={:?})", self.host)
    }
}

/// `public_information` of a fake.
pub(crate) fn public_information(fake: &Fake) -> Result<serde_json::Value, Error> {
    fake.public_information().map_err(Error::from)
}

/// `pair` with a fake.
pub(crate) async fn pair(
    fake: &Fake,
    system_password: &str,
    attempts: u32,
    delay: Duration,
) -> Result<(), Error> {
    fake.pair(system_password, attempts, delay)
        .await
        .map_err(|e| match e {
            ControllerError::Unreachable(_) | ControllerError::Tls(_) => Error::Controller(e),
            other => Error::Pairing(other.to_string()),
        })
}
