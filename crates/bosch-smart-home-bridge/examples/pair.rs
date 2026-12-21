//! Generates a client certificate and pairs it with a controller.
//!
//! ```text
//! BSHB_SYSTEM_PASSWORD=... cargo run -p bosch-smart-home-bridge --example pair -- <host> <out-dir> [--insecure]
//! ```
//!
//! Press the button on the controller until its lights flash. Writes `client-cert.pem`
//! and `client-key.pem` to `<out-dir>`; keep the key secret.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context as _;
use bosch_smart_home_bridge::{
    BshcClient, ClientCertificate, Pairing, ServerVerification, generate_identifier,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "bosch_smart_home_bridge=info".into()),
        )
        .init();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let insecure = args.iter().any(|a| a == "--insecure");
    args.retain(|a| a != "--insecure");
    let [host, out_dir] = <[String; 2]>::try_from(args)
        .map_err(|_| anyhow::anyhow!("usage: pair <host> <out-dir> [--insecure]"))?;
    let password = std::env::var("BSHB_SYSTEM_PASSWORD").context("BSHB_SYSTEM_PASSWORD not set")?;

    let certificate = ClientCertificate::generate()?;
    let client = BshcClient::builder(&host)
        .client_certificate(certificate.clone())
        .server_verification(if insecure {
            ServerVerification::Insecure
        } else {
            ServerVerification::BoschRootCa
        })
        .build()?;
    // Written before pairing so the key is never lost once the controller knows it.
    let dir = PathBuf::from(out_dir);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("client-cert.pem"), certificate.certificate_pem())?;
    write_secret(&dir.join("client-key.pem"), certificate.private_key_pem())?;
    println!("certificate and key written to {}", dir.display());

    let pairing = Pairing::new("bshb-rs", generate_identifier(), password)
        .attempts(24)
        .delay(Duration::from_secs(5));
    println!(
        "pairing as {} - press the button on the controller",
        pairing.client_id()
    );
    client.pair(&pairing).await.context("pairing")?;
    println!("paired");
    Ok(())
}

/// Writes a file readable only by the owner (on Unix).
fn write_secret(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(contents.as_bytes())
}
