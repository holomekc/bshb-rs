//! `Hub`: one controller session, owned by Rust and driven from asyncio.
//!
//! The session (event feed, cached documents) lives in a tokio task; Python only awaits
//! answers from it. A cancelled await stops the waiting, never the session. Closing is
//! explicit (`close`); a `Hub` that is dropped stops its feed as well.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bosch_smart_home_bridge::{
    BshcClient, ClientCertificate, Pairing, ServerVerification, generate_identifier,
};
use bshb_ha::HaCommand;
use bshb_hub::{Controller, ControllerError, Hub as Inner, HubConfig, ShcController};
use pyo3::exceptions::PyStopAsyncIteration;
use pyo3::prelude::*;
use pyo3_async_runtimes::tokio::{future_into_py, get_runtime};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use crate::certificate::Certificate;
use crate::convert::{from_py, to_py, value_to_py};
use crate::errors::Error;
use crate::testing;

/// How long `close` waits for the controller to confirm the unsubscription.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);

fn seconds(value: f64, name: &str) -> PyResult<Duration> {
    Duration::try_from_secs_f64(value)
        .map_err(|_| Error::Usage(format!("{name} must be a non-negative number")).into())
}

fn client(
    host: &str,
    certificate: Option<ClientCertificate>,
    verify_certificate: bool,
    timeout: Duration,
) -> Result<BshcClient, Error> {
    let mut builder = BshcClient::builder(host)
        .request_timeout(timeout)
        .connect_timeout(timeout);
    if !verify_certificate {
        builder = builder.server_verification(ServerVerification::Insecure);
    }
    if let Some(certificate) = certificate {
        builder = builder.client_certificate(certificate);
    }
    builder
        .build()
        .map_err(|e| Error::Controller(ControllerError::from(e)))
}

/// The public information of the controller at `host` (no pairing needed): a dict with
/// `macAddress`, `shcGeneration`, `softwareUpdateState`, …
#[pyfunction]
#[pyo3(signature = (host, *, verify_certificate = true, timeout = 10.0))]
pub(crate) fn public_information(
    py: Python<'_>,
    host: String,
    verify_certificate: bool,
    timeout: f64,
) -> PyResult<Bound<'_, PyAny>> {
    let timeout = seconds(timeout, "timeout")?;
    let fake = testing::lookup(&host);
    future_into_py(py, async move {
        let value = match fake {
            Some(fake) => testing::public_information(&fake?)?,
            None => client(&host, None, verify_certificate, timeout)?
                .public_information::<Value>()
                .await
                .map_err(|e| Error::Controller(e.into()))?,
        };
        Python::attach(|py| to_py(py, &value))
    })
}

/// Registers `certificate` with the controller. The user has to press the button on the
/// controller; until then, attempts fail and are repeated every `delay` seconds.
#[pyfunction]
#[pyo3(signature = (
    host,
    certificate,
    system_password,
    *,
    name = "Home Assistant",
    identifier = None,
    attempts = 24,
    delay = 5.0,
    verify_certificate = true,
    timeout = 10.0,
))]
#[expect(clippy::too_many_arguments, reason = "keyword arguments in Python")]
pub(crate) fn pair<'py>(
    py: Python<'py>,
    host: String,
    certificate: &Bound<'py, Certificate>,
    system_password: String,
    name: &str,
    identifier: Option<String>,
    attempts: u32,
    delay: f64,
    verify_certificate: bool,
    timeout: f64,
) -> PyResult<Bound<'py, PyAny>> {
    let delay = seconds(delay, "delay")?;
    let timeout = seconds(timeout, "timeout")?;
    let certificate = certificate.get().inner.clone();
    let name = name.to_owned();
    let fake = testing::lookup(&host);
    future_into_py(py, async move {
        if let Some(fake) = fake {
            return Ok(testing::pair(&fake?, &system_password, attempts, delay).await?);
        }
        let client = client(&host, Some(certificate), verify_certificate, timeout)?;
        let identifier = identifier.unwrap_or_else(generate_identifier);
        let pairing = Pairing::new(name, identifier, system_password)
            .attempts(attempts)
            .delay(delay);
        match client.pair(&pairing).await {
            Ok(_) => Ok(()),
            Err(e) => Err(match ControllerError::from(e) {
                error @ (ControllerError::Unreachable(_) | ControllerError::Tls(_)) => {
                    Error::Controller(error)
                }
                error => Error::Pairing(error.to_string()),
            }
            .into()),
        }
    })
}

