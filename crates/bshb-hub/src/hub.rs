//! A live controller session: cached documents kept current by the event feed.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bshb_ha::{Command, CommandError, DeviceTrigger, HaCommand, HaValue, RepairIssue};
use futures_util::StreamExt as _;
use futures_util::future::join_all;
use serde_json::{Map, Value};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;

use crate::clock::now_millis;
use crate::controller::{Controller, ControllerError, FeedItem};
use crate::installation::{Applied, Documents, Installation, Snapshot};

/// Lower bound of [`HubConfig::system_refresh_interval`].
const MIN_SYSTEM_REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// Prefix of all API paths.
const API_ROOT: &str = "/smarthome";

/// Settings of a [`Hub`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubConfig {
    /// While the controller is unreachable, how often it is probed (the event feed retries
    /// on its own but only reports failures and events).
    pub probe_interval: Duration,
    /// How often system sources without events of their own (not
    /// [`live`](bshb_ha::SystemSource::live)) and the per-device sources
    /// ([`device_sources`](bshb_ha::device_sources)) are re-read; at least once a second.
    pub system_refresh_interval: Duration,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            probe_interval: Duration::from_secs(30),
            system_refresh_interval: Duration::from_secs(300),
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
    #[error("unknown repair issue {0}")]
    UnknownIssue(String),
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
    /// Non-live system sources written by commands, to re-read at once (no event follows).
    written: Mutex<BTreeSet<&'static str>>,
    written_notify: Notify,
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
        let (documents, _) = load(controller.as_ref()).await?;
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
                written: Mutex::new(BTreeSet::new()),
                written_notify: Notify::new(),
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

    /// Extra state attributes of an entity (empty when it has none); `None` for unknown
    /// unique ids.
    pub fn attributes(&self, unique_id: &str) -> Option<Map<String, Value>> {
        lock(&self.shared.installation).attributes(unique_id)
    }

    /// Controller messages as Home Assistant repair issues.
    pub fn repair_issues(&self) -> Vec<RepairIssue> {
        lock(&self.shared.installation).repair_issues()
    }

    /// Device triggers of a device: `(unique id of the event entity, trigger)`.
    pub fn device_triggers(&self, device_id: &str) -> Vec<(String, DeviceTrigger)> {
        lock(&self.shared.installation).device_triggers(device_id)
    }

    /// Executes a Home Assistant command: sends the requests of
    /// [`SystemStates::command`](bshb_ha::SystemStates::command) in order. The new state
    /// arrives through the event feed; system sources without events that the requests wrote
    /// are re-read right away.
    pub async fn command(&self, unique_id: &str, command: &HaCommand) -> Result<(), HubError> {
        let requests = lock(&self.shared.installation)
            .command(unique_id, command)
            .ok_or_else(|| HubError::UnknownEntity(unique_id.to_owned()))??;
        let written = written_sources(&requests);
        self.send(requests).await?;
        if !written.is_empty() {
            lock(&self.shared.written).extend(written);
            self.shared.written_notify.notify_one();
        }
        Ok(())
    }

    /// Fixes (dismisses) a repair issue: deletes its message on the controller.
    pub async fn fix_issue(&self, issue_id: &str) -> Result<(), HubError> {
        let fix = lock(&self.shared.installation)
            .repair_issues()
            .into_iter()
            .find(|issue| issue.id == issue_id)
            .ok_or_else(|| HubError::UnknownIssue(issue_id.to_owned()))?
            .fix;
        self.send(vec![fix]).await?;
        // The controller does not always report the deletion: forget the message now, so the
        // issue does not come back with the next update.
        lock(&self.shared.installation)
            .apply(&serde_json::json!({"@type": "message", "id": issue_id, "deleted": true}));
        Ok(())
    }

    async fn send(&self, requests: Vec<Command>) -> Result<(), HubError> {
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

/// Loads the documents the installation is built from, with the system sources and the
/// per-device sources of the devices. Also returns the sources that failed transiently: their
/// last document should be kept.
async fn load(controller: &dyn Controller) -> Result<(Documents, Vec<String>), ControllerError> {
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
    // Older controllers have no user-defined states (404): none, not an error.
    let user_defined_states = || async {
        match list("/smarthome/userdefinedstates").await {
            Err(ControllerError::Http { status: 404, .. }) => Ok(Vec::new()),
            other => other,
        }
    };
    let (devices, services, rooms, scenarios, user_defined_states) = tokio::try_join!(
        list("/smarthome/devices"),
        list("/smarthome/services"),
        list("/smarthome/rooms"),
        list("/smarthome/scenarios"),
        user_defined_states(),
    )?;
    let mut paths: Vec<String> = bshb_ha::system_sources()
        .iter()
        .map(|s| s.path.to_owned())
        .collect();
    paths.extend(bshb_ha::device_sources(&devices));
    let responses = join_all(paths.iter().map(|path| fetch_source(controller, path))).await;
    let mut system = std::collections::BTreeMap::new();
    let mut kept = Vec::new();
    for (path, response) in paths.into_iter().zip(responses) {
        match response {
            Fetched::Response(200..=299, body) if !body.is_null() => {
                system.insert(path, body);
            }
            Fetched::Response(status, _) if marks_absent(status) => {}
            // 401/403 arrive as `NotPaired`; the main documents prove the pairing is fine.
            Fetched::Failed(ControllerError::NotPaired(_)) => {}
            Fetched::Response(..) => kept.push(path),
            Fetched::Failed(error) => {
                tracing::debug!(%path, %error, "system source not read");
                kept.push(path);
            }
        }
    }
    // Only the software version comes from here (it is a system source, too).
    let information = system.get(INFORMATION).cloned();
    let documents = Documents {
        information,
        devices,
        services,
        rooms,
        scenarios,
        user_defined_states,
        system,
    };
    Ok((documents, kept))
}

const INFORMATION: &str = "/information";

/// Paths of the system sources without events of their own.
fn non_live_sources() -> impl Iterator<Item = &'static str> {
    bshb_ha::system_sources()
        .iter()
        .filter(|source| !source.live)
        .map(|source| source.path)
}

