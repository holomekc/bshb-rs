//! Wiring of controller, MQTT connection and engine.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use bshb_hub::{HubConfig, ShcController, Update};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::MissedTickBehavior;

use crate::config::Config;
use crate::engine::{Engine, Settings};
use crate::mqtt::{self, MqttEvent};
use crate::pairing;
use crate::topics::Topics;

/// How often an unreadable controller is tried again (at start and while it is unreachable).
const RETRY_INTERVAL: Duration = Duration::from_secs(10);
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
        hub: HubConfig {
            probe_interval: RETRY_INTERVAL,
            ..HubConfig::default()
        },
    };
    let controller = Arc::new(ShcController::new(client));
    let mut engine = Engine::new(controller, mqtt_client.clone(), settings);
    let mut updates: Option<UnboundedReceiver<Update>> = None;
    let mut retry = tokio::time::interval(RETRY_INTERVAL);
    retry.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    let result = loop {
        tokio::select! {
            () = &mut shutdown => {
                tracing::info!("shutting down");
                break Ok(());
            }
            update = next_update(&mut updates) => match update {
                Some(update) => engine.on_update(&update),
                None => break Err(anyhow::anyhow!("the controller session ended")),
            },
            event = mqtt_events.recv() => match event {
                Some(MqttEvent::Connected) => engine.on_connected(),
                Some(MqttEvent::Disconnected) => engine.on_disconnected(),
                Some(MqttEvent::Message { topic, payload, retain }) => {
                    engine.on_message(&topic, &payload, retain).await;
                }
                None => break Err(anyhow::anyhow!("the MQTT connection task ended")),
            },
            _ = retry.tick(), if updates.is_none() => updates = engine.connect().await,
        }
    };

    engine.shutdown().await;
    if let Err(error) = mqtt_client.disconnect().await {
        tracing::debug!(%error, "MQTT disconnect failed");
    }
    if tokio::time::timeout(SHUTDOWN_TIMEOUT, mqtt_task)
        .await
        .is_err()
    {
        tracing::warn!("MQTT connection did not close in time");
    }
    result
}

/// The next update of the controller session; waits forever while there is none.
async fn next_update(updates: &mut Option<UnboundedReceiver<Update>>) -> Option<Update> {
    match updates {
        Some(updates) => updates.recv().await,
        None => std::future::pending().await,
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
