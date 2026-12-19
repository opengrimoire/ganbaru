//! Command guards for Chat rows that live in a shared space.
//!
//! Every replica judges the write rules of the sync manifest, and this device judges them again
//! before it seals, so these guards are not the authority. They refuse a command up front with a
//! typed error instead of writing rows the seal would hold for recovery: a post needs `comment`
//! in the conversation's space, channel changes need `manage_channels`, and a shared space never
//! receives a device-local agent, which no other person's device can resolve or trust.

use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatMessageReference, ChatParticipantId, ChatResult,
};
use ganbaru_sync::Engine;
use ganbaru_sync::manifest::scopes::Capability;
use ganbaru_sync::manifest::vault::{
    chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE},
    notes::PAGES_TABLE,
    projects::{PROJECTS_TABLE, TASKS_TABLE},
};
use ganbaru_sync::scope::{Home, Resolver, Unresolved, shared_ancestors};
use ganbaru_sync_contracts::{SpaceId, TableId, chat_agents::participant_person};
use sqlx::{SqliteConnection, SqlitePool};

/// Where a conversation's rows are sealed, as far as a command needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConversationHome {
    /// The personal space, written only by this person's devices.
    Personal,
    /// A shared space whose write rules bind the command.
    Shared(SpaceId),
}

/// Refuses unless this device's person holds `capability` where conversation `conversation_id`
/// of project `project_id` lives, and returns that home. A conversation this device has not
/// sealed yet takes its project's home, and one with no project has no home to take and refuses.
/// A space still being bound, or a home that cannot be resolved, refuses, so the guard fails
/// closed.
pub(crate) async fn require_conversation_capability(
    pool: &SqlitePool,
    device_id: &str,
    conversation_id: &str,
    project_id: Option<&str>,
    capability: Capability,
) -> ChatResult<ConversationHome> {
    conversation_standing(pool, device_id, conversation_id, project_id, capability)
        .await?
        .into_result()
}

/// Whether this device's person holds `capability` where conversation `conversation_id` of
/// project `project_id` lives, judged as [`require_conversation_capability`] judges it, so a
/// view can say in place why a command would refuse. Only a failure to read sync state errs.
pub(crate) async fn conversation_standing(
    pool: &SqlitePool,
    device_id: &str,
    conversation_id: &str,
    project_id: Option<&str>,
    capability: Capability,
) -> ChatResult<HomeStanding> {
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.map_err(guard_error)?;
    let mut resolver = Resolver::new();
    let home = resolver
        .resolve(&engine, &mut conn, CONVERSATIONS_TABLE, conversation_id)
        .await
        .map_err(guard_error)?;
    let home = match home {
        Home::Unresolved(Unresolved::Missing) => match project_id {
            Some(project_id) => {
                resolve_unsealed(
                    &engine,
                    &mut conn,
                    &mut resolver,
                    PROJECTS_TABLE,
                    project_id,
                )
                .await?
            }
            None => Home::Unresolved(Unresolved::Missing),
        },
        home => home,
    };
    standing_in_home(&engine, &mut conn, home, device_id, capability).await
}

/// Refuses unless this device's person holds `capability` where the conversation of channel
/// `channel_id` lives, and returns that home. An unknown channel is not found.
pub(crate) async fn require_channel_capability(
    pool: &SqlitePool,
    device_id: &str,
    channel_id: &str,
    capability: Capability,
) -> ChatResult<ConversationHome> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT conversation_id, project_id FROM chat_channels WHERE id = ?")
            .bind(channel_id)
            .fetch_optional(pool)
            .await
            .map_err(guard_error)?;
    let Some((conversation_id, project_id)) = row else {
        return Err(ChatError::new(
            ChatErrorCode::NotFound,
            "The channel does not exist",
            false,
        ));
    };
    require_conversation_capability(
        pool,
        device_id,
        &conversation_id,
        project_id.as_deref(),
        capability,
    )
    .await
}

/// Refuses unless this device's person holds `capability` where the channel of note `note_id`
/// lives. An unknown note is left to the command, which reports it.
pub(crate) async fn require_note_capability(
    pool: &SqlitePool,
    device_id: &str,
    note_id: &str,
    capability: Capability,
) -> ChatResult<()> {
    let channel: Option<String> =
        sqlx::query_scalar("SELECT channel_id FROM chat_channel_notes WHERE id = ?")
            .bind(note_id)
            .fetch_optional(pool)
            .await
            .map_err(guard_error)?;
    if let Some(channel) = channel {
        require_channel_capability(pool, device_id, &channel, capability).await?;
    }
    Ok(())
}

