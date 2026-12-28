use std::time::Duration;

use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tulpje_framework::Error;
use tulpje_lib::context::TaskContext;
use tulpje_work_queue::Job;

use crate::{db, tasks::update_system::UpdateSystem};

async fn tick(ctx: &TaskContext) -> Result<(), Error> {
    let systems_to_update = db::get_systems_to_update(&ctx.services.db).await?;

    let outdated_systems = db::get_outdated_system_count(&ctx.services.db).await?;
    metrics::counter!("pk:outdated-systems").absolute(outdated_systems as u64);

    for system in &systems_to_update {
        if let Err(err) = Job::builder("pluralkit", UpdateSystem { uuid: system.uuid })
            .create(&ctx.services.db)
            .await
        {
            tracing::error!("error queueing system update for {}: {}", system.uuid, err);
        };
    }

    Ok(())
}

pub(crate) async fn start(ctx: TaskContext, shutdown: CancellationToken) -> Result<(), Error> {
    let mut interval = tokio::time::interval(Duration::from_mins(10));
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = interval.tick() => {
                if let Err(err) = tick(&ctx).await {
                    tracing::warn!("error queueing system updates: {err}");
                }
            }
            () = shutdown.cancelled() => break,
        }
    }

    Ok(())
}
