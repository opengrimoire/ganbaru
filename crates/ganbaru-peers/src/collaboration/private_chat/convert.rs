//! Making an open channel of a shared project private, and opening a private one.
//!
//! An open channel keeps its row, its name, and its messages, and becomes a restricted child space
//! of the project that lists the people who stay. The messages written while it was open stay in
//! the project's log, which every member's device already holds: the people who stay keep reading
//! them, and the devices of the people left out drop their rows once the channel's anchor
//! answers that it does not list them. What is written afterwards seals into the channel's own
//! space, which the people left out never receive.
//!
//! The entry that founds the child carries the project owner's admin key and is sequenced by the
//! project's anchor, so the change runs on the desktop that anchors the project, for its owner.
//!
//! A private channel opens when one of its admins says so in the channel's own log. It stays a
//! space of its own, and its anchor then lists the project's people in it as they come and go.
//! Everyone in the project receives the channel's whole history, so nobody but its admins
//! decides it, and the project's managers gain no say over the channel through the project.
//!
//! Its owner makes an opened channel private again on the desktop that anchors it. The people
//! who stay are granted access of their own first, then the grants of everyone else end, and
//! only then does the channel stop following the project, so an interrupted change leaves the
//! channel open rather than private with a person nobody chose. Its anchor then removes the
//! people who only followed the project and changes the channel's key.

use super::super::channel_admins::private_channel_caller;
use super::super::scoped::{
    Caller, ChannelPrivacyBlock, PASS_ANSWER_TIMEOUT, ScopeTarget, await_bound, await_members,
    await_opened, channel_privacy, found_child, founding, now_ms, own_person, place_proposal,
    space_authorization, unshared_root,
};
use super::{
    CollaborationError, DeviceSigner, PrivateSettled, PrivateStateView, chat_refusal, failed,
    parse_keys, plan, project_parent, refuse_blocked, settle_held,
};
use crate::Collaboration;
use ganbaru_chat_contracts::models::{ChatChannelId, ChatChannelRead};
use ganbaru_chat_services::channels::read_channel;
use ganbaru_chat_services::private_standing::{root_held, space_standing};
use ganbaru_collaboration::{
    ChildSpaces, Member, PrivateConversationKind, ScopeState, ShareableScopes, space_of_scope,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{Entry, PersonRemove, ScopeKind, SpaceId, SpaceMembership};
use ganbaru_sync_replica::service::{SpaceProposal, SyncRuntime};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::BTreeSet;

/// A request to make an open channel private to the people who stay.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelPrivacyRequest {
    pub(super) project_id: String,
    pub(super) channel_id: String,
    /// The people who stay besides the caller, as person key text.
    pub(super) member_keys: Vec<String>,
}

/// A request to open a private channel to its whole project.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelOpenRequest {
    pub(super) project_id: String,
    pub(super) channel_id: String,
}

/// Where opening a private channel stands.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelOpened {
    /// Whether the channel is open here now. An admin's device that does not anchor the channel
    /// only asks for the change, which then waits for the computer that does.
    pub(super) opened: bool,
}

