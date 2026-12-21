//! Client certificate files and pairing with the controller.

use std::io::Write as _;
use std::path::Path;

use anyhow::{Context as _, bail};
use bosch_smart_home_bridge::{
    BshcClient, ClientCertificate, Pairing, ServerVerification, generate_identifier,
};

use crate::config::{ShcConfig, ShcTls};

/// Client of the configured controller.
pub fn client(
    config: &ShcConfig,
    certificate: Option<ClientCertificate>,
) -> anyhow::Result<BshcClient> {
    let verification = match config.tls {
        ShcTls::BoschRootCa => ServerVerification::BoschRootCa,
        ShcTls::Insecure => ServerVerification::Insecure,
    };
    let mut builder = BshcClient::builder(&config.host).server_verification(verification);
    if let Some(certificate) = certificate {
        builder = builder.client_certificate(certificate);
    }
    builder
        .build()
        .context("cannot create the controller client")
}

/// Loads the client certificate, or creates and stores a new one when neither file exists.
/// Returns the certificate and whether it is new.
pub fn load_or_create(config: &ShcConfig) -> anyhow::Result<(ClientCertificate, bool)> {
    let (cert, key) = (&config.cert_file, &config.key_file);
    match (cert.exists(), key.exists()) {
        (true, true) => {
            let certificate = ClientCertificate::from_pem_files(cert, key).with_context(|| {
                format!(
                    "cannot load the client certificate {} / {}",
                    cert.display(),
                    key.display()
                )
            })?;
            Ok((certificate, false))
        }
        (false, false) => {
            let certificate =
                ClientCertificate::generate().context("cannot generate a client certificate")?;
            write_file(cert, certificate.certificate_pem(), false)?;
            write_file(key, certificate.private_key_pem(), true)?;
            tracing::info!(cert = %cert.display(), key = %key.display(), "created a client certificate");
            Ok((certificate, true))
        }
        _ => bail!(
            "only one of {} and {} exists; restore the other or remove both to pair again",
            cert.display(),
            key.display()
        ),
    }
}

fn write_file(path: &Path, contents: &str, private: bool) -> anyhow::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Certificate for running the bridge: pairs a new certificate (or one the controller no
/// longer knows) when a system password is configured. Only pairing a new certificate is
/// fatal.
pub async fn prepare(config: &ShcConfig) -> anyhow::Result<ClientCertificate> {
    let cert_missing = !config.cert_file.exists() && !config.key_file.exists();
    if cert_missing && config.system_password.is_none() {
        bail!(
            "no client certificate at {}; configure the system password and run `bshb-mqtt pair`",
            config.cert_file.display()
        );
    }
    let (certificate, new) = load_or_create(config)?;
    if new {
        pair(config, &certificate).await?;
    } else if config.system_password.is_some()
        && let Err(error) = pair(config, &certificate).await
    {
        // An existing certificate is usually paired already; the controller may just not
        // be up yet. The bridge keeps retrying and logs rejected requests.
        tracing::warn!("{error:#}");
    }
    Ok(certificate)
}

/// `bshb-mqtt pair`: create the certificate if needed and pair it.
pub async fn pair_command(config: &ShcConfig) -> anyhow::Result<()> {
    if config.system_password.is_none() {
        bail!(
            "pairing needs the controller system password (shc.system_password, BSHB_SHC_SYSTEM_PASSWORD)"
        );
    }
    let (certificate, _) = load_or_create(config)?;
    pair(config, &certificate).await?;
    tracing::info!("paired; the system password is no longer needed");
    Ok(())
}

async fn pair(config: &ShcConfig, certificate: &ClientCertificate) -> anyhow::Result<()> {
    let password = config
        .system_password
        .as_ref()
        .map(|p| p.expose().to_owned())
        .unwrap_or_default();
    let client = client(config, Some(certificate.clone()))?;
    let pairing = Pairing::new(&config.client_name, generate_identifier(), password);
    client
        .pair_if_needed(&pairing)
        .await
        .context("pairing with the controller failed")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn config(dir: &Path) -> ShcConfig {
        ShcConfig {
            host: "shc.test".into(),
            cert_file: dir.join("sub").join("cert.pem"),
            key_file: dir.join("sub").join("key.pem"),
            system_password: None,
            tls: ShcTls::BoschRootCa,
            client_name: "test".into(),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bshb-mqtt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn creates_then_loads_the_certificate() {
        let dir = temp_dir("cert");
        let config = config(&dir);
        let (created, new) = load_or_create(&config).unwrap();
        assert!(new);
        let (loaded, new) = load_or_create(&config).unwrap();
        assert!(!new);
        assert_eq!(created.certificate_pem(), loaded.certificate_pem());
        std::fs::remove_file(&config.key_file).unwrap();
        assert!(load_or_create(&config).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn running_without_certificate_needs_the_password() {
        let dir = temp_dir("nopw");
        let config = config(&dir);
        let error = prepare(&config).await.unwrap_err().to_string();
        assert!(error.contains("bshb-mqtt pair"), "{error}");
        assert!(!config.cert_file.exists());
        assert!(pair_command(&config).await.is_err());
        assert!(client(&config, None).is_ok());
    }

    #[tokio::test]
    async fn only_pairing_a_new_certificate_is_fatal() {
        let dir = temp_dir("unreachable");
        let config = ShcConfig {
            // nothing listens there: every request fails
            host: "127.0.0.1".into(),
            system_password: Some("password".into()),
            ..config(&dir)
        };
        assert!(
            prepare(&config).await.is_err(),
            "new certificate, controller down"
        );
        assert!(config.cert_file.exists());
        assert!(
            prepare(&config).await.is_ok(),
            "existing certificate, controller down"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
