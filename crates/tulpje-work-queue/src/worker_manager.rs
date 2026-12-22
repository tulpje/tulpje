use std::collections::HashMap;

use sqlx::PgPool;

pub struct QueueConfig {
    name: String,
    workers: u8,
}

pub struct WorkerManager {
    db: PgPool,
    queues: HashMap<String, QueueConfig>,
}

impl WorkerManager {
    fn new(db: PgPool, queues: Vec<QueueConfig>) -> Self {
        Self {
            db,
            queues: queues.into_iter().map(|v| (v.name.clone(), v)).collect(),
        }
    }

    pub fn build(db: PgPool) -> WorkerManagerBuilder {
        WorkerManagerBuilder::new(db)
    }

    pub async fn start(&self) {}

    pub async fn shutdown(&self) -> Result<(), tulpje_framework::Error> {
        Ok(())
    }
}

pub struct WorkerManagerBuilder {
    db: PgPool,
    queues: Vec<QueueConfig>,
}

impl WorkerManagerBuilder {
    pub fn new(db: PgPool) -> Self {
        Self {
            db,
            queues: Vec::new(),
        }
    }

    #[must_use]
    pub fn handle<T>(
        mut self,
        handler: impl AsyncFnOnce(T) -> Result<String, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        self
    }

    #[must_use]
    pub fn queue(mut self, name: String, workers: u8) -> Self {
        self.queues.push(QueueConfig { name, workers });
        self
    }

    #[must_use]
    pub fn build(self) -> WorkerManager {
        WorkerManager::new(self.db, self.queues)
    }
}

impl From<WorkerManagerBuilder> for WorkerManager {
    fn from(value: WorkerManagerBuilder) -> Self {
        value.build()
    }
}
