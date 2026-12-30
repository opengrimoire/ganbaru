//! Making an open channel of a shared project private.
//!
//! The channel keeps its row, its name, and its messages, and becomes a restricted child space
//! of the project that lists the people who stay. The messages written while it was open stay in
//! the project's log, which every member's device already holds: the people who stay keep reading
//! them, and the devices of the people left out drop their rows once the channel's anchor
//! answers that it does not list them. What is written afterwards seals into the channel's own
//! space, which the people left out never receive.
//!
//! The entry that founds the child carries the project owner's admin key and is sequenced by the
//! project's anchor, so the change runs on the desktop that anchors the project, for its owner.

use super::super::scoped::{
    ScopeTarget, await_bound, found_child, founding, now_ms, own_person, unshared_root,
};
use super::{
    CollaborationError, DeviceSigner, PrivateSettled, chat_refusal, failed, parse_keys, plan,
    refuse_blocked, settle_held,
};
use crate::Collaboration;
use ganbaru_chat_contracts::models::{ChatChannelId, ChatChannelRead};
use ganbaru_chat_services::channels::read_channel;
use ganbaru_chat_services::private_standing::root_held;
use ganbaru_collaboration::{
    ChildSpaces, PrivateConversationKind, ShareableScopes, space_of_scope,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{ScopeKind, SpaceMembership};
use serde::Deserialize;
use sqlx::SqlitePool;

/// A request to make an open channel private to the people who stay.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelPrivacyRequest {
    pub(super) project_id: String,
    pub(super) channel_id: String,
    /// The people who stay besides the caller, as person key text.
    pub(super) member_keys: Vec<String>,
}

/// Makes an open channel of a shared project private to the people `request` keeps.
pub async fn collaboration_make_channel_private(
    peers: &Collaboration,
    request: ChannelPrivacyRequest,
) -> Result<PrivateSettled, CollaborationError> {
    let picks = parse_keys(&request.member_keys)?;
    let pool = peers.vault().connect().await?;
    let (own, _) = own_person(peers, &pool).await?;
    let signer = DeviceSigner::of(peers).await?;
    let settled = make_channel_private(
        &pool,
        peers.runtime(),
        &signer,
        &request,
        &picks,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
    )
    .await;
    if let Ok(settled) = &settled {
        super::follow_founding(peers, settled);
    }
    super::super::emit_changed(peers);
    settled
}

/// The change behind [`collaboration_make_channel_private`]: every check runs before anything is
/// written, then the people who stay are kept as waiting admissions, the child is founded, and
/// each of them is admitted. The waiting admissions are written first, so a device of a person
/// who stays hears that the channel is catching up rather than that it does not list them. A
/// founding the pass refuses leaves the channel open with nobody waiting.
#[allow(clippy::too_many_arguments)]
pub(super) async fn make_channel_private(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    request: &ChannelPrivacyRequest,
    picks: &[PersonPublicKey],
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
) -> Result<PrivateSettled, CollaborationError> {
    let started_ms = now_ms();
    let channel = open_channel(pool, request).await?;
    refuse_blocked(pool, picks).await?;
    let target = ScopeTarget {
        kind: ScopeKind::ChatChannel,
        root_key: channel.id.as_str().to_string(),
    };
    let root = unshared_root(pool, &target, scopes).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| failed("acquire a connection", error))?;
    if root_held(&mut conn, &root).await? {
        return Err(CollaborationError::Refused(
            "the channel is still being set up as private".to_string(),
        ));
    }
    drop(conn);
    let restricted = SpaceMembership::Explicit;
    let parent = founding(pool, &root, own, restricted, child_spaces, started_ms)
        .await?
        .map_err(|block| block.refusal())?
        .ok_or_else(|| CollaborationError::NotShared("the project is not shared".to_string()))?;
    let staying: Vec<PersonPublicKey> = plan(
        PrivateConversationKind::Channel,
        own,
        picks,
        pool,
        &parent,
        started_ms,
    )
    .await?
    .iter()
    .map(|admission| admission.person)
    .collect();
    let conversation_id = channel.conversation_id.as_str();
    keep_waiting(pool, conversation_id, &staying, started_ms).await?;
    let founded = found_child(
        pool,
        runtime,
        root.clone(),
        &parent,
        restricted,
        child_spaces,
    )
    .await;
    if let Err(error) = founded {
        // A pass that never answered may still found the child, whose people are then admitted
        // by the collaboration pass, so only a refusal forgets them.
        if matches!(error, CollaborationError::Refused(_))
            && space_of_scope(pool, root.kind, root.key.as_str())
                .await
                .map_err(|error| CollaborationError::Failed(error.to_string()))?
                .is_none()
        {
            keep_waiting(pool, conversation_id, &[], started_ms).await?;
        }
        return Err(error);
    }
    let _ = await_bound(pool, &target).await?;
    settle_held(
        pool,
        runtime,
        signer,
        conversation_id,
        root,
        &parent,
        own,
        child_spaces,
    )
    .await
}

/// The channel `request` names, refused unless it is an unarchived channel of the project other
/// than its default one. The default channel stays open to the whole project: its id derives from
/// the project, so a device left out of it would make its own empty copy.
async fn open_channel(
    pool: &SqlitePool,
    request: &ChannelPrivacyRequest,
) -> Result<ChatChannelRead, CollaborationError> {
    ganbaru_chat_services::channels::validate_project_id(&request.project_id)
        .map_err(chat_refusal)?;
    let channel_id = ChatChannelId::new(request.channel_id.clone())
        .map_err(CollaborationError::InvalidRequest)?;
    let channel = read_channel(pool, &channel_id)
        .await
        .map_err(chat_refusal)?;
    if channel.project_id != request.project_id {
        return Err(CollaborationError::Refused(
            "the project has no such channel".to_string(),
        ));
    }
    let (_, default_channel) =
        ganbaru_chat::project_defaults::default_channel_ids(&request.project_id)
            .map_err(chat_refusal)?;
    if channel.is_default || channel.id.as_str() == default_channel {
        return Err(CollaborationError::Refused(
            "the default channel stays open to the whole project".to_string(),
        ));
    }
    if channel.archived_at.is_some() {
        return Err(CollaborationError::Refused(
            "an archived channel cannot be made private".to_string(),
        ));
    }
    Ok(channel)
}

/// Replaces the people waiting to be admitted to `conversation_id` with `people`.
async fn keep_waiting(
    pool: &SqlitePool,
    conversation_id: &str,
    people: &[PersonPublicKey],
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| failed("begin the people who stay", error))?;
    sqlx::query("DELETE FROM collaboration_private_admissions WHERE conversation_id = ?")
        .bind(conversation_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed("forget the people waiting before", error))?;
    super::insert_waiting(&mut transaction, conversation_id, people, now_ms).await?;
    transaction
        .commit()
        .await
        .map_err(|error| failed("commit the people who stay", error))
}