/// Refuses unless this device's person holds `capability` where the conversation of timeline
/// item `item_id` lives. An unknown item is left to the command, which reports it.
pub(crate) async fn require_item_capability(
    pool: &SqlitePool,
    device_id: &str,
    item_id: &str,
    capability: Capability,
) -> ChatResult<()> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT conversation.id, conversation.project_id
         FROM chat_conversation_items item
         JOIN chat_conversations conversation ON conversation.id = item.conversation_id
         WHERE item.id = ?",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await
    .map_err(guard_error)?;
    if let Some((conversation_id, project_id)) = row {
        require_conversation_capability(
            pool,
            device_id,
            &conversation_id,
            project_id.as_deref(),
            capability,
        )
        .await?;
    }
    Ok(())
}

/// Refuses unless this device's person may write row `key` of `table` where it lives: the
/// capability the table's write rule names, in its shared space. A personal table, or a row
/// with no merge state, is personal.
pub(crate) async fn require_row_write(
    pool: &SqlitePool,
    device_id: &str,
    table: TableId,
    key: &str,
) -> ChatResult<ConversationHome> {
    let engine = Engine::vault();
    let Some(rule) = engine.manifest().scope(table).and_then(|scope| scope.write) else {
        return Ok(ConversationHome::Personal);
    };
    let mut conn = pool.acquire().await.map_err(guard_error)?;
    let home = resolve_unsealed(&engine, &mut conn, &mut Resolver::new(), table, key).await?;
    require_in_home(&engine, &mut conn, home, device_id, rule.capability).await
}

/// Refuses unless this device's person holds `capability` where project `project_id` lives,
/// for a conversation created under it.
pub(crate) async fn require_project_capability(
    pool: &SqlitePool,
    device_id: &str,
    project_id: &str,
    capability: Capability,
) -> ChatResult<ConversationHome> {
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.map_err(guard_error)?;
    let mut resolver = Resolver::new();
    let home = resolve_unsealed(
        &engine,
        &mut conn,
        &mut resolver,
        PROJECTS_TABLE,
        project_id,
    )
    .await?;
    require_in_home(&engine, &mut conn, home, device_id, capability).await
}

