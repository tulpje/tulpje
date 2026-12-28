use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use sqlx::PgPool;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;

use crate::{
    info::Info,
    job::{self, JobStatus},
    job_result,
    worker_manager::InternalHandler,
};

pub(crate) struct Worker {
    db: PgPool,
    handlers: Arc<HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>>,
    shutdown: CancellationToken,
    queue: String,
    num: u8,
}

impl Worker {
    pub(crate) fn new(
        db: PgPool,
        handlers: Arc<HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>>,
        shutdown: CancellationToken,
        queue: String,
        num: u8,
    ) -> Self {
        Self {
            db,
            handlers,
            shutdown,
            queue,
            num,
        }
    }

    async fn process(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let mut tx = self.db.begin().await?;

        // fetch a job
        let Some(job) = job::fetch_and_lock::<serde_json::Value>(&mut *tx, &self.queue).await?
        else {
            return Ok(false);
        };

        // find a handler
        let Some(handler) = self.handlers.get(job.name.as_str()) else {
            return Err(format!("no handler for job '{}' ({})", job.name, job.uuid).into());
        };

        // run and measure the job
        let instant_before = Instant::now();
        let handler_result = handler
            .handle(
                job.data,
                Info {
                    attempts_remaining: job.attempts_remaining,
                },
            )
            .await;
        let (job_status, additional_info) = match handler_result {
            Ok(additional_info) => (JobStatus::Processed, additional_info),
            Err(err) if job.attempts_remaining == 0 => {
                tracing::warn!(
                    "job '{}' ({}) dead (no tries remaining): {}",
                    job.name,
                    job.uuid,
                    err
                );
                (JobStatus::Dead, err.to_string())
            }
            Err(err) => {
                tracing::warn!(
                    "job '{}' ({}) failed ({} tries remaining): {}",
                    job.name,
                    job.uuid,
                    job.attempts_remaining,
                    err
                );
                (JobStatus::Pending, err.to_string())
            }
        };
        let duration_ms = instant_before.elapsed().as_millis();

        // store job results
        job::update(&mut *tx, job.uuid, job_status).await?;
        job_result::store(
            &mut *tx,
            job.uuid,
            job_status == JobStatus::Processed,
            duration_ms.clamp(u64::MIN.into(), u64::MAX.into()) as u64,
            additional_info,
        )
        .await?;

        // commit changes
        tx.commit().await?;

        tracing::info!(
            "{}-{} processed job {} in {}ms",
            self.queue,
            self.num,
            job.uuid,
            duration_ms
        );

        Ok(true)
    }

    pub(crate) async fn run(self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        tracing::info!("{}-{} starting ...", self.queue, self.num);

        // rate-limit fetching new jobs to one second if no new job was found
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            match self.process().await {
                Ok(processed_job) => {
                    if !processed_job {
                        interval.tick().await;
                    }
                }
                Err(err) => {
                    tracing::error!("{}-{} error processing job: {err}", self.queue, self.num);
                }
            }

            if self.shutdown.is_cancelled() {
                tracing::info!("{}-{} shutting down ...", self.queue, self.num);
                break;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::job_builder::JobBuilder;

    use super::*;

    struct NoopJobHandler;
    #[async_trait::async_trait]
    impl InternalHandler for NoopJobHandler {
        async fn handle(
            &self,
            _: serde_json::Value,
            _: Info,
        ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
            Ok("success".into())
        }
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_job_runs_successfully(
        db: sqlx::PgPool,
    ) -> Result<(), Box<tulpje_framework::Error>> {
        let job_uuid = JobBuilder::new("test", String::from("foo"))
            .create(&db)
            .await?
            .uuid;

        let handler: Box<dyn InternalHandler + Send + Sync> = Box::new(NoopJobHandler);
        let handlers: Arc<HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>> =
            Arc::new(HashMap::from([("string", handler)]));

        let runner = Worker::new(
            db.clone(),
            handlers,
            CancellationToken::new(),
            String::from("test"),
            0,
        );
        runner.process().await?;

        let result = job_result::find_by_job_uuid(&db, job_uuid)
            .await?
            .first()
            .expect("should have a result")
            .to_owned();
        assert_eq!(result.additional_info, "success");

        Ok(())
    }
}
