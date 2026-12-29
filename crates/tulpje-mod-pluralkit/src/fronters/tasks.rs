use tulpje_lib::util::{ERROR_UNKNOWN_CHANNEL, get_json_error_code};
use twilight_http::Client;
use twilight_model::id::{
    Id,
    marker::{ChannelMarker, GuildMarker},
};

use tulpje_framework::Error;

use crate::fronters::{db::delete_fronter_category, shared::FrontersMember};

pub(crate) async fn update_fronters_for_guild(
    db: &sqlx::PgPool,
    client: &Client,
    guild_id: Id<GuildMarker>,
    category_id: Id<ChannelMarker>,
    members: &[FrontersMember],
) -> Result<(), Error> {
    let guild = client.guild(guild_id).await?.model().await?;

    let category = match client.channel(category_id).await {
        Ok(response) => response.model().await?,
        Err(err) if get_json_error_code(&err).is_some_and(|code| code == ERROR_UNKNOWN_CHANNEL) => {
            // channel was deleted removed it from fronter_categories
            tracing::info!(
                "received ERROR_UNKNOWN_CHANNEL for category {category_id} \
                in guild {guild_id}, removing from fronter category config"
            );
            delete_fronter_category(db, category_id)
                .await
                .map_err(|err| {
                    format!(
                        "error deleting fronter category {category_id} for guild {guild_id}: {err}"
                    )
                })?;
            return Ok(());
        }
        Err(err) => {
            return Err(format!(
                "error fetching fronter category {category_id} for guild {guild_id}: {err}",
            )
            .into());
        }
    };

    category.guild_id.ok_or_else(|| {
        format!(
            "caetgory {} for guild {} isn't a guild channel",
            category.id, guild.id
        )
    })?;

    super::shared::update_fronter_channels(client, &guild, &category, members)
        .await
        .map_err(|err| format!("error updating fronters for guild {}: {}", guild.id, err))?;

    tracing::info!("fronters updated in guild {}", guild.id);
    Ok(())
}
