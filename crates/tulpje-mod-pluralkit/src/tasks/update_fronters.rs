use std::{sync::Arc, time::Instant};

use pluralkit_rs::{
    PluralKit,
    models::{PluralKitUuid, marker::SystemMarker},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use tulpje_work_queue::{Handler, Info, Task};
use twilight_http::Client;

use crate::{
    db::{self, ModPkSystem},
    fronters::{
        db::get_fronters,
        shared::{FrontChange, GetSystemFrontersError, update_system_fronters},
        tasks::{
            notify_front_change, notify_front_private, notify_system_not_found,
            update_fronter_categories,
        },
    },
};

#[derive(Debug, Deserialize, Serialize, Hash)]
pub struct UpdateFronters {
    pub uuid: PluralKitUuid<SystemMarker>,
}

impl UpdateFronters {
    pub fn new(uuid: PluralKitUuid<SystemMarker>) -> Self {
        Self { uuid }
    }
}

impl Task for UpdateFronters {
    fn name() -> &'static str {
        "update_fronters"
    }
}

pub struct UpdateFrontersHandler {
    db: PgPool,
    pk: Arc<PluralKit>,
    discord: Arc<Client>,
}

impl UpdateFrontersHandler {
    pub fn new(db: PgPool, pk: Arc<PluralKit>, discord: Arc<Client>) -> Self {
        Self { db, pk, discord }
    }

    async fn update(
        &self,
        system: ModPkSystem,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        match update_system_fronters(&self.db, &system, &self.pk).await {
            Ok(FrontChange::Changed(switch)) => {
                update_fronter_categories(&self.db, &self.discord, &system, &switch).await?;
                notify_front_change(&self.db, &self.discord, &system, &switch).await?;
                Ok(format!("fronters changed for system {}", system.uuid))
            }
            Ok(FrontChange::Unchanged) => {
                Ok(format!("fronters unchanged for system {}", system.uuid))
            }
            Err(GetSystemFrontersError::Private(_)) => {
                notify_front_private(&self.db, &self.discord, &system).await?;
                Ok(format!("fronters for system {} private", system.uuid))
            }
            Err(GetSystemFrontersError::NotFound(_)) => {
                notify_system_not_found(&self.db, &self.discord, &system).await?;
                Ok(format!("system {} not found", system.uuid))
            }
            Err(err) => Err(format!("error updating system fronters: {err}").into()),
        }
    }
}

#[async_trait::async_trait]
impl Handler<UpdateFronters> for UpdateFrontersHandler {
    async fn handle(
        &self,
        data: UpdateFronters,
        _info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let system = db::get_system(&self.db, &data.uuid.into())
            .await?
            .ok_or_else(|| format!("system {} not present in database", data.uuid))?;

        // used for metrics
        let before_instant = Instant::now();
        let prev_updated_at = get_fronters(&self.db, system.uuid)
            .await?
            .map(|f| f.updated_at.and_utc());

        // store the result so we can do metrics tracking first
        let result = self.update(system).await;

        // record metrics
        metrics::histogram!("pk:front-update-duration")
            .record(before_instant.elapsed().as_secs_f64());
        // if we dont have a record of these fronters dont track the frequency
        if let Some(prev_updated_at) = prev_updated_at {
            metrics::histogram!("pk:front-update-frequency").record(
                chrono::Utc::now()
                    .signed_duration_since(prev_updated_at)
                    .as_seconds_f64(),
            );
        }

        result
    }
}