/// Opens a private channel to everyone in its project, for an admin of the channel.
pub async fn collaboration_make_channel_open(
    peers: &Collaboration,
    request: ChannelOpenRequest,
) -> Result<ChannelOpened, CollaborationError> {
    let pool = peers.vault().connect().await?;
    let (own, _) = own_person(peers, &pool).await?;
    let opened = make_channel_open(&pool, peers.runtime(), &request, &own).await;
    super::super::emit_changed(peers);
    opened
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
/// founding the pass refuses leaves the channel open with nobody waiting. A private channel its
/// admins opened is a space already, so it closes as [`close_channel`] says.
#[allow(clippy::too_many_arguments)]
pub(super) async fn make_channel_private(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    signer: &DeviceSigner,
    request: &ChannelPrivacyRequest,
    picks: &[PersonPublicKey],
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
) -> Result<PrivateSettled, CollaborationError> {
    let started_ms = now_ms();
    let channel = project_channel(pool, &request.project_id, &request.channel_id).await?;
    refuse_blocked(pool, picks).await?;
    let target = ScopeTarget {
        kind: ScopeKind::ChatChannel,
        root_key: channel.id.as_str().to_string(),
    };
    if opened_space(pool, &target).await?.is_some() {
        return close_channel(pool, runtime, signer, &channel, picks, own).await;
    }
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

/// The space of a private channel that its admins opened to its project, `None` for any other
/// scope.
async fn opened_space(
    pool: &SqlitePool,
    target: &ScopeTarget,
) -> Result<Option<SpaceId>, CollaborationError> {
    let found = space_of_scope(pool, target.kind, &target.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?
        .filter(|found| found.state == ScopeState::Active);
    let Some(found) = found else {
        return Ok(None);
    };
    let standing = space_standing(pool, &found.space).await?;
    Ok(standing.opened.then_some(found.space))
}

/// The caller's standing in the private channel `channel` and whether it is open to its project,
/// refused when they cannot change that from this device.
async fn privacy_caller(
    pool: &SqlitePool,
    channel: &ChatChannelRead,
    own: &PersonPublicKey,
) -> Result<(Caller, bool), CollaborationError> {
    let caller = private_channel_caller(pool, channel.id.as_str(), own, now_ms()).await?;
    let standing = space_standing(pool, &caller.space).await?;
    let privacy = channel_privacy(pool, &caller, &standing).await?;
    match privacy.block() {
        Some(block) => Err(block.refusal()),
        None => Ok((caller, standing.opened)),
    }
}

/// The change behind [`collaboration_make_channel_open`]: asks the channel's log to follow the
/// project. The people a setup still waited to admit are forgotten, since the project brings
/// them in and a later private channel lists only the people chosen then. Opening an open
/// channel changes nothing.
pub(super) async fn make_channel_open(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    request: &ChannelOpenRequest,
    own: &PersonPublicKey,
) -> Result<ChannelOpened, CollaborationError> {
    let channel = project_channel(pool, &request.project_id, &request.channel_id).await?;
    let target = ScopeTarget {
        kind: ScopeKind::ChatChannel,
        root_key: channel.id.as_str().to_string(),
    };
    if opened_space(pool, &target).await?.is_some() {
        return Ok(ChannelOpened { opened: true });
    }
    let (caller, _) = privacy_caller(pool, &channel, own).await?;
    let what = "open the channel to the project";
    place_proposal(
        runtime,
        caller.space,
        SpaceProposal::Sign(Entry::SpaceMembership(SpaceMembership::Inherit)),
        what,
        PASS_ANSWER_TIMEOUT,
    )
    .await?;
    keep_waiting(pool, channel.conversation_id.as_str(), &[], now_ms()).await?;
    if !space_standing(pool, &caller.space).await?.anchored_here {
        return Ok(ChannelOpened { opened: false });
    }
    await_opened(pool, &caller.space, true, what).await?;
    Ok(ChannelOpened { opened: true })
}

/// Makes `channel`, a private channel its admins opened, private again to its owner and `picks`.
/// The order keeps an interrupted change harmless, see the module documentation: each step waits
/// until the channel's log holds the one before, and any that fails leaves the channel open. A
/// person who stays keeps a grant they already hold, so its admins stay admins.
async fn close_channel(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    signer: &DeviceSigner,
    channel: &ChatChannelRead,
    picks: &[PersonPublicKey],
    own: &PersonPublicKey,
) -> Result<PrivateSettled, CollaborationError> {
    let what = "make the channel private again";
    let (caller, opened) = privacy_caller(pool, channel, own).await?;
    if !opened || !caller.is_owner() {
        return Err(ChannelPrivacyBlock::NotOwner.refusal());
    }
    let space = caller.space;
    let parent = project_parent(pool, &channel.project_id)
        .await?
        .ok_or_else(|| CollaborationError::NotShared("the project is not shared".to_string()))?;
    let admissions = plan(
        PrivateConversationKind::Channel,
        own,
        picks,
        pool,
        &parent,
        now_ms(),
    )
    .await?;
    keep_waiting(pool, channel.conversation_id.as_str(), &[], now_ms()).await?;
    let staying: BTreeSet<PersonPublicKey> = admissions
        .iter()
        .map(|admission| admission.person)
        .collect();
    let listed = |members: &[Member]| -> BTreeSet<PersonPublicKey> {
        members
            .iter()
            .filter(|member| member.direct)
            .map(|member| member.person)
            .collect()
    };
    let before = listed(&caller.members);
    let (_, charter) = space_authorization(pool, signer.vault_id.as_str(), space).await?;
    for admission in admissions
        .iter()
        .filter(|admission| !before.contains(&admission.person))
    {
        let admitted = signer.admit(space, charter.hash(), admission, now_ms())?;
        place_proposal(
            runtime,
            space,
            SpaceProposal::Signed(admitted),
            what,
            PASS_ANSWER_TIMEOUT,
        )
        .await?;
    }
    for person in before.difference(&staying) {
        place_proposal(
            runtime,
            space,
            SpaceProposal::Sign(Entry::PersonRemove(PersonRemove {
                person_key: *person,
            })),
            what,
            PASS_ANSWER_TIMEOUT,
        )
        .await?;
    }
    await_members(pool, &space, what, |members| listed(members) == staying).await?;
    place_proposal(
        runtime,
        space,
        SpaceProposal::Sign(Entry::SpaceMembership(SpaceMembership::Explicit)),
        what,
        PASS_ANSWER_TIMEOUT,
    )
    .await?;
    await_opened(pool, &space, false, what).await?;
    Ok(PrivateSettled {
        conversation_id: channel.conversation_id.as_str().to_string(),
        state: PrivateStateView::Active,
        not_added: Vec::new(),
        stopped: None,
    })
}

/// The channel `channel_id` of `project_id` whose privacy may change: an unarchived one other
/// than the default channel, which stays open to the whole project. Its id derives from the
/// project, so a device left out of it would make its own empty copy.
async fn project_channel(
    pool: &SqlitePool,
    project_id: &str,
    channel_id: &str,
) -> Result<ChatChannelRead, CollaborationError> {
    ganbaru_chat_services::channels::validate_project_id(project_id).map_err(chat_refusal)?;
    let channel_id =
        ChatChannelId::new(channel_id.to_string()).map_err(CollaborationError::InvalidRequest)?;
    let channel = read_channel(pool, &channel_id)
        .await
        .map_err(chat_refusal)?;
    if channel.project_id != project_id {
        return Err(CollaborationError::Refused(
            "the project has no such channel".to_string(),
        ));
    }
    let (_, default_channel) =
        ganbaru_chat::project_defaults::default_channel_ids(project_id).map_err(chat_refusal)?;
    if channel.is_default || channel.id.as_str() == default_channel {
        return Err(CollaborationError::Refused(
            "the default channel stays open to the whole project".to_string(),
        ));
    }
    if channel.archived_at.is_some() {
        return Err(CollaborationError::Refused(
            "who an archived channel is open to does not change".to_string(),
        ));
    }
    Ok(channel)
}

/// Replaces the people waiting to be admitted to `conversation_id` with `people`.
pub(super) async fn keep_waiting(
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
