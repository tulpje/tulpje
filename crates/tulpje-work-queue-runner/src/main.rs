use std::str::FromStr;

use clap::Parser;
use tokio::{
    signal::unix::SignalKind,
    task::{AbortHandle, JoinSet},
};
use tokio_util::sync::CancellationToken;

use tulpje_common::version;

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

    let mut runners = JoinSet::new();
    let mut handles: Vec<AbortHandle> = Vec::new();
    let cancel_token = CancellationToken::new();

    for queue_config in args.queue {
        for runner_num in 0..queue_config.parallelism {
            let child_token = cancel_token.child_token();
            let queue_name = queue_config.name.clone();

            handles.push(
                runners
                    .spawn(async move { queue_runner(queue_name, runner_num, child_token).await }),
            );
        }
    }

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
    }

    tracing::info!("shutting down...");
    cancel_token.cancel();

    Ok(())
}

async fn queue_runner(
    name: String,
    runner_num: u8,
    cancel_token: CancellationToken,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing::debug!("[{name}-{runner_num}] started");
    loop {
        if cancel_token.is_cancelled() {
            break;
        }
    }

    tracing::debug!("[{name}-{runner_num}] finished");
    Ok(())
}
