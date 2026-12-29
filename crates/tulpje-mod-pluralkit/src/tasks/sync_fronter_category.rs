use std::sync::Arc;

use pluralkit_rs::models::{PluralKitUuid, marker::SystemMarker};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use twilight_http::Client;
use twilight_model::id::{
    Id,
    marker::{ChannelMarker, GuildMarker},
};

use tulpje_work_queue::{Handler, Info, Task};

use crate::fronters::{shared::Fronters, tasks::update_fronters_for_guild};

#[derive(Debug, Deserialize, Serialize, Hash)]
pub struct SyncFronterCategory {
    system_uuid: PluralKitUuid<SystemMarker>,
    guild_id: Id<GuildMarker>,
    category_id: Id<ChannelMarker>,
    fronters: Fronters,
}

impl SyncFronterCategory {
    pub(crate) fn new(
        system_uuid: PluralKitUuid<SystemMarker>,
        guild_id: Id<GuildMarker>,
        category_id: Id<ChannelMarker>,
        fronters: Fronters,
    ) -> Self {
        Self {
            system_uuid,
            guild_id,
            category_id,
            fronters,
        }
    }
}

impl Task for SyncFronterCategory {
    fn name() -> &'static str {
        "update_fronter_category"
    }
}

pub struct SyncFronterCategoryHandler {
    db: PgPool,
    discord: Arc<Client>,
}

impl SyncFronterCategoryHandler {
    pub fn new(db: PgPool, discord: Arc<Client>) -> Self {
        Self { db, discord }
    }
    async fn update(
        &self,
        system_uuid: PluralKitUuid<SystemMarker>,
        guild_id: Id<GuildMarker>,
        category_id: Id<ChannelMarker>,
        fronters: Fronters,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        update_fronters_for_guild(
            &self.db,
            &self.discord,
            guild_id,
            category_id,
            fronters.members(),
        )
        .await?;
        Ok(format!(
            "synced {} fronters to guild {guild_id} for system {system_uuid}",
            fronters.members().len()
        ))
    }
}

#[async_trait::async_trait]
impl Handler<SyncFronterCategory> for SyncFronterCategoryHandler {
    async fn handle(
        &self,
        data: SyncFronterCategory,
        _info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        metrics::counter!("pk:front-category", "type" => "total").increment(1);

        let result = self
            .update(
                data.system_uuid,
                data.guild_id,
                data.category_id,
                data.fronters,
            )
            .await;
        match result {
            Ok(_) => metrics::counter!("pk:front-category", "type" => "success").increment(1),
            Err(_) => metrics::counter!("pk:front-category", "type" => "error").increment(1),
        }

        result
    }
}
