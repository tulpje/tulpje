use std::{slice, sync::Arc};

use pluralkit_rs::models::{PluralKitUuid, marker::SystemMarker};
use serde::{Deserialize, Serialize};

use sqlx::PgPool;
use tulpje_lib::util::{ERROR_UNKNOWN_CHANNEL, get_json_error_code, warning_message};
use tulpje_work_queue::{Handler, Info, Task};
use twilight_http::{Client, request::TryIntoRequest as _};
use twilight_model::{
    channel::{
        Message,
        message::{
            Component, Embed, MessageFlags,
            component::{Section, TextDisplay, Thumbnail, UnfurledMediaItem},
        },
    },
    id::{Id, marker::GuildMarker},
    util::Timestamp,
};
use twilight_util::builder::{
    embed::{EmbedBuilder, ImageSource},
    message::{ContainerBuilder, SeparatorBuilder},
};

use crate::{
    db::{ModPkSystem, get_system},
    fronters::shared::Fronters,
    notify::db::{delete_notify_channel, delete_notify_systems, get_notify_channel},
};

const MAX_FRONTERS_IN_MESSAGE: usize = 20;

// type of notification we're sending to the guild
#[derive(Debug, Clone, Deserialize, Serialize, Hash)]
pub(crate) enum GuildNotification {
    Switch(Fronters),
    NotFound,
    Private,
}

impl GuildNotification {
    /// description to use in logging
    pub(crate) fn description(&self) -> &'static str {
        match self {
            Self::Switch(_) => "switch",
            Self::Private => "front is private",
            Self::NotFound => "system not found",
        }
    }

    /// type field of the metric for this notification type
    pub(crate) fn metric_type(&self) -> &'static str {
        match self {
            Self::Switch(_) => "success",
            Self::NotFound => "notfound",
            Self::Private => "private",
        }
    }
}

#[expect(
    dead_code,
    reason = "want to keep the reference components v2 implementation around"
)]
fn create_front_change_component(
    system: &ModPkSystem,
    switch: &Fronters,
) -> Result<Component, Box<dyn std::error::Error + Send + Sync>> {
    let system_name = system.name.as_ref().unwrap_or(&system.id);
    let mut embed_lines = vec![format!("### Switch: {system_name}",)];

    for member in switch.members().iter().take(MAX_FRONTERS_IN_MESSAGE) {
        embed_lines.push(format!("* {}", member.name()));
    }

    if switch.members().len() > MAX_FRONTERS_IN_MESSAGE {
        embed_lines.push(format!(
            "-# and {} more",
            switch.members().len() - MAX_FRONTERS_IN_MESSAGE
        ));
    }

    let unix_time_secs = switch.timestamp().and_utc().timestamp();

    let front_list = TextDisplay {
        id: None,
        content: embed_lines.join("\n"),
    };

    // handle system avatar
    let front_component: Component = match &system.avatar {
        Some(url) => Section {
            id: None,
            components: vec![front_list.into()],
            accessory: Box::new(
                Thumbnail {
                    id: None,
                    description: Some(Some(format!("avatar for {system_name}"))),
                    media: UnfurledMediaItem {
                        url: url.clone(),
                        proxy_url: None,
                        height: None,
                        width: None,
                        content_type: None,
                    },
                    spoiler: None,
                }
                .into(),
            ),
        }
        .into(),
        None => front_list.into(),
    };

    Ok(ContainerBuilder::new()
        .component(front_component)
        .component(SeparatorBuilder::new().divider(false).build())
        .component(TextDisplay {
            id: None,
            content: format!("-# <t:{unix_time_secs}:f>"),
        })
        .build()
        .into())
}

// NOTE: We're using this because new components don't show in
//       mobile notifications and embeds do
pub(crate) fn create_front_change_embed(
    system: &ModPkSystem,
    fronters: &Fronters,
) -> Result<Embed, Box<dyn std::error::Error + Send + Sync>> {
    let mut builder = EmbedBuilder::new().title(format!(
        "Switch: {}",
        system.name.as_ref().unwrap_or(&system.id)
    ));

    if let Some(url) = &system.avatar {
        match ImageSource::url(url) {
            Ok(image_source) => builder = builder.thumbnail(image_source),
            Err(err) => tracing::warn!("error parsing system avatar as url: {err}"),
        };
    }

    let mut embed_parts = Vec::new();
    for member in fronters.members().iter().take(MAX_FRONTERS_IN_MESSAGE) {
        embed_parts.push(format!("* {}", member.name()));
    }

    if fronters.members().len() > MAX_FRONTERS_IN_MESSAGE {
        embed_parts.push(format!(
            "-# and {} more",
            fronters.members().len() - MAX_FRONTERS_IN_MESSAGE
        ));
    }

    Ok(builder
        .description(embed_parts.join("\n"))
        .timestamp(Timestamp::from_secs(
            fronters.timestamp().and_utc().timestamp(),
        )?)
        .validate()?
        .build())
}

