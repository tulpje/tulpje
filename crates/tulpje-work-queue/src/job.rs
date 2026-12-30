use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::{PgExecutor, PgPool, types::Json};
use std::{
    hash::{DefaultHasher, Hash, Hasher as _},
    time::Duration,
};
use uuid::Uuid;

use tulpje_framework::Error;

use crate::{
    job_builder::JobBuilder,
    job_result::{self, JobResult},
    task::Task,
};

pub(crate) const DEFAULT_PRIORITY: u8 = 50;
pub(crate) const DEFAULT_RETRIES: u8 = 3;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "job_status")]
#[sqlx(rename_all = "lowercase")]
pub enum JobStatus {
    Pending,
    Busy,
    Dead,
    Processed,
}
impl Copy for JobStatus {}

pub(crate) struct DbJob<T> {
    pub(crate) uuid: Uuid,
    pub(crate) queue: String,
    pub(crate) name: String,
    pub(crate) data: Json<T>,
    pub(crate) hash: Option<i64>,
    pub(crate) status: JobStatus,
    pub(crate) priority: i16,
    pub(crate) attempts_remaining: i16,
    pub(crate) created_at: jiff_sqlx::DateTime,
    pub(crate) last_retrieved_at: Option<jiff_sqlx::DateTime>,
    pub(crate) finished_at: Option<jiff_sqlx::DateTime>,
}

#[derive(Debug, Clone)]
pub struct Job<T> {
    pub uuid: Uuid,
    pub queue: String,
    pub name: String,
    pub data: T,
    pub hash: Option<u64>,
    pub status: JobStatus,
    pub priority: u8,
    pub attempts_remaining: u8,
    pub created_at: jiff::civil::DateTime,
    pub last_retrieved_at: Option<jiff::civil::DateTime>,
    pub finished_at: Option<jiff::civil::DateTime>,
}

