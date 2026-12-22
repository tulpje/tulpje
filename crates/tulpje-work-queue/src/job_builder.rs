use serde::{Serialize, de::DeserializeOwned};
use sqlx::PgExecutor;
use std::hash::Hash;

use crate::job::{self, Job};

#[derive(Debug, Clone)]
pub struct JobBuilder<T> {
    queue: String,
    name: String,
    data: T,
    priority: u8,
    retries: u8,
    unique: bool,
}

impl<T> JobBuilder<T> {
    pub fn new(queue: impl Into<String>, name: impl Into<String>, data: T) -> Self {
        Self {
            queue: queue.into(),
            name: name.into(),
            data,
            priority: job::DEFAULT_PRIORITY,
            retries: job::DEFAULT_RETRIES,
            unique: false,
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

    #[must_use]
    pub fn unique(mut self, unique: bool) -> Self {
        self.unique = unique;
        self
    }

    pub async fn create<U>(self, db: impl PgExecutor<'_>) -> Result<Job<T>, tulpje_framework::Error>
    where
        T: Hash + Serialize + DeserializeOwned + Send + Sync + Unpin,
    {
        job::create(
            db,
            self.queue,
            self.name,
            self.data,
            self.priority,
            self.retries,
            self.unique,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore]
    #[sqlx::test(migrations = "../../migrations")]
    async fn test_create(db: sqlx::PgPool) -> Result<(), tulpje_framework::Error> {
        let job = JobBuilder::new("test", "job", String::from("foo"))
            .create(&db)
            .await?;

        assert_eq!(job.queue, "test");
        assert_eq!(job.name, "job");
        assert_eq!(job.data, "foo");
        assert!(job.hash.is_none());

        Ok(())
    }
}