/// Refuses a post into a shared space that names what no other person of the space can
/// resolve or may read: a device-local or built-in agent, an execution environment of this
/// device, or a channel, task, or Notes page outside the space and the spaces it descends from. A
/// person, a published agent, a channel, task, or page of the same space or of an ancestor (the project channels a private channel
/// or direct conversation sits under), and working folder and workspace path references are
/// allowed, as the write rules of the space allow them.
pub(crate) async fn require_shareable_references(
    pool: &SqlitePool,
    home: ConversationHome,
    references: &[ChatMessageReference],
) -> ChatResult<()> {
    let ConversationHome::Shared(space) = home else {
        return Ok(());
    };
    for reference in references {
        match reference {
            ChatMessageReference::Participant { participant_id, .. }
                if !is_shareable_participant(participant_id) =>
            {
                return Err(ChatError::new(
                    ChatErrorCode::Permission,
                    "Agents cannot be mentioned in a shared channel yet",
                    false,
                ));
            }
            ChatMessageReference::ExecutionEnvironment { .. } => {
                return Err(ChatError::new(
                    ChatErrorCode::Permission,
                    "Environments of this device cannot be referenced in a shared channel",
                    false,
                ));
            }
            ChatMessageReference::Channel { channel_id, .. } => {
                require_reached_row(
                    pool,
                    space,
                    CHANNELS_TABLE,
                    channel_id.as_str(),
                    "Only channels of this shared space or its project can be referenced here",
                )
                .await?;
            }
            ChatMessageReference::Task { task_id, .. } => {
                require_reached_row(
                    pool,
                    space,
                    TASKS_TABLE,
                    task_id.as_str(),
                    "Only tasks of this shared space or its project can be referenced here",
                )
                .await?;
            }
            ChatMessageReference::NotesPage { page_id, .. } => {
                require_reached_row(
                    pool,
                    space,
                    PAGES_TABLE,
                    page_id.as_str(),
                    "Only pages of this shared space or its project can be referenced here",
                )
                .await?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether every person of shared space `space` may read rows homed in `target`: rows of the
/// space itself or of a shared space it descends from, since a child space admits only people
/// its parent admits and loses them when the parent removes them. A personal, pending, or
/// unresolved home is never readable from a shared space.
async fn space_reaches(
    conn: &mut SqliteConnection,
    space: SpaceId,
    target: Home,
) -> ChatResult<bool> {
    let Home::Space(target) = target else {
        return Ok(false);
    };
    if target == space {
        return Ok(true);
    }
    Ok(shared_ancestors(conn, space)
        .await
        .map_err(guard_error)?
        .contains(&target))
}

/// Who may read a channel a message references, as judged from where the message is posted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceAudience {
    /// The message is posted in the personal space, so the referenced channel's memberships
    /// decide who may read it.
    Personal,
    /// The channel lives in the message's shared space or one it descends from, so every person
    /// who reads the message may read the channel.
    Reached,
    /// The channel lives outside the message's shared space and the spaces it descends from.
    Outside,
}

/// Who may read conversation `source_conversation_id` when a message posted to conversation
/// `destination_conversation_id` references it, read on `conn` so a caller inside a transaction
/// reads its own snapshot.
pub(crate) async fn reference_audience_on(
    conn: &mut SqliteConnection,
    destination_conversation_id: &str,
    source_conversation_id: &str,
) -> ChatResult<ReferenceAudience> {
    let ConversationHome::Shared(space) =
        conversation_home_on(conn, destination_conversation_id).await?
    else {
        return Ok(ReferenceAudience::Personal);
    };
    let source = match conversation_home_on(conn, source_conversation_id).await? {
        ConversationHome::Personal => Home::Personal,
        ConversationHome::Shared(source) => Home::Space(source),
    };
    Ok(if space_reaches(conn, space, source).await? {
        ReferenceAudience::Reached
    } else {
        ReferenceAudience::Outside
    })
}

/// The home of row `key` of table `table`, or the personal space for a row with no merge state.
async fn row_home(pool: &SqlitePool, table: TableId, key: &str) -> ChatResult<Home> {
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.map_err(guard_error)?;
    resolve_unsealed(&engine, &mut conn, &mut Resolver::new(), table, key).await
}

/// Refuses a reference to row `key` of table `table` unless every person of shared space
/// `space` may read it, with `refusal` as the error message.
async fn require_reached_row(
    pool: &SqlitePool,
    space: SpaceId,
    table: TableId,
    key: &str,
    refusal: &'static str,
) -> ChatResult<()> {
    let target = row_home(pool, table, key).await?;
    let mut conn = pool.acquire().await.map_err(guard_error)?;
    if space_reaches(&mut conn, space, target).await? {
        return Ok(());
    }
    Err(ChatError::new(ChatErrorCode::Permission, refusal, false))
}

/// Refuses adding agent `agent_id` to a conversation in a shared space, where only people and
/// published agents may be members.
#[cfg(any(desktop, test))]
pub(crate) fn require_shareable_member(
    home: ConversationHome,
    agent_id: &ChatParticipantId,
) -> ChatResult<()> {
    if home == ConversationHome::Personal || is_shareable_participant(agent_id) {
        return Ok(());
    }
    Err(ChatError::new(
        ChatErrorCode::Permission,
        "Agents cannot join a shared channel yet",
        false,
    ))
}

/// Refuses agent instructions for a channel or project in a shared space. Instructions steer
/// agents that run on one person's device, so like assignment instructions they stay personal,
/// and the write rules of a shared space accept only empty ones.
#[cfg(any(desktop, test))]
pub(crate) fn require_personal_instructions(
    home: ConversationHome,
    instructions: &str,
) -> ChatResult<()> {
    if home == ConversationHome::Personal || instructions.is_empty() {
        return Ok(());
    }
    Err(ChatError::new(
        ChatErrorCode::Permission,
        "Agent instructions cannot be shared in a shared channel yet",
        false,
    ))
}

/// Whether a shared space may name `participant_id`: a person or a published agent.
fn is_shareable_participant(participant_id: &ChatParticipantId) -> bool {
    participant_person(participant_id.as_str()).is_some()
}

/// The home of conversation `conversation_id`, read on `conn` so a caller inside a transaction
/// reads its own snapshot. A conversation not sealed yet takes its project's home. A space still
/// being bound, or a home that cannot be resolved, refuses, so a caller never treats a shared
/// conversation as personal.
pub(crate) async fn conversation_home_on(
    conn: &mut SqliteConnection,
    conversation_id: &str,
) -> ChatResult<ConversationHome> {
    let engine = Engine::vault();
    let mut resolver = Resolver::new();
    let home = resolver
        .resolve(&engine, conn, CONVERSATIONS_TABLE, conversation_id)
        .await
        .map_err(guard_error)?;
    let home = match home {
        Home::Unresolved(Unresolved::Missing) => {
            let project_id: Option<String> =
                sqlx::query_scalar("SELECT project_id FROM chat_conversations WHERE id = ?")
                    .bind(conversation_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(guard_error)?
                    .flatten();
            match project_id {
                Some(project_id) => {
                    resolve_unsealed(&engine, conn, &mut resolver, PROJECTS_TABLE, &project_id)
                        .await?
                }
                None => Home::Personal,
            }
        }
        home => home,
    };
    match home {
        Home::Personal => Ok(ConversationHome::Personal),
        Home::Space(space) => Ok(ConversationHome::Shared(space)),
        Home::Pending(_) | Home::Unresolved(_) => Err(ChatError::new(
            ChatErrorCode::Conflict,
            "This channel's sharing is still being set up on this device",
            true,
        )),
    }
}

/// The home of `key` in `table`, or the personal space for a row with no merge state, which no
/// shared space holds yet.
async fn resolve_unsealed(
    engine: &Engine,
    conn: &mut SqliteConnection,
    resolver: &mut Resolver,
    table: TableId,
    key: &str,
) -> ChatResult<Home> {
    let home = resolver
        .resolve(engine, conn, table, key)
        .await
        .map_err(guard_error)?;
    Ok(match home {
        Home::Unresolved(Unresolved::Missing) => Home::Personal,
        home => home,
    })
}

/// Where this device's person stands for one capability in a row's home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeStanding {
    /// The home is personal, or a shared space where the person holds the capability.
    Allowed(ConversationHome),
    /// The home's space is still being bound or held on this device, so it refuses until its
    /// setup finishes.
    Pending,
    /// The home is a shared space where the person lacks the capability.
    Denied,
    /// The home's shared space cannot be found.
    Unresolved,
}

impl HomeStanding {
    /// The home when allowed, else the typed refusal a guarded command returns.
    pub(crate) fn into_result(self) -> ChatResult<ConversationHome> {
        match self {
            Self::Allowed(home) => Ok(home),
            Self::Pending => Err(ChatError::new(
                ChatErrorCode::Permission,
                "This channel is still being shared",
                true,
            )),
            Self::Unresolved => Err(ChatError::new(
                ChatErrorCode::Permission,
                "This channel's shared space cannot be found",
                false,
            )),
            Self::Denied => Err(ChatError::new(
                ChatErrorCode::Permission,
                "Your access to this shared channel does not allow this",
                false,
            )),
        }
    }
}

/// Refuses unless `home` is personal or a shared space where this device's person holds
/// `capability`.
async fn require_in_home(
    engine: &Engine,
    conn: &mut SqliteConnection,
    home: Home,
    device_id: &str,
    capability: Capability,
) -> ChatResult<ConversationHome> {
    standing_in_home(engine, conn, home, device_id, capability)
        .await?
        .into_result()
}

/// Where this device's person stands for `capability` in `home`.
async fn standing_in_home(
    engine: &Engine,
    conn: &mut SqliteConnection,
    home: Home,
    device_id: &str,
    capability: Capability,
) -> ChatResult<HomeStanding> {
    let space = match home {
        Home::Personal => return Ok(HomeStanding::Allowed(ConversationHome::Personal)),
        Home::Space(space) => space,
        Home::Pending(_) => return Ok(HomeStanding::Pending),
        Home::Unresolved(_) => return Ok(HomeStanding::Unresolved),
    };
    let allowed = engine
        .can(conn, space, device_id, capability)
        .await
        .map_err(guard_error)?;
    Ok(if allowed {
        HomeStanding::Allowed(ConversationHome::Shared(space))
    } else {
        HomeStanding::Denied
    })
}

/// The stable id of this device, whose person the guards judge.
pub(crate) fn guard_device_id<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> ChatResult<String> {
    crate::sync::devices::stable_device_id(app).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "This device's identity is unavailable",
            true,
        )
    })
}

/// A failure to read sync state for a guard, which refuses the command.
fn guard_error<E: std::fmt::Display>(error: E) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        format!("Read the channel's sharing state: {error}"),
        true,
    )
}

#[cfg(test)]
mod tests;
