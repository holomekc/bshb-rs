//! A live controller session: cached documents kept current by the event feed.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bshb_ha::{CommandError, HaCommand, HaValue};
use futures_util::StreamExt as _;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::controller::{Controller, ControllerError, FeedItem};
use crate::installation::{Applied, Documents, Installation, Snapshot};

/// Prefix of all API paths.
const API_ROOT: &str = "/smarthome";

/// Settings of a [`Hub`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubConfig {
    /// While the controller is unreachable, how often it is probed (the event feed retries
    /// on its own but only reports failures and events).
    pub probe_interval: Duration,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            probe_interval: Duration::from_secs(30),
        }
    }
}

/// What changed, delivered by the receiver of [`Hub::start`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// Unique ids of entities whose value or availability may have changed.
    pub changed: BTreeSet<String>,
    /// The snapshot is outdated: devices, scenarios or user-defined states changed.
    pub structure_changed: bool,
    /// All states were reloaded (after subscribing again): `changed` values are the current
    /// state, not new events.
    pub refreshed: bool,
    /// Whether the controller answers.
    pub online: bool,
    /// The last failure while offline.
    pub error: Option<ControllerError>,
}

impl Update {
    /// Folds a later update into this one.
    pub fn merge(&mut self, later: Self) {
        self.changed.extend(later.changed);
        self.structure_changed |= later.structure_changed;
        self.refreshed |= later.refreshed;
        self.online = later.online;
        self.error = later.error;
    }
}

/// Error of [`Hub::command`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum HubError {
    #[error("unknown entity {0}")]
    UnknownEntity(String),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    Controller(#[from] ControllerError),
    #[error("{0}")]
    Usage(String),
}

#[derive(Debug, Clone, Default)]
struct Status {
    online: bool,
    error: Option<ControllerError>,
}

#[derive(Debug)]
struct Shared {
    controller: Arc<dyn Controller>,
    config: HubConfig,
    installation: Mutex<Installation>,
    status: Mutex<Status>,
    closed: watch::Sender<bool>,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// A connected controller. Cheap to clone; clones share the session.
#[derive(Debug, Clone)]
pub struct Hub {
    shared: Arc<Shared>,
}

impl Hub {
    /// Loads all documents. Fails if the controller cannot be read (e.g. not paired).
    pub async fn connect(
        controller: Arc<dyn Controller>,
        config: HubConfig,
    ) -> Result<Self, ControllerError> {
        let documents = load(controller.as_ref()).await?;
        Ok(Self {
            shared: Arc::new(Shared {
                controller,
                config,
                installation: Mutex::new(Installation::new(documents)),
                status: Mutex::new(Status {
                    online: true,
                    error: None,
                }),
                closed: watch::Sender::new(false),
                task: Mutex::new(None),
            }),
        })
    }