#[derive(Debug, Deserialize, Serialize, Hash)]
pub struct SendFrontChangeNotification {
    system_uuid: PluralKitUuid<SystemMarker>,
    guild_id: Id<GuildMarker>,
    notification: GuildNotification,
}

impl SendFrontChangeNotification {
    pub(crate) fn new(
        system_uuid: PluralKitUuid<SystemMarker>,
        guild_id: Id<GuildMarker>,
        notification: GuildNotification,
    ) -> Self {
        Self {
            system_uuid,
            guild_id,
            notification,
        }
    }
}

impl Task for SendFrontChangeNotification {
    fn name() -> &'static str {
        "send_front_change_notification"
    }
}

pub struct SendFrontChangeNotificationHandler {
    db: PgPool,
    discord: Arc<Client>,
}

impl SendFrontChangeNotificationHandler {
    pub fn new(db: PgPool, discord: Arc<Client>) -> Self {
        Self { db, discord }
    }
}

#[async_trait::async_trait]
impl Handler<SendFrontChangeNotification> for SendFrontChangeNotificationHandler {
    async fn handle(
        &self,
        data: SendFrontChangeNotification,
        _info: Info,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        metrics::counter!("pk:notifications", "type" => "total").increment(1);

        let system = get_system(&self.db, &data.system_uuid.into())
            .await?
            .ok_or_else(|| format!("system {} not present in database", data.system_uuid))?;

        let Some(channel_id) = get_notify_channel(&self.db, data.guild_id).await? else {
            metrics::counter!("pk:notifications", "type" => "channel-missing").increment(1);
            return Err(format!(
                "no notify channel configured for guild {} despite it having tracked systems",
                data.guild_id,
            )
            .into());
        };

        // create the request for the notification
        let request = match &data.notification {
            GuildNotification::NotFound => {
                self.discord.create_message(*channel_id)
                    .flags(MessageFlags::IS_COMPONENTS_V2)
                    .components(slice::from_ref(&warning_message(&format!(
                        "### System Unfollowed\nSystem `{}` has been deleted from PluralKit, and has been unfollowed",
                        system.name.as_ref().unwrap_or(&system.id)
                    )))).try_into_request()?
            }
            GuildNotification::Private => {
                self.discord.create_message(*channel_id)
                    .flags(MessageFlags::IS_COMPONENTS_V2)
                    .components(slice::from_ref(&warning_message(&format!(
                        "### System Unfollowed\nCurrent fronters for `{}` are private, system unfollowed",
                        system.name.as_ref().unwrap_or(&system.id)
                    )))).try_into_request()?
            }
            GuildNotification::Switch(fronters) => {
                self.discord
                    .create_message(*channel_id)
                    .embeds(slice::from_ref(&create_front_change_embed(
                        &system, fronters,
                    )?)).try_into_request()?
            }
        };

        // send the request and handle the response
        match self.discord.request::<Message>(request).await {
            Err(err)
                if get_json_error_code(&err).is_some_and(|code| code == ERROR_UNKNOWN_CHANNEL) =>
            {
                // channel was deleted remove it from pk_notify_channels
                tracing::info!(
                    "received ERROR_UNKNOWN_CHANNEL for category {} in guild {}, removing from notify channel config",
                    channel_id,
                    data.guild_id
                );

                delete_notify_channel(&self.db, *channel_id)
                    .await
                    .map_err(|err| {
                        format!(
                            "error deleting notify channel {} for guild {}: {}",
                            channel_id, data.guild_id, err
                        )
                    })?;

                delete_notify_systems(&self.db, data.guild_id)
                    .await
                    .map_err(|err| {
                        format!(
                            "error deleting notify channel {} for guild {}: {}",
                            channel_id, data.guild_id, err
                        )
                    })?;

                Ok(String::from("bot no longer has access to notify channel"))
            }
            Err(err) => {
                metrics::counter!("pk:notifications", "type" => "error").increment(1);
                return Err(format!(
                    "error sending notification to guild {} channel {}: {}",
                    data.guild_id, channel_id, err
                )
                .into());
            }
            Ok(_) => {
                metrics::counter!("pk:notifications", "type" => data.notification.metric_type())
                    .increment(1);
                Ok(String::from("notification sent"))
            }
        }
    }
}
