//! Long polling of controller events via JSON-RPC on `/remote/json-rpc`.
//!
//! The controller pushes changes (service states, devices, rooms, messages, …) to
//! subscribers: `RE/subscribe` returns a poll id, `RE/longPoll` with that id blocks until
//! events arrive or the requested time elapses, `RE/unsubscribe` ends the subscription.
//! A poll id becomes invalid when the controller restarts or the subscription expires;
//! the next poll then fails with a JSON-RPC error (`-32001`, unknown poll id) and a new
//! subscription is needed.
//!
//! [`BshcClient::events`] wraps this in a [`Stream`] that resubscribes and backs off on
//! its own.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_core::Stream;
use reqwest::Method;
use serde_json::{Value, json};

use crate::client::{BshcClient, Call, Port, decode};
use crate::error::{Error, Result};

/// Topic pattern subscribed to: everything.
const ALL_TOPICS: &str = "com/bosch/sh/remote/*";

/// Extra time on top of the poll timeout before the HTTP request is abandoned.
const DEFAULT_GRACE: Duration = Duration::from_secs(5);

/// Timeout of the best-effort unsubscribe when an [`EventStream`] is dropped.
const UNSUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Settings of an [`EventStream`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongPollConfig {
    /// How long the controller holds a poll open without events (sent in whole seconds,
    /// at least 1). Default 30 s.
    pub poll_timeout: Duration,
    /// Extra time before the HTTP request of a poll is abandoned, so a vanished
    /// controller is noticed. Default 5 s.
    pub grace: Duration,
    /// Delay after the first failure; doubles with every further failure. Default 1 s.
    pub initial_backoff: Duration,
    /// Upper bound of the delay. Default 60 s.
    pub max_backoff: Duration,
}

impl Default for LongPollConfig {
    fn default() -> Self {
        Self {
            poll_timeout: Duration::from_secs(30),
            grace: DEFAULT_GRACE,
            initial_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(60),
        }
    }
}

impl LongPollConfig {
    fn backoff(&self, failures: u32) -> Duration {
        let factor = 1u32 << failures.saturating_sub(1).min(16);
        self.initial_backoff
            .saturating_mul(factor)
            .min(self.max_backoff)
    }
}

/// Item of an [`EventStream`].
#[derive(Debug)]
#[non_exhaustive]
pub enum PollItem {
    /// A subscription was established: at start and after the previous poll id became
    /// invalid. Events may have been missed in between, so refresh cached state.
    Subscribed {
        /// The new poll id.
        poll_id: String,
    },
    /// One event as sent by the controller, e.g. a `DeviceServiceData` with a new state.
    Event(Value),
    /// A failed subscribe or poll. Informational: the stream retries with backoff.
    Error(Error),
}

impl BshcClient {
    /// Subscribes to all events (`RE/subscribe`) and returns the poll id.
    pub async fn subscribe(&self) -> Result<String> {
        let result = self
            .rpc(
                "RE/subscribe",
                json!([ALL_TOPICS, null]),
                self.inner.request_timeout,
            )
            .await?;
        match result {
            Value::String(poll_id) => Ok(poll_id),
            other => Err(Error::UnexpectedResponse(format!(
                "poll id is not a string: {other}"
            ))),
        }
    }

    /// Waits up to `timeout` for events of a subscription (`RE/longPoll`). Returns an empty
    /// list if nothing happened. The HTTP request itself gets 5 s more.
    pub async fn long_poll(&self, poll_id: &str, timeout: Duration) -> Result<Vec<Value>> {
        self.long_poll_with_grace(poll_id, timeout, DEFAULT_GRACE)
            .await
    }

    /// Ends a subscription (`RE/unsubscribe`).
    pub async fn unsubscribe(&self, poll_id: &str) -> Result<()> {
        self.rpc(
            "RE/unsubscribe",
            json!([poll_id]),
            self.inner.request_timeout,
        )
        .await
        .map(drop)
    }

    /// Endless stream of controller events with default [`LongPollConfig`].
    pub fn events(&self) -> EventStream {
        self.events_with(LongPollConfig::default())
    }

    /// Endless stream of controller events.
    ///
    /// Subscribes, polls in a loop, resubscribes when the poll id becomes invalid
    /// (any JSON-RPC error), and backs off exponentially on failures (the poll id is kept
    /// on transport and HTTP errors). Errors are yielded as [`PollItem::Error`] and do
    /// not end the stream. Dropping the stream unsubscribes in the background if a Tokio
    /// runtime is available; [`EventStream::close`] does it and waits.
    pub fn events_with(&self, config: LongPollConfig) -> EventStream {
        let poll_id = Arc::new(Mutex::new(None));
        let state = PollState {
            client: self.clone(),
            config,
            poll_id: poll_id.clone(),
            queue: VecDeque::new(),
            failures: 0,
            rpc_failures: 0,
            delay: None,
        };
        let inner = futures_util::stream::unfold(state, |mut state| async move {
            let item = state.next_item().await;
            Some((item, state))
        });
        EventStream {
            inner: Box::pin(inner),
            poll_id,
            client: self.clone(),
        }
    }

    async fn long_poll_with_grace(
        &self,
        poll_id: &str,
        timeout: Duration,
        grace: Duration,
    ) -> Result<Vec<Value>> {
        let seconds = timeout.as_secs().max(1);
        let http_timeout = Duration::from_secs(seconds).saturating_add(grace);
        match self
            .rpc("RE/longPoll", json!([poll_id, seconds]), http_timeout)
            .await?
        {
            Value::Array(events) => Ok(events),
            Value::Null => Ok(Vec::new()),
            other => Err(Error::UnexpectedResponse(format!(
                "poll result is not a list: {other}"
            ))),
        }
    }

    /// Sends one JSON-RPC call and returns its `result`.
    async fn rpc(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let body =
            serde_json::to_vec(&json!({"jsonrpc": "2.0", "method": method, "params": params}))?;
        let bytes = self
            .execute(Call {
                port: Port::Api,
                method: Method::POST,
                url: self.url(Port::Api, &["remote", "json-rpc"])?,
                body: Some(body),
                timeout,
                system_password: None,
            })
            .await?;
        rpc_result(decode(&bytes)?)
    }
}

/// Extracts `result` from a JSON-RPC response object, or from the first element of a
/// batch-shaped response; maps an `error` member to [`Error::JsonRpc`].
fn rpc_result(response: Value) -> Result<Value> {
    let response = match response {
        Value::Array(mut batch) if !batch.is_empty() => batch.swap_remove(0),
        other => other,
    };
    let Value::Object(mut object) = response else {
        return match response {
            Value::Null => Ok(Value::Null),
            other => Err(Error::UnexpectedResponse(format!(
                "not a JSON-RPC response: {other}"
            ))),
        };
    };
    if let Some(error) = object.remove("error").filter(|e| !e.is_null()) {
        let code = error
            .get("code")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let message = match error.get("message") {
            Some(Value::String(message)) => message.clone(),
            _ => error.to_string(),
        };
        return Err(Error::JsonRpc { code, message });
    }
    Ok(object.remove("result").unwrap_or(Value::Null))
}

struct PollState {
    client: BshcClient,
    config: LongPollConfig,
    poll_id: Arc<Mutex<Option<String>>>,
    queue: VecDeque<Value>,
    /// Consecutive transport, HTTP and subscribe failures.
    failures: u32,
    /// Consecutive JSON-RPC errors (invalid poll id) since the last successful poll.
    rpc_failures: u32,
    delay: Option<Duration>,
}

impl PollState {
    async fn next_item(&mut self) -> PollItem {
        loop {
            if let Some(event) = self.queue.pop_front() {
                return PollItem::Event(event);
            }
            if let Some(delay) = self.delay.take() {
                tokio::time::sleep(delay).await;
            }
            let current = lock(&self.poll_id).clone();
            match current {
                None => match self.client.subscribe().await {
                    Ok(poll_id) => {
                        tracing::debug!(%poll_id, "subscribed to controller events");
                        *lock(&self.poll_id) = Some(poll_id.clone());
                        return PollItem::Subscribed { poll_id };
                    }
                    Err(error) => return self.failed(error),
                },
                Some(poll_id) => match self
                    .client
                    .long_poll_with_grace(&poll_id, self.config.poll_timeout, self.config.grace)
                    .await
                {
                    Ok(events) => {
                        self.failures = 0;
                        self.rpc_failures = 0;
                        self.queue.extend(events);
                    }
                    Err(error) => {
                        if matches!(error, Error::JsonRpc { .. }) {
                            tracing::info!(%poll_id, %error, "poll id no longer valid, resubscribing");
                            *lock(&self.poll_id) = None;
                        }
                        return self.failed(error);
                    }
                },
            }
        }
    }

    /// Records a failure and schedules the delay before the next attempt.
    ///
    /// A JSON-RPC error proves the controller is reachable again and only invalidated
    /// the poll id, so the first one resubscribes at once (even after an outage); repeated
    /// ones back off. Other failures back off exponentially.
    fn failed(&mut self, error: Error) -> PollItem {
        let delay = if matches!(error, Error::JsonRpc { .. }) {
            self.failures = 0;
            self.rpc_failures = self.rpc_failures.saturating_add(1);
            (self.rpc_failures > 1).then(|| self.config.backoff(self.rpc_failures - 1))
        } else {
            self.failures = self.failures.saturating_add(1);
            Some(self.config.backoff(self.failures))
        };
        self.delay = delay;
        tracing::warn!(%error, retry_in = ?delay, "long polling failed");
        PollItem::Error(error)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Endless stream of controller events, see [`BshcClient::events_with`].
pub struct EventStream {
    inner: Pin<Box<dyn Stream<Item = PollItem> + Send>>,
    poll_id: Arc<Mutex<Option<String>>>,
    client: BshcClient,
}

impl std::fmt::Debug for EventStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventStream")
            .field("poll_id", &*lock(&self.poll_id))
            .finish_non_exhaustive()
    }
}

impl EventStream {
    /// The current poll id, if subscribed.
    pub fn poll_id(&self) -> Option<String> {
        lock(&self.poll_id).clone()
    }

    /// Ends the stream and unsubscribes, waiting for the controller's answer. Errors are
    /// logged, not returned.
    pub async fn close(self) {
        let poll_id = lock(&self.poll_id).take();
        if let Some(poll_id) = poll_id
            && let Err(error) = self.client.unsubscribe(&poll_id).await
        {
            tracing::debug!(%poll_id, %error, "unsubscribe failed");
        }
    }
}

impl Stream for EventStream {
    type Item = PollItem;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

impl Drop for EventStream {
    fn drop(&mut self) {
        let Some(poll_id) = lock(&self.poll_id).take() else {
            return;
        };
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        runtime.spawn(async move {
            match tokio::time::timeout(UNSUBSCRIBE_TIMEOUT, client.unsubscribe(&poll_id)).await {
                Ok(Ok(())) => tracing::debug!(%poll_id, "unsubscribed from controller events"),
                Ok(Err(error)) => tracing::debug!(%poll_id, %error, "unsubscribe failed"),
                Err(_) => tracing::debug!(%poll_id, "unsubscribe timed out"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_the_maximum() {
        let config = LongPollConfig {
            initial_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(10),
            ..LongPollConfig::default()
        };
        let delays: Vec<_> = (1..=6).map(|n| config.backoff(n).as_secs()).collect();
        assert_eq!(delays, [1, 2, 4, 8, 10, 10]);
        assert_eq!(config.backoff(u32::MAX), Duration::from_secs(10));
    }

    #[test]
    fn rpc_result_handles_object_batch_and_errors() {
        assert_eq!(
            rpc_result(json!({"result": "a", "jsonrpc": "2.0"})).unwrap(),
            json!("a")
        );
        assert_eq!(
            rpc_result(json!([{"result": [1], "jsonrpc": "2.0"}])).unwrap(),
            json!([1])
        );
        assert_eq!(
            rpc_result(json!({"result": null, "jsonrpc": "2.0"})).unwrap(),
            Value::Null
        );
        assert_eq!(rpc_result(Value::Null).unwrap(), Value::Null);
        let err = rpc_result(json!({"error": {"code": -32001, "message": "unknown"}})).unwrap_err();
        assert!(
            matches!(err, Error::JsonRpc { code: -32001, ref message } if message == "unknown")
        );
        let err = rpc_result(json!({"error": "broken"})).unwrap_err();
        assert!(matches!(err, Error::JsonRpc { code: 0, .. }));
        assert!(matches!(
            rpc_result(json!(5)),
            Err(Error::UnexpectedResponse(_))
        ));
    }
}
