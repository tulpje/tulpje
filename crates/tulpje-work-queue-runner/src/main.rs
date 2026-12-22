use std::str::FromStr;

use clap::Parser;


use tulpje_common::version;

use tokio::signal::unix::SignalKind;

#[derive(Debug, Parser)]
struct Args {
    #[arg(short, long, value_parser = QueueConfig::from_str)]
    queue: Vec<QueueConfig>,
}

#[derive(Debug, Clone)]
struct QueueConfig {
    name: String,
    parallelism: u8,
}

impl FromStr for QueueConfig {
    type Err = Box<dyn std::error::Error + Send + Sync>;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (name, parallelism_str) = s
            .split_once(",")
            .ok_or_else(|| format!("{s} does not have format <name>,<parallelism>"))?;

        let parallelism: u8 = parallelism_str
            .parse()
            .map_err(|err| format!("couldn't parse {parallelism_str} into u8: {err}"))?;

        Ok(Self {
            name: name.to_owned(),
            parallelism,
        })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // set-up logging
    tulpje_common::logging::init();
    tracing::info!("starting tulpje-work-queue-runner {} ...", version!());

    let args = Args::try_parse()?;
    println!("{args:?}");

    // register signal handlers
    let mut sigterm = tokio::signal::unix::signal(SignalKind::terminate())
        .expect("error registering SIGTERM handler");
    let mut sigint = tokio::signal::unix::signal(SignalKind::interrupt())
        .expect("error registering SIGINT (Ctrl+C) handler");

    // listen for SIGTERM/SIGINT signal
    {
        tokio::select! {
            _ = sigint.recv() => {},
            _ = sigterm.recv() => {},
        }
        tracing::info!("shutting down...");
    }

    Ok(())
}
