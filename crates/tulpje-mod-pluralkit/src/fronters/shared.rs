use std::collections::{HashMap, HashSet};

use chrono::{NaiveDateTime, Utc};
use jiff_chrono_conversions::ToChrono as _;
use pluralkit_rs::models::marker::{MemberMarker, SystemMarker};
use pluralkit_rs::models::{PluralKitId, PluralKitUuid, SwitchWithMembers};
use pluralkit_rs::{
    PluralKit,
    models::{Member, PluralKitError, SystemRef},
};
use serde::{Deserialize, Serialize};
use tracing::Level;
use twilight_http::Client;
use twilight_http::response::StatusCode;
use twilight_model::channel::{Channel, ChannelType};
use twilight_model::guild::Guild;
use twilight_model::id::Id;
use twilight_model::id::marker::{ChannelMarker, GuildMarker};

use tulpje_framework::Error;

use super::db;
use crate::db::ModPkSystem;
use tulpje_lib::{context::CommandContext, responses};

pub(super) async fn get_fronter_channels(
    client: &Client,
    guild: Id<GuildMarker>,
    cat_id: Id<ChannelMarker>,
) -> Result<Vec<Channel>, Error> {
    Ok(client
        .guild_channels(guild)
        .await
        .map_err(|err| format!("error fetching channels for {guild}: {err}"))?
        .models()
        .await
        .map_err(|err| format!("error deserialising channels for {guild}: {err}"))?
        .into_iter()
        .filter(|c| c.parent_id.is_some_and(|id| id == cat_id))
        .collect())
}

/// output additional debugging information to debug issues with fronter order
fn debug_fronter_order(
    guild: &Guild,
    fronter_channels: &[Channel],
    desired_fronters: &[&str],
    fronter_pos_map: &HashMap<&str, u16>,
) {
    tracing::trace!("fronters for '{}' ({})", guild.name, guild.id);
    tracing::trace!("  fronter_channels");
    let mut sorted_fronter_channels: Vec<_> = fronter_channels.to_vec();
    sorted_fronter_channels.sort_by_key(|c| c.position);

    for channel in sorted_fronter_channels {
        tracing::trace!(
            "    - channel {} ({}) position {:?}",
            channel.name.clone().unwrap_or_default(),
            channel.id,
            channel.position,
        );
    }

    tracing::trace!("  desired_fronters");
    for (position, fronter) in desired_fronters.iter().enumerate() {
        tracing::trace!("    - fronter {fronter} position {position}");
    }

    tracing::trace!("  fronter_pos_map");
    let mut sorted_fronter_pos_map: Vec<(&str, u16)> =
        fronter_pos_map.clone().into_iter().collect();
    sorted_fronter_pos_map.sort_by_key(|f| f.1);

    for (fronter, pos) in &sorted_fronter_pos_map {
        tracing::trace!("    - fronter {fronter} position {pos}");
    }
}

pub(super) async fn update_fronter_channels(
    client: &Client,
    guild: &Guild,
    cat: &Channel,
    members: &[FrontersMember],
) -> Result<(), Error> {
    let fronter_channels = get_fronter_channels(client, guild.id, cat.id).await?;
    let desired_fronters: Vec<_> = members.iter().map(FrontersMember::name).collect();

    let current_fronters: HashSet<&str> = fronter_channels
        .iter()
        .map(|c| c.name.as_ref().expect("guild channels have names").as_ref())
        .collect();

    // map fronter names to desired channel positions
    let mut fronter_channel_map: HashMap<&str, Channel> = fronter_channels
        .iter()
        .map(|c| {
            (
                c.name.as_ref().expect("guild channels have names").as_ref(),
                c.to_owned(),
            )
        })
        .collect();

    let fronter_pos_map: HashMap<&str, u16> = desired_fronters
        .iter()
        .enumerate()
        // WARN: could this result in a panic/error? usize into u16
        .map(|(k, v)| (v.to_owned(), k.try_into().unwrap()))
        .collect();

    if tracing::event_enabled!(Level::TRACE) {
        debug_fronter_order(
            guild,
            &fronter_channels,
            &desired_fronters,
            &fronter_pos_map,
        );
    }

    // calculate wanted changes
    let desired_fronters_set = HashSet::from_iter(desired_fronters);
    let delete_fronters = current_fronters.difference(&desired_fronters_set);
    let create_fronters = desired_fronters_set.difference(&current_fronters);

    // delete old channels
    for fronter in delete_fronters {
        #[expect(
            clippy::indexing_slicing,
            reason = "`delete_fronters` should only contain keys from `fronter_channel_map`"
        )]
        let channel = &fronter_channel_map[*fronter];

        client.delete_channel(channel.id).await.map_err(|err| {
            format!(
                "error deleting fronter channel {} in guild {}: {}",
                channel.id, guild.id, err
            )
        })?;

        fronter_channel_map.remove(*fronter);
    }

    // create new channels
    for fronter in create_fronters {
        let pos = fronter_pos_map
            .get(fronter)
            .expect("couldn't get position for fronter, this should never happen!");

        let channel = client
            .create_guild_channel(guild.id, fronter)
            .position(u64::from(*pos))
            .parent_id(cat.id)
            .kind(ChannelType::GuildVoice)
            .await
            .map_err(|err| {
                format!(
                    "error creating fronter channel for member {} in guild {}: {}",
                    fronter, guild.id, err
                )
            })?
            .model()
            .await
            .map_err(|err| {
                format!(
                    "error deserialising new fronter channel for member {} in guild {}: {}",
                    fronter, guild.id, err
                )
            })?;

        fronter_channel_map.insert(fronter.to_owned(), channel);
    }

    // update channel positions
    for (name, position) in fronter_pos_map {
        let channel = fronter_channel_map
            .get(&name)
            .expect("couldn't get channel from fronter_channel_map, this should never happen!")
            .to_owned();

        if channel.position.is_some_and(|p| p == i32::from(position)) {
            continue;
        }

        client
            .update_channel(channel.id)
            .position(u64::from(position))
            .await
            .map_err(|err| {
                format!(
                    "error moving fronter channel {} in guild {}: {}",
                    channel.id, guild.id, err
                )
            })?;
    }

    Ok(())
}

