use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tulpje_framework::Error;
use tulpje_lib::context::TaskContext;
use tulpje_work_queue::{Handler, Info, Job, Task};

use crate::db;

#[derive(Debug, Hash, Serialize, Deserialize)]
pub struct CleanupSystems;

impl Task for CleanupSystems {
    fn name() -> &'static str {
        "cleanup_systems"
    }
}

pub struct CleanupSystemsHandler {
    db: PgPool,
}

impl CleanupSystemsHandler {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

#[async_trait::async_trait]
impl Handler<CleanupSystems> for CleanupSystemsHandler {
    async fn handle(
        &self,
        _task: CleanupSystems,
        _info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let deleted = db::cleanup_systems(&self.db).await?;
        tracing::info!("cleaned up {deleted} systems");
        Ok(format!("cleaned up {deleted} systems"))
    }
}

// TODO: migrate fully to work queue once it implements cron jobs
pub(crate) async fn cleanup_systems(ctx: TaskContext) -> Result<(), Error> {
    let uuid = Job::builder("cleanup", CleanupSystems)
        .create(&ctx.services.db)
        .await?
        .uuid;

    tracing::info!("queued cleanup_systems job with uuid {uuid}");

    Ok(())
}
