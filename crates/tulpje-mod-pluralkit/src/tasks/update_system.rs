use std::{sync::Arc, time::Instant};

use pluralkit_rs::{
    PluralKit,
    models::{PluralKitError, PluralKitUuid, marker::SystemMarker},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use tulpje_work_queue::{Handler, Info, Task};

use crate::db;

#[derive(Debug, Deserialize, Serialize, Hash)]
pub struct UpdateSystem {
    pub uuid: PluralKitUuid<SystemMarker>,
}

impl Task for UpdateSystem {
    fn name() -> &'static str {
        "update_system"
    }
}

pub struct UpdateSystemHandler {
    db: PgPool,
    pk: Arc<PluralKit>,
}

impl UpdateSystemHandler {
    pub fn new(db: PgPool, pk: Arc<PluralKit>) -> Self {
        Self { db, pk }
    }

    async fn update(
        &self,
        uuid: PluralKitUuid<SystemMarker>,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        match self.pk.get_system(&uuid.into()).await {
            Ok(response) => {
                db::update_system(&self.db, &response.model().await?.into()).await?;
                Ok(format!("system {} updated", uuid))
            }
            // 20001 = system not found
            Err(PluralKitError::PluralKit { code: 20001, .. }) => {
                db::touch_system(&self.db, uuid).await?;
                Ok(format!("system {} not found", uuid))
            }
            Err(err) => Err(err.into()),
        }
    }
}

#[async_trait::async_trait]
impl Handler<UpdateSystem> for UpdateSystemHandler {
    async fn handle(
        &self,
        data: UpdateSystem,
        _info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        // used for metrics
        let before_instant = Instant::now();
        let prev_updated_at = db::get_system(&self.db, &data.uuid.into())
            .await?
            .ok_or_else(|| format!("system {} not present in database", data.uuid))?
            .updated_at
            .and_utc();

        tracing::info!("updating system {}", data.uuid);
        let result = self.update(data.uuid).await;

        // record metrics
        metrics::histogram!("pk:system-update-duration")
            .record(before_instant.elapsed().as_secs_f64());
        metrics::histogram!("pk:system-update-frequency").record(
            chrono::Utc::now()
                .signed_duration_since(prev_updated_at)
                .as_seconds_f64(),
        );

        // return actual result
        result
    }
}
