use pluralkit_rs::models::{PluralKitUuid, marker::SystemMarker};
use tulpje_framework::Error;
use twilight_model::id::{
    Id,
    marker::{ChannelMarker, GuildMarker},
};

use tulpje_lib::db::DbId;

pub(crate) async fn save_notify_channel(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
    channel_id: Id<ChannelMarker>,
) -> Result<(), Error> {
    sqlx::query!(
        "INSERT INTO pk_notify_channels (guild_id, channel_id) VALUES ($1, $2) ON CONFLICT (guild_id) DO UPDATE SET channel_id = $2",
        i64::from(DbId(guild_id)),
        i64::from(DbId(channel_id)),
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn get_notify_channel(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
) -> Result<Option<DbId<ChannelMarker>>, Error> {
    let result = sqlx::query_scalar!(
        "SELECT channel_id FROM pk_notify_channels WHERE guild_id = $1",
        i64::from(DbId(guild_id)),
    )
    .fetch_optional(db)
    .await?;

    Ok(result.map(DbId::<ChannelMarker>::from))
}

pub(crate) async fn delete_notify_channel(
    db: &sqlx::PgPool,
    channel_id: Id<ChannelMarker>,
) -> Result<bool, Error> {
    Ok(sqlx::query!(
        r#"
            DELETE FROM
                pk_notify_channels
            WHERE
                channel_id = $1
        "#,
        i64::from(DbId(channel_id))
    )
    .execute(db)
    .await?
    .rows_affected()
        > 0)
}

pub(crate) async fn delete_notify_systems(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
) -> Result<bool, Error> {
    Ok(sqlx::query!(
        r#"
            DELETE FROM
                pk_notify_systems
            WHERE
                guild_id = $1
        "#,
        i64::from(DbId(guild_id))
    )
    .execute(db)
    .await?
    .rows_affected()
        > 0)
}

pub(crate) async fn add_notify_system(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<(), Error> {
    sqlx::query!(
        "INSERT INTO pk_notify_systems (guild_id, system_uuid) VALUES ($1, $2) ON CONFLICT (guild_id, system_uuid) DO UPDATE SET system_uuid = $2",
        i64::from(DbId(guild_id)),
        *system_uuid,
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn remove_notify_system(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<(), Error> {
    sqlx::query!(
        "DELETE FROM pk_notify_systems WHERE guild_id = $1 AND system_uuid = $2",
        i64::from(DbId(guild_id)),
        *system_uuid,
    )
    .execute(db)
    .await?;

    Ok(())
}

#[expect(dead_code, reason = "useful utility function")]
pub(crate) async fn remove_notify_system_from_guilds(
    db: &sqlx::PgPool,
    system_uuid: PluralKitUuid<SystemMarker>,
    guilds: Vec<Id<GuildMarker>>,
) -> Result<(), Error> {
    let guild_ids: Vec<_> = guilds.into_iter().map(|id| i64::from(DbId(id))).collect();
    sqlx::query!(
        "DELETE FROM pk_notify_systems WHERE system_uuid = $1 AND guild_id = ANY($2)",
        *system_uuid,
        &guild_ids
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn remove_notify_system_from_all_guilds(
    db: &sqlx::PgPool,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<(), Error> {
    sqlx::query!(
        "DELETE FROM pk_notify_systems WHERE system_uuid = $1",
        *system_uuid,
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn get_notify_systems(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
) -> Result<Vec<PluralKitUuid<SystemMarker>>, Error> {
    Ok(sqlx::query_scalar!(
        r#"
            SELECT
                system_uuid AS "system_uuid: PluralKitUuid<SystemMarker>"
            FROM
                pk_notify_systems
            INNER JOIN
                guilds
            ON
                guilds.guild_id = pk_notify_systems.guild_id
            WHERE
                pk_notify_systems.guild_id = $1
            AND
                guilds.deleted_at IS NULL
        "#,
        i64::from(DbId(guild_id)),
    )
    .fetch_all(db)
    .await?)
}

pub(crate) async fn does_guild_follow(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar!(
        r#"
            SELECT
                COUNT(id) AS "count!"
            FROM
                pk_notify_systems
            WHERE
                guild_id = $1 AND system_uuid = $2
        "#,
        i64::from(DbId(guild_id)),
        *system_uuid,
    )
    .fetch_one(db)
    .await?
        > 0)
}

pub(crate) async fn get_guild_follow_count(
    db: &sqlx::PgPool,
    guild_id: Id<GuildMarker>,
) -> Result<usize, Error> {
    Ok(sqlx::query_scalar!(
        r#"
            SELECT
                COUNT(id) AS "count!"
            FROM
                pk_notify_systems
            WHERE
                guild_id = $1
        "#,
        i64::from(DbId(guild_id))
    )
    .fetch_one(db)
    .await? as usize)
}

pub(crate) async fn get_notify_guilds_for_system(
    db: &sqlx::PgPool,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<Vec<Id<GuildMarker>>, Error> {
    Ok(sqlx::query_scalar!(
        "SELECT guild_id FROM pk_notify_systems WHERE system_uuid = $1",
        *system_uuid
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|id| *DbId::from(id))
    .collect())
}