impl<T> Job<T>
where
    T: Task + DeserializeOwned + Serialize + Hash + Send + Sync + Unpin,
{
    pub fn builder(queue: impl Into<String>, data: T) -> JobBuilder<T> {
        JobBuilder::new(queue, data)
    }

    pub async fn wait(
        &self,
        db: PgPool,
    ) -> Result<JobResult, Box<dyn std::error::Error + Send + Sync>> {
        loop {
            let job = find_by_uuid::<T>(&db, self.uuid)
                .await?
                .ok_or_else(|| format!("couldn't find job {}", self.uuid))?;

            if job.status == JobStatus::Processed || job.status == JobStatus::Dead {
                break;
            }

            tracing::debug!(
                "waiting for job {} ({}) on queue {} to complete",
                self.uuid,
                self.name,
                self.queue
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        Ok(job_result::find_latest_by_job_uuid(&db, self.uuid)
            .await?
            .ok_or_else(|| format!("couldn't find result for job {}", self.uuid))?)
    }
}

impl<T> From<DbJob<T>> for Job<T> {
    fn from(value: DbJob<T>) -> Self {
        Self {
            uuid: value.uuid,
            queue: value.queue,
            name: value.name,
            data: value.data.into_inner(),
            hash: value.hash.map(|v| v as u64),
            status: value.status,
            priority: value.priority as u8,
            attempts_remaining: value.attempts_remaining as u8,
            created_at: value.created_at.to_jiff(),
            last_retrieved_at: value.last_retrieved_at.map(|v| v.to_jiff()),
            finished_at: value.finished_at.map(|v| v.to_jiff()),
        }
    }
}

pub(crate) struct JobRunData<T> {
    pub(crate) uuid: Uuid,
    pub(crate) name: String,
    pub(crate) data: T,
    pub(crate) attempts_remaining: u8,
}

pub async fn create<T>(
    exec: impl PgExecutor<'_>,
    queue: impl Into<String>,
    data: T,
    priority: u8,
    attempts_remaining: u8,
) -> Result<Job<T>, Error>
where
    T: Task + Hash + Serialize + DeserializeOwned + Send + Sync + Unpin,
{
    let job_hash = T::unique().then(|| {
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        hasher.finish() as i64
    });

    Ok(sqlx::query_file_as!(
        DbJob,
        "src/queries/job__insert.sql",
        queue.into(),
        T::name(),
        Json(data) as _,
        job_hash,
        i16::from(priority),
        i16::from(attempts_remaining),
    )
    .fetch_one(exec)
    .await?
    .into())
}

pub(crate) async fn update(
    exec: impl PgExecutor<'_>,
    uuid: Uuid,
    status: JobStatus,
) -> Result<bool, Error> {
    Ok(
        sqlx::query_file!("src/queries/job__update.sql", uuid, status as JobStatus)
            .execute(exec)
            .await?
            .rows_affected()
            > 0,
    )
}

pub(crate) async fn find_by_uuid<T>(
    exec: impl PgExecutor<'_>,
    uuid: Uuid,
) -> Result<Option<Job<T>>, Error>
where
    T: DeserializeOwned + Send + Sync + Unpin,
{
    Ok(
        sqlx::query_file_as!(DbJob, "src/queries/job__select_by_uuid.sql", uuid)
            .map(|v| v.into())
            .fetch_optional(exec)
            .await?,
    )
}

pub(crate) async fn fetch_and_lock<T>(
    exec: impl PgExecutor<'_>,
    queue: &str,
) -> Result<Option<JobRunData<T>>, Error>
where
    T: for<'de> Deserialize<'de> + Send + Unpin,
{
    sqlx::query_file!("src/queries/job__fetch_and_lock.sql", queue)
        .fetch_optional(exec)
        .await?
        .map(|rec| -> Result<JobRunData<T>, Error> {
            Ok(JobRunData {
                uuid: rec.uuid,
                name: rec.name,
                data: serde_json::from_value(rec.data)?,
                attempts_remaining: rec.attempts_remaining as u8,
            })
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_create(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let job = create(&db, "test", String::from("foo"), 5, 3).await?;

        assert_eq!(job.queue, "test");
        assert_eq!(job.name, "string");
        assert_eq!(job.data, "foo");
        assert!(job.hash.is_none());

        Ok(())
    }

    #[derive(Serialize, Deserialize)]
    struct UniqueJob {
        unique_key: u8,
        other_val: u8,
    }
    impl UniqueJob {
        fn new(unique_key: u8, other_val: u8) -> Self {
            Self {
                unique_key,
                other_val,
            }
        }
    }
    impl Hash for UniqueJob {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            state.write_u8(self.unique_key);
        }
    }
    impl Task for UniqueJob {
        fn name() -> &'static str {
            "unique_job"
        }

        fn unique() -> bool {
            true
        }
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_create_unique(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let job = create(&db, "test", UniqueJob::new(6, 7), 5, 3).await?;

        assert!(job.hash.is_some(), "job hash missing");

        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_create_unique_duplicate_update(
        db: sqlx::PgPool,
    ) -> Result<(), tulpje_framework::Error> {
        let initial_job = create(&db, "test", UniqueJob::new(6, 7), 4, 2).await?;
        let updated_job = create(&db, "test", UniqueJob::new(6, 8), 5, 3).await?;

        assert_eq!(
            initial_job.uuid, updated_job.uuid,
            "updated job has different uuid"
        );
        assert_eq!(updated_job.data.unique_key, 6, "unique_key changed");
        assert_eq!(
            updated_job.data.other_val, 8,
            "other_val did not get updated"
        );
        assert_eq!(updated_job.priority, 5);
        assert_eq!(updated_job.attempts_remaining, 3);
        assert!(updated_job.hash.is_some(), "job hash missing");

        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_find_by_uuid(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let uuid = create(&db, "test", String::from("foo"), 5, 3).await?.uuid;

        let job = find_by_uuid::<String>(&db, uuid)
            .await?
            .expect("job not found");
        assert_eq!(job.queue, "test");

        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_update(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let uuid = create(&db, "test", String::from("foo"), 5, 3).await?.uuid;

        assert!(update(&db, uuid, JobStatus::Busy).await?);
        let job = find_by_uuid::<String>(&db, uuid)
            .await?
            .expect("job not found");
        assert_eq!(job.status, JobStatus::Busy);

        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_fetch_and_lock(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let job_1 = create(&db, "test", String::from("foo"), 5, 3).await?;
        let job_2 = create(&db, "test", String::from("foo"), 5, 3).await?;

        let locked_job_1: JobRunData<String> = fetch_and_lock(&db, "test")
            .await?
            .expect("locked_job_1 should not be None");

        let locked_job_2: JobRunData<String> = fetch_and_lock(&db, "test")
            .await?
            .expect("locked_job_2 should not be None");

        assert_eq!(locked_job_1.uuid, job_1.uuid);
        assert_eq!(locked_job_2.uuid, job_2.uuid);

        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_fetch_and_lock_priority(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        create(&db, "test", String::from("foo"), 5, 3).await?;
        let job_2 = create(&db, "test", String::from("foo"), 99, 3).await?;

        let locked_job: JobRunData<String> = fetch_and_lock(&db, "test")
            .await?
            .expect("locked_job should not be None");

        assert_eq!(locked_job.uuid, job_2.uuid);

        Ok(())
    }
}
