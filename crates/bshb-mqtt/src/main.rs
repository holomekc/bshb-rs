//! `bshb-mqtt` binary.

use std::process::ExitCode;

use bshb_mqtt::config::{Cli, CliCommand, load_file, resolve};
use bshb_mqtt::{app, pairing};
use clap::Parser as _;
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let file = load_file(cli.config.as_deref())?;
    let config = resolve(file, cli.overrides)?;
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(&config.log_level))
        .unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        match cli.command.unwrap_or(CliCommand::Run) {
            CliCommand::Run => app::run(config).await,
            CliCommand::Pair => pairing::pair_command(&config.shc).await,
        }
    })
}
