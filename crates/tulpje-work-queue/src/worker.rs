use std::{any::TypeId, collections::HashMap, sync::Arc};

use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use crate::worker_manager::InternalHandler;

pub(crate) struct Worker {
    db: PgPool,
    handlers: Arc<HashMap<TypeId, Box<dyn InternalHandler + Send + Sync>>>,
    shutdown: CancellationToken,
    queue: String,
    num: u8,
}

impl Worker {
    pub(crate) fn new(
        db: PgPool,
        handlers: Arc<HashMap<TypeId, Box<dyn InternalHandler + Send + Sync>>>,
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

    pub(crate) async fn run(self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        loop {
            if self.shutdown.is_cancelled() {
                tracing::info!("{}-{} shutting down ...", self.queue, self.num);
                break;
            }
        }

        Ok(())
    }
}