/// Non-live system sources a request writes: its path is the source path or below it.
fn written_sources(requests: &[Command]) -> BTreeSet<&'static str> {
    non_live_sources()
        .filter(|path| {
            requests.iter().any(|request| {
                request
                    .path()
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
        .collect()
}

/// Answer to `GET` of a system source (relative to `/smarthome`).
enum Fetched {
    /// Status and body, for [`SystemStates::insert_source`](bshb_ha::SystemStates::insert_source).
    Response(u16, Value),
    /// No usable answer (transport failure, rejected certificate, unparsable body).
    Failed(ControllerError),
}

async fn fetch_source(controller: &dyn Controller, path: &str) -> Fetched {
    match controller.get(&format!("{API_ROOT}{path}")).await {
        Ok(body) => Fetched::Response(200, body),
        Err(ControllerError::Http { status, .. }) => Fetched::Response(status, Value::Null),
        Err(error) => Fetched::Failed(error),
    }
}

/// Whether `status` marks a feature as absent, by the rule of
/// [`SystemStates::insert_source`](bshb_ha::SystemStates::insert_source) (other non-2xx
/// statuses are transient).
fn marks_absent(status: u16) -> bool {
    let mut probe = bshb_ha::SystemStates::new();
    probe.insert_source(INFORMATION, 200, Value::Bool(true));
    probe.insert_source(INFORMATION, status, Value::Null) && probe.get(INFORMATION).is_none()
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

/// Why the feed loop woke up.
enum Wake {
    Feed(Option<FeedItem>),
    /// Time to re-read the system sources without events.
    SystemRefresh,
    /// Commands wrote system sources without events.
    Written,
    /// The value of an entity changed with time (see [`Installation::expires_at`]).
    Expired,
}

/// Follows the feed until the hub is closed.
async fn run(shared: Arc<Shared>, tx: mpsc::UnboundedSender<Update>) {
    let mut feed = shared.controller.feed();
    let mut closed = shared.closed.subscribe();
    let period = shared
        .config
        .system_refresh_interval
        .max(MIN_SYSTEM_REFRESH_INTERVAL);
    let mut system_refresh = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    system_refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let offline = !lock(&shared.status).online;
        let expiry = lock(&shared.installation).next_expiry().map(|at| {
            tokio::time::Instant::now() + Duration::from_millis(at.saturating_sub(now_millis()))
        });
        let wake = tokio::select! {
            _ = closed.wait_for(|closed| *closed) => break,
            item = feed.next() => Wake::Feed(item),
            () = tokio::time::sleep(shared.config.probe_interval), if offline => {
                Wake::Feed(Some(FeedItem::Subscribed))
            }
            _ = system_refresh.tick(), if !offline => Wake::SystemRefresh,
            () = shared.written_notify.notified(), if !offline => Wake::Written,
            () = sleep_until_some(expiry), if !offline => Wake::Expired,
        };
        let update = match wake {
            Wake::SystemRefresh => {
                let mut paths: Vec<String> = non_live_sources().map(str::to_owned).collect();
                paths.extend(lock(&shared.installation).device_sources());
                let applied = refresh_sources(&shared, &paths).await;
                set_status(&shared, applied, None)
            }
            Wake::Written => {
                let paths: Vec<String> = std::mem::take(&mut *lock(&shared.written))
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                let applied = refresh_sources(&shared, &paths).await;
                set_status(&shared, applied, None)
            }
            Wake::Expired => {
                let applied = lock(&shared.installation).expire();
                set_status(&shared, applied, None)
            }
            Wake::Feed(None) => break,
            Wake::Feed(Some(FeedItem::Subscribed)) => refresh(&shared).await,
            Wake::Feed(Some(FeedItem::Event(event))) => {
                let mut applied = lock(&shared.installation).apply(&event);
                let mut paths: Vec<String> = bshb_ha::refresh_after(&event)
                    .iter()
                    .map(|path| (*path).to_owned())
                    .collect();
                paths.extend(bshb_ha::device_source_after(&event));
                applied.merge(refresh_sources(&shared, &paths).await);
                set_status(&shared, applied, None)
            }
            Wake::Feed(Some(FeedItem::Error(error))) => {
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

/// Sleeps until `deadline`; never returns without one.
async fn sleep_until_some(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Re-reads system sources; failures keep the last documents (the feed reports outages).
async fn refresh_sources(shared: &Shared, paths: &[String]) -> Applied {
    let mut applied = Applied::default();
    for path in paths {
        match fetch_source(shared.controller.as_ref(), path).await {
            Fetched::Response(status, body) => {
                applied.merge(lock(&shared.installation).apply_source(path, status, body));
            }
            Fetched::Failed(error) => {
                tracing::debug!(%path, %error, "system source not refreshed");
            }
        }
    }
    applied
}

/// Reloads everything after a (re)subscription or a successful probe.
async fn refresh(shared: &Shared) -> Option<Update> {
    match load(shared.controller.as_ref()).await {
        Ok((mut documents, kept)) => {
            let mut installation = lock(&shared.installation);
            for path in kept {
                if let Some(doc) = installation.system_document(&path) {
                    documents.system.insert(path, doc.clone());
                }
            }
            let applied = installation.replace(documents);
            drop(installation);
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

#[cfg(test)]
mod tests {
    use bshb_ha::Method;

    use super::*;

    fn put(path: &str) -> Command {
        Command::Rest {
            method: Method::Put,
            path: path.to_owned(),
            body: None,
        }
    }

    #[test]
    fn written_sources_match_the_path_or_below_it() {
        let written = |paths: &[&str]| {
            let requests: Vec<Command> = paths.iter().copied().map(put).collect();
            written_sources(&requests).into_iter().collect::<Vec<_>>()
        };
        assert_eq!(
            written(&[
                "/climate/temperaturedropservice/hz_1",
                "/heatsurplus/status"
            ]),
            ["/climate/temperaturedropservice", "/heatsurplus/status"]
        );
        assert!(written(&["/climate/temperaturedropservicex"]).is_empty());
        assert!(written(&["/heatsurplus"]).is_empty());
        // live sources are kept current by events
        assert!(written(&["/messages/1"]).is_empty());
    }
}
