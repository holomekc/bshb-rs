//! Configuration: TOML file, environment variables and command line.
//!
//! Precedence: command line > environment > file > defaults. Within one layer, explicit
//! MQTT fields (`host`, `port`, …) override the parts of the MQTT `url`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use bshb_ha::Language;
use clap::builder::BoolishValueParser;
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Deserialize;

pub const DEFAULT_BASE_TOPIC: &str = "bshb";
pub const DEFAULT_DISCOVERY_PREFIX: &str = "homeassistant";
pub const DEFAULT_CLIENT_ID: &str = "bshb-mqtt";
pub const DEFAULT_CLIENT_NAME: &str = "bshb-mqtt";
pub const DEFAULT_CERT_FILE: &str = "bshb-client-cert.pem";
pub const DEFAULT_KEY_FILE: &str = "bshb-client-key.pem";
pub const DEFAULT_LOG_LEVEL: &str = "info";

/// A secret value whose `Debug` output is redacted.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl FromStr for Secret {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(s.to_owned()))
    }
}

impl From<&str> for Secret {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

/// How the controller certificate is verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum ShcTls {
    /// Chain must lead to the Bosch root CA (host name not checked).
    #[default]
    BoschRootCa,
    /// No verification of the controller certificate.
    Insecure,
}

#[derive(Debug, Parser)]
#[command(
    name = "bshb-mqtt",
    version,
    about = "Bosch Smart Home Controller to MQTT bridge with Home Assistant discovery"
)]
pub struct Cli {
    /// TOML configuration file.
    #[arg(short, long, env = "BSHB_CONFIG", global = true)]
    pub config: Option<PathBuf>,
    #[command(flatten)]
    pub overrides: Overrides,
    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum CliCommand {
    /// Run the bridge (default). Pairs first if the client certificate is missing and a
    /// system password is configured.
    Run,
    /// Create the client certificate if needed and pair it with the controller (press the
    /// controller button when asked).
    Pair,
}

/// Settings from the command line and environment.
#[derive(Debug, Clone, Default, Args)]
pub struct Overrides {
    /// Controller host name or IP address.
    #[arg(long, env = "BSHB_SHC_HOST", global = true)]
    pub shc_host: Option<String>,
    /// Client certificate (PEM).
    #[arg(long, env = "BSHB_SHC_CERT_FILE", global = true)]
    pub shc_cert_file: Option<PathBuf>,
    /// Client private key (PEM).
    #[arg(long, env = "BSHB_SHC_KEY_FILE", global = true)]
    pub shc_key_file: Option<PathBuf>,
    /// Controller system password, only needed for pairing.
    #[arg(
        long,
        env = "BSHB_SHC_SYSTEM_PASSWORD",
        global = true,
        hide_env_values = true
    )]
    pub shc_system_password: Option<Secret>,
    /// Verification of the controller certificate.
    #[arg(long, env = "BSHB_SHC_TLS", global = true, value_enum)]
    pub shc_tls: Option<ShcTls>,
    /// Client name shown in the controller's client list.
    #[arg(long, env = "BSHB_SHC_CLIENT_NAME", global = true)]
    pub shc_client_name: Option<String>,
    /// MQTT broker URL, e.g. `mqtt://user:password@broker:1883` or `mqtts://broker`.
    #[arg(long, env = "BSHB_MQTT_URL", global = true, hide_env_values = true)]
    pub mqtt_url: Option<Secret>,
    #[arg(long, env = "BSHB_MQTT_HOST", global = true)]
    pub mqtt_host: Option<String>,
    #[arg(long, env = "BSHB_MQTT_PORT", global = true)]
    pub mqtt_port: Option<u16>,
    #[arg(long, env = "BSHB_MQTT_USERNAME", global = true)]
    pub mqtt_username: Option<String>,
    #[arg(
        long,
        env = "BSHB_MQTT_PASSWORD",
        global = true,
        hide_env_values = true
    )]
    pub mqtt_password: Option<Secret>,
    #[arg(long, env = "BSHB_MQTT_CLIENT_ID", global = true)]
    pub mqtt_client_id: Option<String>,
    /// Connect with TLS.
    #[arg(long, env = "BSHB_MQTT_TLS", global = true, num_args = 0..=1,
          default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub mqtt_tls: Option<bool>,
    /// CA certificates (PEM) for the broker instead of the bundled public roots.
    #[arg(long, env = "BSHB_MQTT_CA_FILE", global = true)]
    pub mqtt_ca_file: Option<PathBuf>,
    /// Root of all bridge topics.
    #[arg(long, env = "BSHB_BASE_TOPIC", global = true)]
    pub base_topic: Option<String>,
    /// Publish `<base>/bridge/info`.
    #[arg(long, env = "BSHB_BRIDGE_INFO", global = true, num_args = 0..=1,
          default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub bridge_info: Option<bool>,
    /// Publish Home Assistant discovery.
    #[arg(long, env = "BSHB_DISCOVERY", global = true, num_args = 0..=1,
          default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub discovery: Option<bool>,
    #[arg(long, env = "BSHB_DISCOVERY_PREFIX", global = true)]
    pub discovery_prefix: Option<String>,
    /// Language of entity names (en, de, fr, nl, it, es, pt, pl, cs, sk, da, sv, nb, fi).
    #[arg(long, env = "BSHB_LANGUAGE", global = true)]
    pub language: Option<Language>,
    /// Log filter, e.g. `info` or `bshb_mqtt=debug,info` (`RUST_LOG` takes precedence).
    #[arg(long, env = "BSHB_LOG_LEVEL", global = true)]
    pub log_level: Option<String>,
}