/// A connected controller.
#[pyclass(frozen, module = "bshb")]
pub struct Hub {
    inner: Inner,
    started: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").finish_non_exhaustive()
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.inner.stop();
    }
}

#[pymethods]
impl Hub {
    /// Connects and loads devices, services, rooms, scenarios, user-defined states and the
    /// controller's system features.
    #[staticmethod]
    #[pyo3(signature = (host, certificate, *, verify_certificate = true, timeout = 10.0, probe_interval = 30.0))]
    fn connect<'py>(
        py: Python<'py>,
        host: String,
        certificate: &Bound<'py, Certificate>,
        verify_certificate: bool,
        timeout: f64,
        probe_interval: f64,
    ) -> PyResult<Bound<'py, PyAny>> {
        let timeout = seconds(timeout, "timeout")?;
        let config = HubConfig {
            probe_interval: seconds(probe_interval, "probe_interval")?,
            ..HubConfig::default()
        };
        let certificate = certificate.get().inner.clone();
        let fake = testing::lookup(&host);
        future_into_py(py, async move {
            let controller: Arc<dyn Controller> = match fake {
                Some(fake) => Arc::new(fake?),
                None => Arc::new(ShcController::new(client(
                    &host,
                    Some(certificate),
                    verify_certificate,
                    timeout,
                )?)),
            };
            let inner = Inner::connect(controller, config)
                .await
                .map_err(Error::from)?;
            Ok(Hub {
                inner,
                started: std::sync::atomic::AtomicBool::new(false),
            })
        })
    }

    /// Device id of the controller.
    #[getter]
    fn controller_id(&self, py: Python<'_>) -> String {
        py.detach(|| self.inner.controller_id())
    }

    /// Whether the controller answers.
    #[getter]
    fn online(&self, py: Python<'_>) -> bool {
        py.detach(|| self.inner.online())
    }

    /// The last failure while offline.
    #[getter]
    fn last_error(&self, py: Python<'_>) -> Option<String> {
        py.detach(|| self.inner.error().map(|e| e.to_string()))
    }

    /// Whether the controller rejected the client certificate (pair again).
    #[getter]
    fn not_paired(&self, py: Python<'_>) -> bool {
        py.detach(|| matches!(self.inner.error(), Some(ControllerError::NotPaired(_))))
    }

    /// The controller device, the devices with entities and all entity descriptions.
    fn snapshot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let value = py
            .detach(|| serde_json::to_value(self.inner.snapshot()))
            .map_err(|e| Error::Usage(e.to_string()))?;
        to_py(py, &value)
    }

    /// The current value of an entity: `None` (unknown), `bool`, `float`, `str` or `dict`.
    fn value(&self, py: Python<'_>, unique_id: &str) -> PyResult<Py<PyAny>> {
        match py.detach(|| self.inner.value(unique_id)) {
            Some(value) => value_to_py(py, &value),
            None => Ok(py.None()),
        }
    }

    /// Whether the controller answers and the device is reachable.
    fn available(&self, py: Python<'_>, device_id: &str) -> bool {
        py.detach(|| self.inner.is_available(device_id))
    }

    /// Extra state attributes of an entity (empty when it has none); `None` for unknown
    /// unique ids.
    fn attributes(&self, py: Python<'_>, unique_id: &str) -> PyResult<Py<PyAny>> {
        match py.detach(|| self.inner.attributes(unique_id)) {
            Some(attributes) => to_py(py, &Value::Object(attributes)),
            None => Ok(py.None()),
        }
    }

    /// Controller messages as Home Assistant repair issues: dicts with `id`,
    /// `translation_key`, `translation_placeholders` and `severity`.
    fn repair_issues(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let issues: Vec<Value> = py
            .detach(|| self.inner.repair_issues())
            .into_iter()
            .map(|issue| {
                json!({
                    "id": issue.id,
                    "translation_key": issue.translation_key,
                    "translation_placeholders": issue.translation_placeholders,
                    "severity": issue.severity,
                })
            })
            .collect();
        to_py(py, &Value::Array(issues))
    }

    /// Fixes (dismisses) a repair issue: deletes its message on the controller.
    fn fix_issue<'py>(&self, py: Python<'py>, issue_id: String) -> PyResult<Bound<'py, PyAny>> {
        let inner = self.inner.clone();
        future_into_py(py, async move {
            inner
                .fix_issue(&issue_id)
                .await
                .map_err(|e| Error::from(e).into())
        })
    }

    /// Device triggers of a device: dicts with `entity` (unique id of the event entity that
    /// fires it), `type`, `subtype` and `event_type`.
    fn device_triggers(&self, py: Python<'_>, device_id: &str) -> PyResult<Py<PyAny>> {
        let triggers: Vec<Value> = py
            .detach(|| self.inner.device_triggers(device_id))
            .into_iter()
            .map(|(entity, trigger)| {
                json!({
                    "entity": entity,
                    "type": trigger.trigger_type,
                    "subtype": trigger.subtype,
                    "event_type": trigger.event_type,
                })
            })
            .collect();
        to_py(py, &Value::Array(triggers))
    }

    /// Executes a command, e.g. `{"command": "turn_on"}` or
    /// `{"command": "set_temperature", "value": 21.5}`. The new state arrives as update.
    fn command<'py>(
        &self,
        py: Python<'py>,
        unique_id: String,
        command: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let command: HaCommand = serde_json::from_value(from_py(command)?)
            .map_err(|e| Error::Command(format!("invalid command: {e}")))?;
        let inner = self.inner.clone();
        future_into_py(py, async move {
            inner
                .command(&unique_id, &command)
                .await
                .map_err(|e| Error::from(e).into())
        })
    }

    /// Starts following the controller's events; iterate the result for updates. Can be
    /// called once.
    fn updates(&self) -> PyResult<UpdateStream> {
        if self.started.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Err(Error::Usage("updates() can be called once".to_owned()).into());
        }
        let receiver = {
            let _guard = get_runtime().enter();
            self.inner.start().map_err(Error::from)?
        };
        Ok(UpdateStream {
            receiver: Arc::new(AsyncMutex::new(receiver)),
        })
    }

    /// Unsubscribes and ends the update stream.
    fn close<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let inner = self.inner.clone();
        future_into_py(py, async move {
            // Timing out is fine: the task finishes the close on its own.
            let _ = tokio::time::timeout(CLOSE_TIMEOUT, inner.close()).await;
            Ok(())
        })
    }

    /// Devices, service states and entity values without ids or serial numbers.
    fn diagnostics(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let diagnostics = py.detach(|| self.inner.diagnostics());
        to_py(py, &diagnostics)
    }

    fn __repr__(&self, py: Python<'_>) -> String {
        format!("Hub(online={})", self.online(py))
    }
}

