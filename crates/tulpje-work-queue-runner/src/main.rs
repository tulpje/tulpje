use clap::Parser;
use pluralkit_rs::PluralKit;
use sqlx::{
    ConnectOptions as _,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{str::FromStr, sync::Arc, time::Duration};
use tokio::signal::unix::SignalKind;
use tracing::log::LevelFilter;

use tulpje_common::version;
use tulpje_mod_pluralkit::tasks::{
    cleanup_systems::CleanupSystemsHandler,
    send_front_change_notification::SendFrontChangeNotificationHandler,
    sync_fronter_category::SyncFronterCategoryHandler, update_fronters::UpdateFrontersHandler,
    update_system::UpdateSystemHandler,
};
use tulpje_work_queue::WorkerManager;

use crate::config::Config;

mod config;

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
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // set-up logging
    tulpje_common::logging::init();
    tracing::info!("starting tulpje-work-queue-runner {} ...", version!());

    // parse command line arguments
    let args = Args::try_parse()?;

    // create config from environment vars
    let config = Config::load().expect("error loading config");

    // create postgres connection
    let connect_opts = config
        .database_url
        .parse::<PgConnectOptions>()
        .unwrap_or_else(|_| panic!("couldn't parse db url: {}", config.database_url))
        .log_statements(LevelFilter::Trace)
        .log_slow_statements(LevelFilter::Warn, Duration::from_secs(5));
    let db = PgPoolOptions::new()
        .max_connections(5)
        .connect_with(connect_opts)
        .await
        .expect("error connecting to db");

    // set up pluralkit api client
    let pk = Arc::new(
        PluralKit::builder()
            .user_agent(format!("tulpje/{}", version!()))
            .build()
            .expect("failed to create PluralKit client"),
    );

    // set up discord api client
    let discord = Arc::new(
        twilight_http::Client::builder()
            .proxy(config.discord_proxy, true)
            .token(config.discord_token)
            .ratelimiter(None)
            .build(),
    );

    // assemble the work manager
    let mut mgr = WorkerManager::build(db.clone())
        .handle(CleanupSystemsHandler::new(db.clone()))
        .handle(UpdateSystemHandler::new(db.clone(), Arc::clone(&pk)))
        .handle(UpdateFrontersHandler::new(db.clone(), Arc::clone(&pk)))
        .handle(SyncFronterCategoryHandler::new(
            db.clone(),
            Arc::clone(&discord),
        ))
        .handle(SendFrontChangeNotificationHandler::new(
            db.clone(),
            Arc::clone(&discord),
        ));
    for queue in args.queue {
        mgr = mgr.queue(queue.name, queue.parallelism);
    }
    let mut mgr = mgr.build();

    // start the work manager
    mgr.start().await;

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

    // shut down
    tracing::info!("shutting down...");
    mgr.shutdown().await?;

    Ok(())
}
