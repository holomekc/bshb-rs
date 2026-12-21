//! Wiring of controller, MQTT connection and engine.

use std::time::Duration;

use anyhow::Context as _;
use bosch_smart_home_bridge::PollItem;
use futures_util::StreamExt as _;
use tokio::time::{Instant, MissedTickBehavior};

use crate::config::Config;
use crate::controller::ControllerEvent;
use crate::engine::{Engine, Settings};
use crate::mqtt::{self, MqttEvent};
use crate::pairing;
use crate::topics::Topics;

/// How often a pending refresh (controller unreachable, unknown device) is retried.
const REFRESH_INTERVAL: Duration = Duration::from_secs(10);
/// How long the MQTT connection may take to flush the last messages on shutdown.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Runs the bridge until Ctrl+C or SIGTERM.
pub async fn run(config: Config) -> anyhow::Result<()> {
    let certificate = pairing::prepare(&config.shc).await?;
    let client = pairing::client(&config.shc, Some(certificate))?;
    let topics = Topics::new(&config.base_topic, &config.discovery_prefix);
    let options =
        mqtt::options(&config.mqtt, &topics.bridge_state()).context("invalid MQTT settings")?;
    tracing::info!(
        controller = config.shc.host,
        broker = config.mqtt.host,
        port = config.mqtt.port,
        base_topic = topics.base(),
        "starting bridge"
    );
    let (mqtt_client, mut mqtt_events, mqtt_task) = mqtt::connect(options);
    let settings = Settings {
        topics,
        discovery: config.discovery,
        bridge_info: config.bridge_info,
        language: config.language,
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    let mut engine = Engine::new(client.clone(), mqtt_client.clone(), settings);
    let mut events = client.events();
    let mut retry = tokio::time::interval_at(Instant::now() + REFRESH_INTERVAL, REFRESH_INTERVAL);
    retry.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    loop {
        tokio::select! {
            () = &mut shutdown => {
                tracing::info!("shutting down");
                break;
            }
            item = events.next() => {
                if let Some(event) = item.and_then(controller_event) {
                    engine.on_controller_event(event).await;
                }
            }
            event = mqtt_events.recv() => match event {
                Some(MqttEvent::Connected) => engine.on_connected(),
                Some(MqttEvent::Disconnected) => engine.on_disconnected(),
                Some(MqttEvent::Message { topic, payload, retain }) => {
                    engine.on_message(&topic, &payload, retain).await;
                }
                None => {
                    tracing::error!("MQTT connection task ended");
                    break;
                }
            },
            _ = retry.tick() => {
                if engine.needs_refresh() {
                    engine.refresh().await;
                }
            }
        }
    }

    engine.shutdown();
    events.close().await;
    if let Err(error) = mqtt_client.disconnect().await {
        tracing::debug!(%error, "MQTT disconnect failed");
    }
    if tokio::time::timeout(SHUTDOWN_TIMEOUT, mqtt_task)
        .await
        .is_err()
    {
        tracing::warn!("MQTT connection did not close in time");
    }
    Ok(())
}

fn controller_event(item: PollItem) -> Option<ControllerEvent> {
    match item {
        PollItem::Subscribed { .. } => Some(ControllerEvent::Subscribed),
        PollItem::Event(event) => Some(ControllerEvent::Event(event)),
        PollItem::Error(error) => Some(ControllerEvent::Error(error.to_string())),
        _ => None,
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "cannot listen for Ctrl+C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