    /// Starts following the event feed (in a task of the current Tokio runtime) and returns
    /// the updates. Can be started once.
    pub fn start(&self) -> Result<mpsc::UnboundedReceiver<Update>, HubError> {
        let mut task = lock(&self.shared.task);
        if task.is_some() || *self.shared.closed.borrow() {
            return Err(HubError::Usage(
                "the hub was started or closed already".to_owned(),
            ));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        *task = Some(tokio::spawn(run(self.shared.clone(), tx)));
        Ok(rx)
    }

    /// Asks the event feed to stop (unsubscribe) without waiting for it. Idempotent.
    pub fn stop(&self) {
        self.shared.closed.send_replace(true);
    }

    /// Stops the event feed (unsubscribes) and waits for it. Idempotent.
    pub async fn close(&self) {
        self.stop();
        let task = lock(&self.shared.task).take();
        if let Some(task) = task {
            let _ = task.await;
        }
        let mut status = lock(&self.shared.status);
        status.online = false;
    }

    pub fn controller_id(&self) -> String {
        lock(&self.shared.installation).controller_id().to_owned()
    }

    pub fn snapshot(&self) -> Snapshot {
        lock(&self.shared.installation).snapshot()
    }

    /// Current value of an entity; `None` for unknown unique ids.
    pub fn value(&self, unique_id: &str) -> Option<HaValue> {
        lock(&self.shared.installation).value(unique_id)
    }

    /// Whether the controller answers and the device is reachable.
    pub fn is_available(&self, device_id: &str) -> bool {
        self.online() && lock(&self.shared.installation).is_available(device_id)
    }

    pub fn online(&self) -> bool {
        lock(&self.shared.status).online
    }

    /// The last failure while offline.
    pub fn error(&self) -> Option<ControllerError> {
        lock(&self.shared.status).error.clone()
    }

    pub fn diagnostics(&self) -> Value {
        lock(&self.shared.installation).diagnostics()
    }

    /// Executes a Home Assistant command: sends the requests of [`bshb_ha::command`] in
    /// order. The new state arrives through the event feed.
    pub async fn command(&self, unique_id: &str, command: &HaCommand) -> Result<(), HubError> {
        let requests = {
            let installation = lock(&self.shared.installation);
            let entity = installation
                .entity(unique_id)
                .ok_or_else(|| HubError::UnknownEntity(unique_id.to_owned()))?;
            bshb_ha::command(entity, command)?
        };
        for request in requests {
            let path = format!("{API_ROOT}{}", request.path());
            tracing::debug!(method = request.method().as_str(), %path, "sending command");
            self.shared
                .controller
                .send(request.method(), &path, request.body())
                .await?;
        }
        Ok(())
    }
}

/// Loads the documents the installation is built from.
async fn load(controller: &dyn Controller) -> Result<Documents, ControllerError> {
    let list = |path: &'static str| async move {
        match controller.get(path).await? {
            Value::Array(items) => Ok(items),
            Value::Null => Ok(Vec::new()),
            other => Err(ControllerError::Protocol(format!(
                "{path} is not a list: {}",
                kind(&other)
            ))),
        }
    };
    let (devices, services, rooms, scenarios, user_defined_states) = tokio::try_join!(
        list("/smarthome/devices"),
        list("/smarthome/services"),
        list("/smarthome/rooms"),
        list("/smarthome/scenarios"),
        list("/smarthome/userdefinedstates"),
    )?;
    // Only the software version comes from here.
    let information = controller.get("/smarthome/information").await.ok();
    Ok(Documents {
        information,
        devices,
        services,
        rooms,
        scenarios,
        user_defined_states,
    })
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Follows the feed until the hub is closed.
async fn run(shared: Arc<Shared>, tx: mpsc::UnboundedSender<Update>) {
    let mut feed = shared.controller.feed();
    let mut closed = shared.closed.subscribe();
    loop {
        let offline = !lock(&shared.status).online;
        let item = tokio::select! {
            _ = closed.wait_for(|closed| *closed) => break,
            item = feed.next() => item,
            () = tokio::time::sleep(shared.config.probe_interval), if offline => {
                Some(FeedItem::Subscribed)
            }
        };
        let update = match item {
            None => break,
            Some(FeedItem::Subscribed) => refresh(&shared).await,
            Some(FeedItem::Event(event)) => {
                let applied = lock(&shared.installation).apply(&event);
                set_status(&shared, applied, None)
            }
            Some(FeedItem::Error(error)) => {
                tracing::debug!(%error, "event feed failed");
                set_status(&shared, Applied::default(), Some(error))
            }
        };
        if let Some(update) = update {
            // The receiver may be gone; the hub keeps its state current anyway.
            let _ = tx.send(update);
        }
    }
    feed.close().await;
}

/// Reloads everything after a (re)subscription or a successful probe.
async fn refresh(shared: &Shared) -> Option<Update> {
    match load(shared.controller.as_ref()).await {
        Ok(documents) => {
            let applied = lock(&shared.installation).replace(documents);
            set_status(shared, applied, None).map(|update| Update {
                refreshed: true,
                ..update
            })
        }
        Err(error) => set_status(shared, Applied::default(), Some(error)),
    }
}

/// Records online state and error; returns the update to deliver, if anything changed.
///
/// Logs only after releasing the lock: a log subscriber may block (Python logging waits for
/// the interpreter lock, which a caller of [`Hub::online`] may hold while waiting for this one).
fn set_status(shared: &Shared, applied: Applied, error: Option<ControllerError>) -> Option<Update> {
    let online = error.is_none();
    let (was_online, status_changed) = {
        let mut status = lock(&shared.status);
        let was_online = status.online;
        let status_changed = was_online != online || status.error != error;
        status.online = online;
        status.error.clone_from(&error);
        (was_online, status_changed)
    };
    if was_online && !online {
        tracing::info!(error = ?error.as_ref().map(ToString::to_string), "controller unavailable");
    } else if !was_online && online {
        tracing::info!("controller available again");
    }
    (status_changed || !applied.is_empty()).then_some(Update {
        changed: applied.changed,
        structure_changed: applied.structure_changed,
        refreshed: false,
        online,
        error,
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
