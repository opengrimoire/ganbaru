//! Display identity of Chat messages that live in a shared space.
//!
//! A message row's author label snapshot is a writer claim: any member who may post can seal
//! another person's name there. In a shared space readers therefore name the author the signed
//! log binds, the person whose device created the message or that person's published agent, and
//! take the name from what this device knows about that participant.

use ganbaru_chat_contracts::models::{ChatError, ChatErrorCode, ChatResult, ChatSharedAuthorRead};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::Engine;
use ganbaru_sync::manifest::vault::chat::MESSAGES_TABLE;
use ganbaru_sync::scope::{Home, Resolver};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_contracts::chat_agents::published_agent_owner;
use sqlx::SqlitePool;

/// The verified author of message `item_id`, or `None` when the message lives in the personal
/// space or has no merge state, where the snapshot is this person's own label. A message whose
/// space is still being bound or cannot be found gets an author with nothing known, so a reader
/// never falls back to the snapshot outside the personal space.
pub(crate) async fn shared_message_author(
    pool: &SqlitePool,
    item_id: &str,
) -> ChatResult<Option<ChatSharedAuthorRead>> {
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.map_err(read_error)?;
    let home = Resolver::new()
        .resolve(&engine, &mut conn, MESSAGES_TABLE, item_id)
        .await
        .map_err(read_error)?;
    let space = match home {
        Home::Personal | Home::Unresolved(ganbaru_sync::scope::Unresolved::Missing) => {
            return Ok(None);
        }
        Home::Space(space) => space,
        Home::Pending(_) | Home::Unresolved(_) => {
            return Ok(Some(ChatSharedAuthorRead {
                participant_id: None,
                display_name: None,
            }));
        }
    };
    let participant_id = engine
        .verified_author(&mut conn, space, MESSAGES_TABLE, item_id)
        .await
        .map_err(read_error)?;
    drop(conn);
    let display_name = match &participant_id {
        Some(participant_id) => participant_name(pool, space, participant_id).await?,
        None => None,
    };
    Ok(Some(ChatSharedAuthorRead {
        participant_id,
        display_name,
    }))
}

/// The name of the person or published agent `participant_id` in `space`: a person's contact
/// name, which this person chose, then the name the person or agent owner published in the
/// space's directory.
async fn participant_name(
    pool: &SqlitePool,
    space: SpaceId,
    participant_id: &str,
) -> ChatResult<Option<String>> {
    if published_agent_owner(participant_id).is_some() {
        return sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM collab_space_agents agent
             WHERE agent.space_id = ? AND agent.agent_id = ? AND {}",
            ganbaru_sync_contracts::chat_agents::published_agent_within_cap_sql("agent")
        )))
        .bind(space.to_hex())
        .bind(participant_id)
        .fetch_optional(pool)
        .await
        .map_err(read_error);
    }
    let contacts = crate::contacts::store::list_contacts(pool)
        .await
        .map_err(read_error)?;
    let contact = contacts.into_iter().find(|contact| {
        PersonPublicKey::from_text(&contact.public_key)
            .is_ok_and(|key| key.contact_id() == participant_id)
    });
    if let Some(contact) = contact {
        return Ok(Some(contact.display_name));
    }
    sqlx::query_scalar("SELECT name FROM collab_space_members WHERE space_id = ? AND person_id = ?")
        .bind(space.to_hex())
        .bind(participant_id)
        .fetch_optional(pool)
        .await
        .map_err(read_error)
}

/// A failure to read who wrote a shared message, which fails the read.
fn read_error<E: std::fmt::Display>(error: E) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        format!("Read the author of a shared message: {error}"),
        true,
    )
}