/// The configuration file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    pub log_level: Option<String>,
    #[serde(default)]
    pub shc: FileShc,
    #[serde(default)]
    pub mqtt: FileMqtt,
    #[serde(default)]
    pub homeassistant: FileHomeAssistant,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileShc {
    pub host: Option<String>,
    pub cert_file: Option<PathBuf>,
    pub key_file: Option<PathBuf>,
    pub system_password: Option<Secret>,
    pub tls: Option<ShcTls>,
    pub client_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileMqtt {
    pub url: Option<Secret>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password: Option<Secret>,
    pub client_id: Option<String>,
    pub tls: Option<bool>,
    pub ca_file: Option<PathBuf>,
    pub base_topic: Option<String>,
    pub bridge_info: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileHomeAssistant {
    pub discovery: Option<bool>,
    pub discovery_prefix: Option<String>,
    pub language: Option<Language>,
}

/// Effective configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub log_level: String,
    pub shc: ShcConfig,
    pub mqtt: MqttConfig,
    pub base_topic: String,
    pub bridge_info: bool,
    pub discovery: bool,
    pub discovery_prefix: String,
    pub language: Language,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShcConfig {
    pub host: String,
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
    pub system_password: Option<Secret>,
    pub tls: ShcTls,
    pub client_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MqttConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<Secret>,
    pub client_id: String,
    pub tls: bool,
    pub ca_file: Option<PathBuf>,
}

/// Configuration error.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid configuration file {path}: {source}")]
    Parse {
        path: String,
        source: Box<toml::de::Error>,
    },
    #[error("invalid MQTT URL: {0}")]
    InvalidUrl(String),
    #[error("the controller host is missing (shc.host, BSHB_SHC_HOST or --shc-host)")]
    MissingHost,
}

/// Reads the configuration file; no path means no file.
pub fn load_file(path: Option<&Path>) -> Result<FileConfig, ConfigError> {
    let Some(path) = path else {
        return Ok(FileConfig::default());
    };
    let display = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: display.clone(),
        source,
    })?;
    parse_file(&text).map_err(|source| ConfigError::Parse {
        path: display,
        source: Box::new(source),
    })
}

pub fn parse_file(text: &str) -> Result<FileConfig, toml::de::Error> {
    toml::from_str(text)
}

/// MQTT connection settings of one layer.
#[derive(Debug, Clone, Default, PartialEq)]
struct MqttLayer {
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    password: Option<Secret>,
    tls: Option<bool>,
}

impl MqttLayer {
    fn new(url: Option<&Secret>, explicit: Self) -> Result<Self, ConfigError> {
        let from_url = url.map(|u| parse_url(u.expose())).transpose()?;
        Ok(match from_url {
            Some(url) => explicit.or(url),
            None => explicit,
        })
    }

    fn or(self, other: Self) -> Self {
        Self {
            host: self.host.or(other.host),
            port: self.port.or(other.port),
            username: self.username.or(other.username),
            password: self.password.or(other.password),
            tls: self.tls.or(other.tls),
        }
    }
}

/// Parses `mqtt[s]://[user[:password]@]host[:port][/]` (also `tcp://`, `ssl://`).
fn parse_url(url: &str) -> Result<MqttLayer, ConfigError> {
    let invalid = || ConfigError::InvalidUrl(redact_url(url));
    let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
    let tls = match scheme.to_ascii_lowercase().as_str() {
        "mqtt" | "tcp" => false,
        "mqtts" | "ssl" | "tls" => true,
        _ => return Err(invalid()),
    };
    let rest = rest.trim_end_matches('/');
    let (userinfo, hostport) = match rest.rsplit_once('@') {
        Some((userinfo, hostport)) => (Some(userinfo), hostport),
        None => (None, rest),
    };
    let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
        let (host, after) = v6.split_once(']').ok_or_else(invalid)?;
        (host, after.strip_prefix(':'))
    } else {
        match hostport.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (hostport, None),
        }
    };
    if host.is_empty() || host.contains('/') {
        return Err(invalid());
    }
    let port = port
        .map(|p| p.parse::<u16>().map_err(|_| invalid()))
        .transpose()?;
    let (username, password) = match userinfo {
        Some(info) => match info.split_once(':') {
            Some((u, p)) => (Some(percent_decode(u)), Some(Secret(percent_decode(p)))),
            None => (Some(percent_decode(info)), None),
        },
        None => (None, None),
    };
    Ok(MqttLayer {
        host: Some(host.to_owned()),
        port,
        username: username.filter(|u| !u.is_empty()),
        password,
        tls: Some(tls),
    })
}

