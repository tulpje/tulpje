use serde::Deserialize;
use std::time::Instant;

use tulpje_framework::Error;

use crate::{
    job::{self, JobStatus},
    job_result,
};

async fn process_job<T, F, Fut>(db: &sqlx::PgPool, queue: &str, func: F) -> Result<(), Error>
where
    T: for<'de> Deserialize<'de> + Send + Unpin,
    F: FnOnce(T) -> Fut,
    Fut: Future<Output = Result<String, Error>>,
{
    let mut tx = db.begin().await?;

    let Some(job) = job::fetch_and_lock(&mut *tx, queue).await? else {
        return Ok(());
    };

    let instant_before = Instant::now();
    let (job_status, additional_info) = match func(job.data).await {
        Ok(additional_info) => (JobStatus::Processed, additional_info),
        Err(err) if job.attempts_remaining == 0 => (JobStatus::Dead, err.to_string()),
        Err(err) => (JobStatus::Pending, err.to_string()),
    };
    let duration_ms = instant_before.elapsed().as_millis();

    job::update(&mut *tx, job.uuid, job_status).await?;
    job_result::store(
        &mut *tx,
        job.uuid,
        job_status == JobStatus::Processed,
        duration_ms.clamp(u64::MIN.into(), u64::MAX.into()) as u64,
        additional_info,
    )
    .await?;

    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_job_runs_successfully(
        db: sqlx::PgPool,
    ) -> Result<(), Box<tulpje_framework::Error>> {
        let job_uuid = job::create(&db, "test", "job", String::from("foo"), 5, 3, false)
            .await?
            .uuid;
        process_job(&db, "test", async |_: String| Ok("success".into())).await?;

        let result = job_result::find_by_job_uuid(&db, job_uuid)
            .await?
            .first()
            .expect("should have a result")
            .to_owned();
        assert_eq!(result.additional_info, "success");

        Ok(())
    }
}
