# bosch-smart-home-bridge

Client for the local API of the Bosch Smart Home Controller: client certificates, pairing,
REST and long polling over mutual TLS. Reads deserialize into the typed models of
[`bshb-model`](https://crates.io/crates/bshb-model) or any serde type.

```sh
cargo add bosch-smart-home-bridge bshb-model
```

```rust
use bosch_smart_home_bridge::{
    BshcClient, ClientCertificate, Pairing, PollItem, ServerVerification, generate_identifier,
};
use futures_util::StreamExt as _;

// Once: create a client certificate and pair it (press the button on the controller).
let certificate = ClientCertificate::generate()?;
let client = BshcClient::builder("shc.example")
    .client_certificate(certificate.clone())
    .server_verification(ServerVerification::BoschRootCa)
    .build()?;
client.pair(&Pairing::new("my-app", generate_identifier(), system_password)).await?;

let devices: Vec<bshb_model::Device> = client.devices().await?;

// Events by long polling; resubscribes and backs off on its own.
let mut events = client.events();
while let Some(item) = events.next().await {
    if let PollItem::Event(event) = item {
        println!("{event}");
    }
}
```

Examples, the MQTT bridge and the Home Assistant integration:
[github.com/holomekc/bshb-rs](https://github.com/holomekc/bshb-rs).

Not affiliated with Bosch. MIT licensed.
