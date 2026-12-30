use sqlx::PgExecutor;
use uuid::Uuid;

use tulpje_framework::Error;

#[derive(Debug)]
struct DbJobResult {
    uuid: Uuid,
    job_uuid: Uuid,
    success: bool,
    created_at: jiff_sqlx::DateTime,
    duration: i64,
    additional_info: String,
}

#[derive(Debug, Clone)]
pub struct JobResult {
    pub uuid: Uuid,
    pub job_uuid: Uuid,
    pub success: bool,
    pub created_at: jiff::civil::DateTime,
    pub duration: u64,
    pub additional_info: String,
}

impl From<DbJobResult> for JobResult {
    fn from(value: DbJobResult) -> Self {
        Self {
            uuid: value.uuid,
            job_uuid: value.job_uuid,
            success: value.success,
            created_at: value.created_at.to_jiff(),
            duration: value.duration as u64,
            additional_info: value.additional_info,
        }
    }
}

pub(crate) async fn store(
    exec: impl PgExecutor<'_>,
    job_uuid: Uuid,
    success: bool,
    duration: u64,
    additional_info: impl Into<String>,
) -> Result<Uuid, Error> {
    Ok(sqlx::query_file_scalar!(
        "src/queries/job_result__insert.sql",
        job_uuid,
        success,
        duration as i64,
        additional_info.into()
    )
    .fetch_one(exec)
    .await?)
}

pub(crate) async fn find_by_job_uuid(
    exec: impl PgExecutor<'_>,
    job_uuid: Uuid,
) -> Result<Vec<JobResult>, Error> {
    Ok(sqlx::query_file_as!(
        DbJobResult,
        "src/queries/job_result__select_by_job_uuid.sql",
        job_uuid
    )
    .map(|v| v.into())
    .fetch_all(exec)
    .await?)
}

pub(crate) async fn find_latest_by_job_uuid(
    exec: impl PgExecutor<'_>,
    job_uuid: Uuid,
) -> Result<Option<JobResult>, Error> {
    Ok(sqlx::query_file_as!(
        DbJobResult,
        "src/queries/job_result__select_latest_by_job_uuid.sql",
        job_uuid
    )
    .map(|v| v.into())
    .fetch_optional(exec)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_store(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let uuid = crate::job::create(&db, "test", String::from("foo"), 5, 3)
            .await?
            .uuid;

        store(&db, uuid, true, 17, "done").await?;
        Ok(())
    }

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_find_by_job_uuid(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let uuid = crate::job::create(&db, "test", String::from("foo"), 5, 3)
            .await?
            .uuid;

        store(&db, uuid, true, 17, "done").await?;
        let results = find_by_job_uuid(&db, uuid).await?;

        assert_eq!(results.len(), 1);
        Ok(())
    }
}