// check whether a system's front is private and if so
// inform the user with the specified message.
//
// returns true if front is private, with the assumption
// the calling functions early returns after
pub(crate) async fn handle_private_front(
    ctx: &CommandContext,
    system_ref: &SystemRef,
    message: &str,
) -> Result<bool, Error> {
    match ctx
        .services
        .pk
        .get_current_system_fronters(system_ref)
        .await
    {
        Ok(_) => Ok(false),
        // 30004 = private front
        Err(PluralKitError::PluralKit { code: 30004, .. }) => {
            responses::error(ctx, message).await?;
            Ok(true)
        }
        Err(err) => Err(err.into()),
    }
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum GetSystemFrontersError {
    #[error("fronters for system {0} are private")]
    Private(PluralKitUuid<SystemMarker>),
    #[error("system {0} not found")]
    NotFound(PluralKitUuid<SystemMarker>),
    #[error(transparent)]
    Other(#[from] Error),
}

#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub(crate) struct FrontersMember {
    pub(crate) id: PluralKitId<MemberMarker>,
    pub(crate) uuid: PluralKitUuid<MemberMarker>,
    pub(crate) name: String,
    pub(crate) display_name: Option<String>,
}

impl FrontersMember {
    pub(crate) fn name(&self) -> &str {
        self.display_name
            .as_ref()
            .map_or_else(|| &self.name, |display_name| display_name)
    }
}

impl From<Member> for FrontersMember {
    fn from(value: Member) -> Self {
        Self {
            id: value.id,
            uuid: value.uuid,
            name: value.name,
            display_name: value.display_name,
        }
    }
}

#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub(crate) enum Fronters {
    Some(Vec<FrontersMember>, NaiveDateTime),
    None,
}

impl Fronters {
    pub(crate) fn timestamp(&self) -> NaiveDateTime {
        match self {
            Self::Some(_, timestamp) => *timestamp,
            Self::None => Utc::now().naive_utc(),
        }
    }

    pub(crate) fn members(&self) -> &[FrontersMember] {
        match self {
            Self::Some(members, _) => members,
            Self::None => &[],
        }
    }
}

impl From<SwitchWithMembers> for Fronters {
    fn from(value: SwitchWithMembers) -> Self {
        Self::Some(
            value
                .members
                .into_iter()
                .map(FrontersMember::from)
                .collect(),
            value.timestamp.to_chrono(),
        )
    }
}

pub(crate) async fn get_system_fronters(
    client: &PluralKit,
    system_uuid: PluralKitUuid<SystemMarker>,
) -> Result<Fronters, GetSystemFrontersError> {
    let switch = match client
        .get_current_system_fronters(&system_uuid.into())
        .await
    {
        Ok(response) => {
            if response.response().status().as_u16() == StatusCode::NO_CONTENT {
                return Ok(Fronters::None);
            }

            Ok::<_, GetSystemFrontersError>(
                response
                    .model()
                    .await
                    .map_err(|err| GetSystemFrontersError::Other(err.into()))?,
            )
        }
        // handle private fronters
        // 30004 = private fronters
        Err(PluralKitError::PluralKit { code: 30004, .. }) => {
            Err(GetSystemFrontersError::Private(system_uuid))
        }
        // 20001 = system not found
        Err(PluralKitError::PluralKit { code: 20001, .. }) => {
            Err(GetSystemFrontersError::NotFound(system_uuid))
        }
        // directly return any other errors
        Err(err) => Err(GetSystemFrontersError::Other(err.into())),
    }?;

    Ok(Fronters::from(switch))
}

pub(crate) enum FrontChange {
    Unchanged,
    Changed(Fronters),
}

pub(crate) async fn update_system_fronters(
    db: &sqlx::PgPool,
    system: &ModPkSystem,
    client: &PluralKit,
) -> Result<FrontChange, GetSystemFrontersError> {
    let fronters: Fronters = match get_system_fronters(client, system.uuid).await {
        Ok(fronters) => Ok(fronters),
        Err(err @ GetSystemFrontersError::Private(uuid))
        | Err(err @ GetSystemFrontersError::NotFound(uuid)) => {
            // NOTE: if the fronters are private or the system deleted we still want to update the last_updated
            //       timestamp to avoid getting stuck on trying to update private fronts
            db::update_fronters_timestamp(db, uuid).await?;
            Err(err)
        }
        Err(err) => Err(err),
    }?;

    let fronter_uuids: Vec<_> = fronters.members().iter().map(|f| f.uuid).collect();

    if db::did_fronters_change(db, system.uuid, &fronter_uuids).await? {
        // update the fronters in the db if they changed
        db::update_fronters(db, system.uuid, &fronter_uuids).await?;
        Ok(FrontChange::Changed(fronters))
    } else {
        // otherwise just update the `updated_at` timestamp
        db::update_fronters_timestamp(db, system.uuid).await?;
        Ok(FrontChange::Unchanged)
    }
}
