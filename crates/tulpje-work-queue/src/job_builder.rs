use serde::{Serialize, de::DeserializeOwned};
use sqlx::PgExecutor;
use std::hash::Hash;

use crate::{
    job::{self, Job},
    task::Task,
};

#[derive(Debug, Clone)]
pub struct JobBuilder<T>
where
    T: Task + DeserializeOwned + Serialize + Hash + Send + Sync + Unpin,
{
    queue: String,
    data: T,
    priority: u8,
    retries: u8,
}

impl<T> JobBuilder<T>
where
    T: Task + DeserializeOwned + Serialize + Hash + Send + Sync + Unpin,
{
    pub fn new(queue: impl Into<String>, data: T) -> Self {
        Self {
            queue: queue.into(),
            data,
            priority: job::DEFAULT_PRIORITY,
            retries: job::DEFAULT_RETRIES,
        }
    }

    #[must_use]
    pub fn priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    #[must_use]
    pub fn retries(mut self, retries: u8) -> Self {
        self.retries = retries;
        self
    }

    pub async fn create(self, db: impl PgExecutor<'_>) -> Result<Job<T>, tulpje_framework::Error>
    where
        T: Task + Hash + Serialize + DeserializeOwned + Send + Sync + Unpin,
    {
        job::create(db, self.queue, self.data, self.priority, self.retries).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_create(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let job = JobBuilder::new("test", String::from("foo"))
            .create(&db)
            .await?;

        assert_eq!(job.queue, "test");
        assert_eq!(job.name, "string");
        assert_eq!(job.data, "foo");
        assert!(job.hash.is_none());

        Ok(())
    }
}