fn redact_url(url: &str) -> String {
    match (url.split_once("://"), url.rsplit_once('@')) {
        (Some((scheme, _)), Some((_, host))) => format!("{scheme}://***@{host}"),
        _ => url.to_owned(),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Combines file and command line/environment into the effective configuration.
pub fn resolve(file: FileConfig, cli: Overrides) -> Result<Config, ConfigError> {
    let file_mqtt = MqttLayer::new(
        file.mqtt.url.as_ref(),
        MqttLayer {
            host: file.mqtt.host,
            port: file.mqtt.port,
            username: file.mqtt.username,
            password: file.mqtt.password,
            tls: file.mqtt.tls,
        },
    )?;
    let cli_mqtt = MqttLayer::new(
        cli.mqtt_url.as_ref(),
        MqttLayer {
            host: cli.mqtt_host,
            port: cli.mqtt_port,
            username: cli.mqtt_username,
            password: cli.mqtt_password,
            tls: cli.mqtt_tls,
        },
    )?;
    let mqtt = cli_mqtt.or(file_mqtt);
    let tls = mqtt.tls.unwrap_or(false);
    let host = cli
        .shc_host
        .or(file.shc.host)
        .filter(|h| !h.trim().is_empty())
        .ok_or(ConfigError::MissingHost)?;
    Ok(Config {
        log_level: cli
            .log_level
            .or(file.log_level)
            .unwrap_or_else(|| DEFAULT_LOG_LEVEL.to_owned()),
        shc: ShcConfig {
            host,
            cert_file: cli
                .shc_cert_file
                .or(file.shc.cert_file)
                .unwrap_or_else(|| DEFAULT_CERT_FILE.into()),
            key_file: cli
                .shc_key_file
                .or(file.shc.key_file)
                .unwrap_or_else(|| DEFAULT_KEY_FILE.into()),
            system_password: cli
                .shc_system_password
                .or(file.shc.system_password)
                .filter(|p| !p.expose().is_empty()),
            tls: cli.shc_tls.or(file.shc.tls).unwrap_or_default(),
            client_name: cli
                .shc_client_name
                .or(file.shc.client_name)
                .unwrap_or_else(|| DEFAULT_CLIENT_NAME.to_owned()),
        },
        mqtt: MqttConfig {
            host: mqtt.host.unwrap_or_else(|| "localhost".to_owned()),
            port: mqtt.port.unwrap_or(if tls { 8883 } else { 1883 }),
            username: mqtt.username,
            password: mqtt.password,
            client_id: cli
                .mqtt_client_id
                .or(file.mqtt.client_id)
                .unwrap_or_else(|| DEFAULT_CLIENT_ID.to_owned()),
            tls,
            ca_file: cli.mqtt_ca_file.or(file.mqtt.ca_file),
        },
        base_topic: cli
            .base_topic
            .or(file.mqtt.base_topic)
            .unwrap_or_else(|| DEFAULT_BASE_TOPIC.to_owned()),
        bridge_info: cli.bridge_info.or(file.mqtt.bridge_info).unwrap_or(true),
        discovery: cli
            .discovery
            .or(file.homeassistant.discovery)
            .unwrap_or(true),
        discovery_prefix: cli
            .discovery_prefix
            .or(file.homeassistant.discovery_prefix)
            .unwrap_or_else(|| DEFAULT_DISCOVERY_PREFIX.to_owned()),
        language: cli
            .language
            .or(file.homeassistant.language)
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        let mut all = vec!["bshb-mqtt"];
        all.extend_from_slice(args);
        Cli::try_parse_from(all).unwrap()
    }

    #[test]
    fn example_file_parses() {
        let file = parse_file(include_str!("../bshb-mqtt.example.toml")).unwrap();
        let config = resolve(file, Overrides::default()).unwrap();
        assert_eq!(config.shc.host, "192.0.2.10");
        assert_eq!(config.mqtt.host, "localhost");
        assert_eq!(config.base_topic, "bshb");
    }

    #[test]
    fn defaults() {
        let o = Overrides {
            shc_host: Some("shc.test".into()),
            ..Overrides::default()
        };
        let c = resolve(FileConfig::default(), o).unwrap();
        assert_eq!(
            c,
            Config {
                log_level: "info".into(),
                shc: ShcConfig {
                    host: "shc.test".into(),
                    cert_file: DEFAULT_CERT_FILE.into(),
                    key_file: DEFAULT_KEY_FILE.into(),
                    system_password: None,
                    tls: ShcTls::BoschRootCa,
                    client_name: "bshb-mqtt".into(),
                },
                mqtt: MqttConfig {
                    host: "localhost".into(),
                    port: 1883,
                    username: None,
                    password: None,
                    client_id: "bshb-mqtt".into(),
                    tls: false,
                    ca_file: None,
                },
                base_topic: "bshb".into(),
                bridge_info: true,
                discovery: true,
                discovery_prefix: "homeassistant".into(),
                language: Language::En,
            }
        );
        assert!(matches!(
            resolve(FileConfig::default(), Overrides::default()),
            Err(ConfigError::MissingHost)
        ));
    }

    #[test]
    fn command_line_beats_file() {
        let file = parse_file(
            r#"
            log_level = "debug"
            [shc]
            host = "file.test"
            tls = "insecure"
            system_password = "pw"
            [mqtt]
            url = "mqtts://u:p%40ss@broker.test"
            base_topic = "house"
            [homeassistant]
            discovery = false
            language = "de"
            "#,
        )
        .unwrap();
        let c = resolve(file.clone(), Overrides::default()).unwrap();
        assert_eq!(c.shc.host, "file.test");
        assert_eq!(c.shc.tls, ShcTls::Insecure);
        assert_eq!(c.shc.system_password, Some(Secret::from("pw")));
        assert_eq!(c.mqtt.host, "broker.test");
        assert_eq!(c.mqtt.port, 8883);
        assert!(c.mqtt.tls);
        assert_eq!(c.mqtt.username.as_deref(), Some("u"));
        assert_eq!(c.mqtt.password, Some(Secret::from("p@ss")));
        assert_eq!(c.base_topic, "house");
        assert!(!c.discovery);
        assert_eq!(c.language, Language::De);
        assert_eq!(c.log_level, "debug");

        let args = cli(&[
            "--shc-host",
            "cli.test",
            "--mqtt-port",
            "1884",
            "--mqtt-tls",
            "false",
            "--discovery=true",
            "run",
            "--language",
            "en",
        ]);
        assert_eq!(args.command, Some(CliCommand::Run));
        let c = resolve(file, args.overrides).unwrap();
        assert_eq!(c.shc.host, "cli.test");
        assert_eq!(c.mqtt.host, "broker.test");
        assert_eq!(c.mqtt.port, 1884);
        assert!(!c.mqtt.tls);
        assert!(c.discovery);
        assert_eq!(c.language, Language::En);
    }

    #[test]
    fn mqtt_urls() {
        let l = parse_url("mqtt://broker.test:1999/").unwrap();
        assert_eq!(l.host.as_deref(), Some("broker.test"));
        assert_eq!(l.port, Some(1999));
        assert_eq!(l.tls, Some(false));
        assert_eq!(l.username, None);
        let l = parse_url("ssl://user@[::1]:8883").unwrap();
        assert_eq!(l.host.as_deref(), Some("::1"));
        assert_eq!(l.port, Some(8883));
        assert_eq!(l.username.as_deref(), Some("user"));
        assert_eq!(l.password, None);
        for bad in [
            "broker",
            "http://x",
            "mqtt://",
            "mqtt://h:99999",
            "mqtt://h/x",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
        let err = parse_url("http://u:secret@h").unwrap_err().to_string();
        assert!(!err.contains("secret"), "{err}");
    }

    #[test]
    fn explicit_fields_beat_the_url_in_the_same_layer() {
        let file = parse_file(
            r#"
            [shc]
            host = "h"
            [mqtt]
            url = "mqtt://a:b@broker.test:1000"
            host = "other.test"
            password = "c"
            "#,
        )
        .unwrap();
        let c = resolve(file, Overrides::default()).unwrap();
        assert_eq!(c.mqtt.host, "other.test");
        assert_eq!(c.mqtt.port, 1000);
        assert_eq!(c.mqtt.password, Some(Secret::from("c")));
    }

    #[test]
    fn unknown_keys_are_rejected_and_secrets_redacted() {
        assert!(parse_file("[mqtt]\nhots = \"x\"").is_err());
        assert_eq!(format!("{:?}", Secret::from("x")), "<redacted>");
        assert_eq!(percent_decode("a%2Fb%zz%4"), "a/b%zz%4");
    }

    #[test]
    fn pair_subcommand() {
        assert_eq!(cli(&["pair"]).command, Some(CliCommand::Pair));
        assert_eq!(cli(&[]).command, None);
    }
}