/// What changed since the previous update.
#[pyclass(frozen, module = "bshb", get_all)]
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags read from Python"
)]
pub struct Update {
    /// Unique ids of entities whose value or availability may have changed.
    changed: BTreeSet<String>,
    /// Devices, scenarios or user-defined states were added, removed or renamed: take a
    /// new snapshot (reload).
    structure_changed: bool,
    /// All states were reloaded (after subscribing again): changed values are the current
    /// state, not new events.
    refreshed: bool,
    online: bool,
    error: Option<String>,
    /// The controller rejected the client certificate (pair again).
    not_paired: bool,
}

#[pymethods]
impl Update {
    fn __repr__(&self) -> String {
        format!(
            "Update(changed={}, structure_changed={}, refreshed={}, online={}, error={:?})",
            self.changed.len(),
            self.structure_changed,
            self.refreshed,
            self.online,
            self.error
        )
    }
}

impl From<bshb_hub::Update> for Update {
    fn from(update: bshb_hub::Update) -> Self {
        Self {
            changed: update.changed,
            structure_changed: update.structure_changed,
            refreshed: update.refreshed,
            online: update.online,
            not_paired: matches!(update.error, Some(ControllerError::NotPaired(_))),
            error: update.error.map(|e| e.to_string()),
        }
    }
}

/// The async iterator returned by `Hub.updates()`. Updates that queued up while nobody was
/// waiting are merged into one.
#[pyclass(frozen, module = "bshb")]
pub struct UpdateStream {
    receiver: Arc<AsyncMutex<mpsc::UnboundedReceiver<bshb_hub::Update>>>,
}

impl std::fmt::Debug for UpdateStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateStream").finish_non_exhaustive()
    }
}

#[pymethods]
impl UpdateStream {
    fn __aiter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __anext__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let receiver = self.receiver.clone();
        future_into_py(py, async move {
            let mut receiver = receiver.lock().await;
            let Some(mut update) = receiver.recv().await else {
                return Err(PyStopAsyncIteration::new_err(()));
            };
            while let Ok(later) = receiver.try_recv() {
                update.merge(later);
            }
            Ok(Update::from(update))
        })
    }
}
