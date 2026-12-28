use std::{collections::HashMap, marker::PhantomData, sync::Arc};

use serde::de::DeserializeOwned;
use sqlx::PgPool;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::{info::Info, task::Task, worker::Worker};

pub struct QueueConfig {
    name: String,
    workers: u8,
}

#[async_trait::async_trait]
pub trait Handler<T>
where
    T: DeserializeOwned + Send + Sync,
{
    async fn handle(
        &self,
        data: T,
        info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>>;
}

#[async_trait::async_trait]
pub(crate) trait InternalHandler {
    async fn handle(
        &self,
        data: serde_json::Value,
        info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>>;
}

struct TypedHandler<T>
where
    T: DeserializeOwned + Send + Sync,
{
    handler: Box<dyn Handler<T> + Send + Sync>,
    phantom: PhantomData<T>,
}

impl<T> TypedHandler<T>
where
    T: DeserializeOwned + Send + Sync,
{
    fn new<H>(handler: H) -> Self
    where
        H: Handler<T> + Send + Sync + 'static,
    {
        Self {
            handler: Box::new(handler),
            phantom: PhantomData::<T>,
        }
    }
}

#[async_trait::async_trait]
impl<T> InternalHandler for TypedHandler<T>
where
    T: DeserializeOwned + Send + Sync,
{
    async fn handle(
        &self,
        data: serde_json::Value,
        info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        self.handler
            .handle(serde_json::from_value(data)?, info)
            .await
    }
}

pub struct WorkerManager {
    db: PgPool,
    queues: HashMap<String, QueueConfig>,
    handlers: Arc<HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>>,
    shutdown: CancellationToken,
    worker_handles: JoinSet<Result<(), Box<dyn std::error::Error + Send + Sync>>>,
}

impl WorkerManager {
    fn new(
        db: PgPool,
        queues: Vec<QueueConfig>,
        handlers: HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>,
    ) -> Self {
        Self {
            db,
            queues: queues.into_iter().map(|v| (v.name.clone(), v)).collect(),
            handlers: Arc::new(handlers),

            shutdown: CancellationToken::new(),
            worker_handles: JoinSet::new(),
        }
    }

    pub fn build(db: PgPool) -> WorkerManagerBuilder {
        WorkerManagerBuilder::new(db)
    }

    pub async fn start(&mut self) {
        for queue in self.queues.values() {
            for num in 0..queue.workers {
                let worker_db = self.db.clone();
                let worker_handlers = Arc::clone(&self.handlers);
                let worker_shutdown = self.shutdown.clone();
                let worker_queue_name = queue.name.clone();

                self.worker_handles.spawn(
                    Worker::new(
                        worker_db,
                        worker_handlers,
                        worker_shutdown,
                        worker_queue_name,
                        num,
                    )
                    .run(),
                );
            }
        }
    }

    pub async fn shutdown(self) -> Result<(), tulpje_framework::Error> {
        self.shutdown.cancel();
        for result in self.worker_handles.join_all().await {
            if let Err(err) = result {
                tracing::error!("error shutting down worker: {err}");
            }
        }
        Ok(())
    }
}

pub struct WorkerManagerBuilder {
    db: PgPool,
    queues: Vec<QueueConfig>,
    handlers: HashMap<&'static str, Box<dyn InternalHandler + Send + Sync>>,
}

impl WorkerManagerBuilder {
    pub fn new(db: PgPool) -> Self {
        Self {
            db,
            queues: Vec::new(),
            handlers: HashMap::new(),
        }
    }

    #[must_use]
    pub fn handle<T, H>(mut self, handler: H) -> Self
    where
        T: Task + DeserializeOwned + Send + Sync + 'static,
        H: Handler<T> + Send + Sync + 'static,
    {
        self.handlers
            .insert(T::name(), Box::new(TypedHandler::new(handler)));
        self
    }

    #[must_use]
    pub fn queue(mut self, name: String, workers: u8) -> Self {
        self.queues.push(QueueConfig { name, workers });
        self
    }

    #[must_use]
    pub fn build(self) -> WorkerManager {
        WorkerManager::new(self.db, self.queues, self.handlers)
    }
}

impl From<WorkerManagerBuilder> for WorkerManager {
    fn from(value: WorkerManagerBuilder) -> Self {
        value.build()
    }
}
