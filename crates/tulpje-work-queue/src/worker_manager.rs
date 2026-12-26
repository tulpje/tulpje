use sqlx::PgPool;

pub struct WorkerManager {
    db: PgPool,
}

impl WorkerManager {
    pub fn new(db: PgPool) -> Self {
        Self { db }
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
}

impl WorkerManagerBuilder {
    pub fn new(db: PgPool) -> Self {
        Self { db }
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
        self
    }

    #[must_use]
    pub fn build(self) -> WorkerManager {
        WorkerManager::new(self.db)
    }
}

impl From<WorkerManagerBuilder> for WorkerManager {
    fn from(value: WorkerManagerBuilder) -> Self {
        value.build()
    }
}
