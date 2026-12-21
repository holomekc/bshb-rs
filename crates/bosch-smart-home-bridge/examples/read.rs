//! Reads devices and services from a paired controller and prints events for a while.
//!
//! ```text
//! cargo run -p bosch-smart-home-bridge --example read -- <host> <cert.pem> <key.pem> [--insecure] [--seconds N]
//! ```
//!
//! Set `RUST_LOG=bosch_smart_home_bridge=debug` for request logs.

use std::time::Duration;

use anyhow::{Context as _, bail};
use bosch_smart_home_bridge::{BshcClient, ClientCertificate, PollItem, ServerVerification};
use futures_util::StreamExt as _;
use serde_json::Value;

struct Args {
    host: String,
    cert: String,
    key: String,
    insecure: bool,
    seconds: u64,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut positional = Vec::new();
    let mut insecure = false;
    let mut seconds = 30;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--insecure" => insecure = true,
            "--seconds" => {
                seconds = args
                    .next()
                    .context("--seconds needs a value")?
                    .parse()
                    .context("--seconds must be a number")?;
            }
            _ => positional.push(arg),
        }
    }
    let [host, cert, key] = <[String; 3]>::try_from(positional).map_err(|_| {
        anyhow::anyhow!("usage: read <host> <cert.pem> <key.pem> [--insecure] [--seconds N]")
    })?;
    Ok(Args {
        host,
        cert,
        key,
        insecure,
        seconds,
    })
}

fn count(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args = parse_args()?;

    let certificate = ClientCertificate::from_pem_files(&args.cert, &args.key)
        .context("loading client certificate")?;
    let verification = if args.insecure {
        ServerVerification::Insecure
    } else {
        ServerVerification::BoschRootCa
    };
    let client = BshcClient::builder(&args.host)
        .client_certificate(certificate)
        .server_verification(verification)
        .build()?;

    match client.public_information::<Value>().await {
        Ok(public) => println!("public information: {public}"),
        Err(error) => println!("public information failed (port 8446): {error}"),
    }
    let information: Value = client.information().await.context("information")?;
    println!("information: {information}");

    let devices: Value = client.devices().await.context("devices")?;
    let services: Value = client.services().await.context("services")?;
    let rooms: Value = client.rooms().await.context("rooms")?;
    println!(
        "devices: {}, services: {}, rooms: {}",
        count(&devices),
        count(&services),
        count(&rooms)
    );
    if count(&devices) == 0 {
        bail!("controller returned no devices");
    }

    println!("streaming events for {} s ...", args.seconds);
    let mut events = client.events();
    let deadline = tokio::time::sleep(Duration::from_secs(args.seconds));
    tokio::pin!(deadline);
    let mut received = 0usize;
    loop {
        tokio::select! {
            () = &mut deadline => break,
            item = events.next() => match item {
                Some(PollItem::Subscribed { poll_id }) => println!("subscribed ({poll_id})"),
                Some(PollItem::Event(event)) => {
                    received += 1;
                    let kind = event.get("@type").and_then(Value::as_str).unwrap_or("?");
                    let id = event.get("id").and_then(Value::as_str).unwrap_or("?");
                    println!("event {kind} {id}: {}", event.get("state").unwrap_or(&Value::Null));
                }
                Some(PollItem::Error(error)) => println!("poll error: {error}"),
                Some(_) => {}
                None => break,
            },
        }
    }
    events.close().await;
    println!("received {received} events, unsubscribed");
    Ok(())
}
