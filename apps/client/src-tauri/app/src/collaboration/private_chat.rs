//! Private channels and direct conversations of a shared project.
//!
//! Each is a restricted child space of the project's space, rooted at the channel row or, for a
//! direct conversation, at the conversation row. Only the people the child's own list names
//! receive its rows. The rows are inserted and held back from every seal in one transaction
//! (`Engine::hold_root`), so nothing reaches the project's space before the child is founded;
//! the bind that founds the child releases the hold. Any active member of the project founds one
//! from their desktop, a private channel under channel management: that desktop anchors the
//! child and sequences its admissions, while the project's anchor only sequences the bind, which
//! names the founder. The root ids commit to their creator, which the bind requires. A direct
//! conversation's id is random or derives from its start, so the parent log's clear record of the
//! child root names no one but its creator.
//!
//! The people the creator means to admit are kept on the creating device alone, in the
//! device-local `collaboration_private_admissions` table, until each admission lands. A
//! founding or admission that fails leaves its rows held or its people waiting, reaching
//! nobody new; finishing the setup by conversation id founds the held rows and retries every
//! waiting admission, which the collaboration pass also does on its own with a growing wait
//! until the setup settles, and discarding a held conversation deletes its rows and releases
//! the hold before anything of it sealed.
//!
//! A phone founds nothing itself: it records a start that one of the person's desktops founds,
//! see [`starts`]. Finishing and discarding a held setup run on the desktop that holds it.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use std::collections::{BTreeSet, HashSet};

mod retries;
pub(crate) mod starts;
use retries::RetryOutcome;
pub(crate) use retries::SetupRetries;
#[cfg(desktop)]
pub(super) use starts::act_on_starts;
use starts::{PrivateStartView, StartRoute};

use super::CollaborationError;
use super::scoped::{ShareBlock, SharedParent, member_block, parse_person_key, shared_parent};
use crate::chat::channels::{
    NewConversationRows, insert_conversation_rows, new_channel_details, normalized_channel_name,
    read_channel,
};
use ganbaru_chat_contracts::models::{ChatChannelId, ChatChannelRead, ChatError, ChatErrorCode};
use ganbaru_collaboration::{
    ChildSpaces, Member, MemberStatus, PrivateAdmission, PrivateConversationKind, ScopeState,
    ShareableScopes, members_of_space, plan_private_members, space_of_scope,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::{
    Capabilities, RowKey, ScopeKind, ScopeRoot, SpaceId, SpaceMembership,
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection, SqlitePool};
use tauri::{AppHandle, Runtime};

/// Most private conversations of one project a list returns.
const MAX_LISTED_CONVERSATIONS: i64 = 256;

/// Most waiting admissions one conversation keeps, the most people a private channel lists.
const MAX_WAITING_ADMISSIONS: i64 = ganbaru_collaboration::MAX_PRIVATE_CHANNEL_MEMBERS as i64;

/// The private conversations of a project and whether this device can start one.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateConversationsView {
    /// Whether the project belongs to an active shared space, without which nothing is private
    /// to anyone.
    project_shared: bool,
    /// Why this build or device cannot start a private conversation in the project, `None`
    /// when it can.
    block: Option<ShareBlock>,
    /// Which device founds a private conversation started here, `None` when no desktop of the
    /// person can.
    route: Option<StartRoute>,
    conversations: Vec<PrivateConversationView>,
    /// The starts of this person whose conversation has not reached this device.
    starts: Vec<PrivateStartView>,
}

/// One private channel or direct conversation.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrivateConversationView {
    kind: PrivateKindView,
    conversation_id: String,
    /// The channel, `None` for a direct conversation.
    channel_id: Option<String>,
    /// The channel name, `None` for a direct conversation.
    name: Option<String>,
    state: PrivateStateView,
    /// Whether the reader created it, so only they finish or discard its setup.
    created_by_self: bool,
    /// The people it admits or waits to admit besides the reader.
    people: Vec<PrivatePersonView>,
    /// Root messages others posted past the reader's own read cursor.
    unread_count: u32,
    /// Whether it is a direct conversation whose other person is no longer an active member
    /// of the project, which leaves it read only.
    partner_left: bool,
}

/// One person of a private conversation besides the reader.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrivatePersonView {
    person_key: String,
    /// The contact or member directory name, `None` when neither names the person.
    name: Option<String>,
    /// Whether the person is admitted; `false` while their admission waits for the setup to
    /// finish.
    admitted: bool,
}

/// What a private conversation is, as the interface names it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrivateKindView {
    Channel,
    Direct,
}

/// Where a private conversation's space stands.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrivateStateView {
    /// The rows are held on this device and the space is not founded yet.
    Held,
    /// The founding is placed and waits for its bind.
    Pending,
    /// The space is founded.
    Active,
}

/// Why a person is not admitted yet.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotAddedReason {
    /// The conversation is still held on this device; finishing the setup founds it and admits
    /// the person.
    Held,
    /// The space waits for its bind; finishing the setup once it binds admits the person.
    Founding,
    /// The anchor did not take the admission; finishing the setup retries it.
    Refused,
    /// The person is no longer an active member of the project, so nobody admits them.
    NotMember,
}

/// A person not admitted by a setup step, with the reason.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NotAddedView {
    person_key: String,
    reason: NotAddedReason,
}

/// A request naming a project.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateConversationsRequest {
    project_id: String,
}

/// A request to create a private channel with its first members.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateChannelRequest {
    project_id: String,
    name: String,
    #[serde(default)]
    topic: String,
    /// The people to admit, as person key text.
    member_keys: Vec<String>,
}

/// A request to open the direct conversation with one person.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectConversationRequest {
    project_id: String,
    person_key: String,
}

/// A request naming one private conversation of a project.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateConversationRequest {
    project_id: String,
    conversation_id: String,
}

/// Where a private conversation's setup stands after a step: its state and the people the
/// step did not admit.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrivateSettled {
    conversation_id: String,
    state: PrivateStateView,
    /// Each person not admitted yet; finishing the setup retries them.
    not_added: Vec<NotAddedView>,
    /// Why this step stopped short, when it did after the rows were committed, so the
    /// interface shows the cause once next to Finish setting up.
    stopped: Option<CollaborationError>,
}

/// A created private channel and where its setup stands.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateChannelCreated {
    channel: ChatChannelRead,
    #[serde(flatten)]
    settled: PrivateSettled,
}

/// The private conversations of a project, with whether this device can start one.
#[tauri::command]
pub async fn collaboration_private_conversations<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateConversationsRequest,
) -> Result<PrivateConversationsView, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let foundings = Foundings::of(&app, &crate::vault::active_vault_id(&app)?);
    // Pruning runs where the conversations are read, since a phone runs no collaboration pass.
    if let Err(error) = starts::prune_active_starts(&app, &pool, &own).await {
        eprintln!("collaboration: prune private conversation starts: {error:?}");
    }
    let route = starts::start_route(&app, &pool).await;
    private_conversations(
        &pool,
        &request.project_id,
        &own,
        &foundings,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        route,
        super::scoped::now_ms(),
    )
    .await
}

/// Lists the private conversations of `project_id` that `own` reads: held rows of their own,
/// and the restricted child spaces of the project rooted at a channel or direct conversation.
/// Only private roots are read, so the bound applies to them alone.
#[allow(clippy::too_many_arguments)]
pub(super) async fn private_conversations(
    pool: &SqlitePool,
    project_id: &str,
    own: &PersonPublicKey,
    foundings: &Foundings,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    route: Option<StartRoute>,
    now_ms: i64,
) -> Result<PrivateConversationsView, CollaborationError> {
    let parent = project_parent(pool, project_id).await?;
    let block = match &parent {
        None => None,
        Some(parent) => start_block(pool, parent, own, scopes, child_spaces, route, now_ms).await?,
    };
    let rows = sqlx::query(
        "WITH roots AS (
           SELECT conversation.id AS conversation_id, channel.id AS channel_id, channel.name,
                  conversation.created_at,
                  CASE WHEN channel.id IS NULL THEN 'chat_conversation' ELSE 'chat_channel' END
                    AS root_kind,
                  COALESCE(channel.id, conversation.id) AS root_key
           FROM chat_conversations conversation
           LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
           WHERE conversation.project_id = ?
             AND conversation.conversation_kind IN ('channel', 'direct_message')
             AND conversation.archived_at IS NULL
         )
         SELECT conversation_id, channel_id, name FROM roots
         WHERE EXISTS (SELECT 1 FROM sync_held_roots held
                       WHERE held.scope_kind = roots.root_kind AND held.root_key = roots.root_key)
            OR EXISTS (SELECT 1 FROM sync_scopes scope
                       WHERE scope.scope_kind = roots.root_kind AND scope.root_key = roots.root_key)
         ORDER BY created_at, conversation_id
         LIMIT ?",
    )
    .bind(project_id)
    .bind(MAX_LISTED_CONVERSATIONS)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the project's conversations", error))?;
    let people = match &parent {
        Some(parent) => super::scoped::people_sources(pool, None, Some(parent.space), now_ms)
            .await
            .map_err(CollaborationError::Failed)?,
        None => ganbaru_collaboration::PeopleSources::default(),
    };
    let local_id = own.contact_id();
    // A direct conversation with a blocked person stays listed with its history but counts
    // nothing unread, since what they post after the block is not shown.
    let blocked = blocked_people(pool).await?;
    let members = match &parent {
        Some(parent) => active_members(pool, &parent.space, now_ms).await?,
        None => HashSet::new(),
    };
    let mut conversations = Vec::new();
    for row in rows {
        let conversation_id: String = row.get("conversation_id");
        let channel_id: Option<String> = row.get("channel_id");
        let name: Option<String> = row.get("name");
        let root = conversation_root(&conversation_id, channel_id.as_deref())?;
        let Some(standing) =
            private_standing(pool, &root, &conversation_id, own, foundings, now_ms).await?
        else {
            continue;
        };
        let unread_count = if channel_id.is_none() && standing.with_blocked(&blocked) {
            0
        } else {
            crate::chat::channels::conversation_unread_count(pool, &conversation_id, &local_id)
                .await
                .map_err(|error| CollaborationError::Failed(error.message))?
        };
        conversations.push(PrivateConversationView {
            kind: if channel_id.is_some() {
                PrivateKindView::Channel
            } else {
                PrivateKindView::Direct
            },
            partner_left: channel_id.is_none()
                && parent.is_some()
                && standing.partner_left(&members),
            created_by_self: ganbaru_sync_contracts::key_commits_to(root.key.as_str(), &local_id),
            conversation_id,
            channel_id,
            name,
            state: standing.state,
            unread_count,
            people: standing
                .named()
                .iter()
                .map(|(person, admitted)| PrivatePersonView {
                    person_key: person.to_text(),
                    name: parent
                        .as_ref()
                        .and_then(|parent| people.resolve_in(Some(parent.space), person).name),
                    admitted: *admitted,
                })
                .collect(),
        });
    }
    let starts = starts::listed_starts(
        pool,
        project_id,
        own,
        &people,
        parent.as_ref().map(|parent| parent.space),
    )
    .await?;
    Ok(PrivateConversationsView {
        project_shared: parent.is_some(),
        block,
        route: route.filter(|_| block.is_none()),
        conversations,
        starts,
    })
}

/// Creates a private channel in a shared project and admits the people it lists.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_private_channel<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateChannelRequest,
) -> Result<PrivateChannelCreated, CollaborationError> {
    use tauri::Manager;
    let picks = parse_keys(&request.member_keys)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let signer = DeviceSigner::of(&app).await?;
    let created = create_private_channel(
        &pool,
        app.state::<ganbaru_sync_replica::service::SyncRuntime>()
            .inner(),
        &signer,
        &request,
        &picks,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        None,
    )
    .await;
    if let Ok(created) = &created {
        follow_founding(&app, &created.settled);
    }
    super::emit_changed(&app);
    created
}

/// Opens the direct conversation of a shared project with one person, creating it when none
/// exists. Either person may have created it, and any member of the project creates one.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_open_direct_conversation<R: Runtime>(
    app: AppHandle<R>,
    request: DirectConversationRequest,
) -> Result<PrivateSettled, CollaborationError> {
    use tauri::Manager;
    let other = parse_person_key(&request.person_key)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let signer = DeviceSigner::of(&app).await?;
    let opened = open_direct_conversation(
        &pool,
        app.state::<ganbaru_sync_replica::service::SyncRuntime>()
            .inner(),
        &signer,
        &request.project_id,
        &own,
        &other,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        None,
    )
    .await;
    if let Ok(opened) = &opened {
        follow_founding(&app, opened);
    }
    super::emit_changed(&app);
    opened
}

/// Finishes setting up a private conversation this person created: founds it when it is still
/// held and retries every admission that waits.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_finish_private_conversation<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateConversationRequest,
) -> Result<PrivateSettled, CollaborationError> {
    use tauri::Manager;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let signer = DeviceSigner::of(&app).await?;
    let finished = finish_private_conversation(
        &pool,
        app.state::<ganbaru_sync_replica::service::SyncRuntime>()
            .inner(),
        &signer,
        &request,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
    )
    .await;
    if let Ok(finished) = &finished {
        follow_founding(&app, finished);
    }
    super::emit_changed(&app);
    finished
}

/// Wakes the collaboration pass when a setup step left the conversation founding, so the pass
/// runs at its eager pace and finishes the setup soon after the bind applies.
#[cfg(desktop)]
fn follow_founding<R: Runtime>(app: &AppHandle<R>, settled: &PrivateSettled) {
    use tauri::Manager;
    if settled.state == PrivateStateView::Pending {
        app.state::<super::CollaborationPass>().wake();
    }
}

/// Discards a private conversation this person created whose founding never went through:
/// its rows are deleted and the hold released before anything of it sealed.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_discard_private_conversation<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateConversationRequest,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let foundings = Foundings::of(&app, &crate::vault::active_vault_id(&app)?);
    let discarded = discard_private_conversation(&pool, &request, &own, &foundings).await;
    super::emit_changed(&app);
    discarded
}

/// Retries the setup of each private conversation this person created that is unfinished:
/// held after a founding that failed, or active with people still waiting, as a founding that
/// waited for the project's anchor leaves them. `retries` spaces the attempts of each setup, so
/// one the anchor did not take is tried again on a later pass after a growing wait instead of
/// on every pass. Returns whether anything changed.
#[cfg(desktop)]
pub(super) async fn settle_founded<R: Runtime>(
    app: &AppHandle<R>,
    retries: &mut SetupRetries,
) -> Result<bool, CollaborationError> {
    use tauri::Manager;
    let pool = crate::contacts::contacts_pool(app).await?;
    let (own, _) = super::scoped::own_person(app, &pool).await?;
    let signer = DeviceSigner::of(app).await?;
    let runtime = app.state::<ganbaru_sync_replica::service::SyncRuntime>();
    retry_unfinished(
        &pool,
        runtime.inner(),
        &signer,
        &own,
        retries,
        std::time::Instant::now(),
    )
    .await
}

/// [`settle_founded`] against an explicit vault, signer, and clock.
#[cfg(desktop)]
pub(super) async fn retry_unfinished(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    own: &PersonPublicKey,
    retries: &mut SetupRetries,
    now: std::time::Instant,
) -> Result<bool, CollaborationError> {
    let pending: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT conversation.id, conversation.project_id
         FROM collaboration_private_admissions waiting
         JOIN chat_conversations conversation ON conversation.id = waiting.conversation_id
         WHERE conversation.project_id IS NOT NULL
         LIMIT ?",
    )
    .bind(MAX_LISTED_CONVERSATIONS)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the waiting admissions", error))?;
    retries.retain(&pending.iter().map(|(id, _)| id.clone()).collect());
    let mut changed = false;
    for (conversation_id, project_id) in pending {
        if !retries.due(&conversation_id, now) {
            continue;
        }
        let request = PrivateConversationRequest {
            project_id,
            conversation_id,
        };
        let Ok(root) = own_private_root(pool, &request, own).await else {
            continue;
        };
        let standing = private_standing(
            pool,
            &root,
            &request.conversation_id,
            own,
            &signer.foundings,
            super::scoped::now_ms(),
        )
        .await?;
        // A founding placed waits for its bind, which the sync pass applies, so nothing is
        // tried and no wait grows until the child is active.
        if !matches!(
            standing.map(|standing| standing.state),
            Some(PrivateStateView::Held | PrivateStateView::Active)
        ) {
            continue;
        }
        let finished = finish_private_conversation(
            pool,
            runtime,
            signer,
            &request,
            own,
            &ShareableScopes::released(),
            ChildSpaces::released(),
        )
        .await;
        // An admission the outbox took may still be refused by the anchor, so the setup is
        // settled only once nobody waits.
        let outcome = match &finished {
            Ok(settled) => match &settled.stopped {
                Some(error) => RetryOutcome::of_error(error),
                None if settled.state == PrivateStateView::Active
                    && waiting_people(pool, &request.conversation_id)
                        .await?
                        .is_empty() =>
                {
                    RetryOutcome::Settled
                }
                None => RetryOutcome::Unfinished,
            },
            Err(error) => {
                eprintln!("collaboration: finish a private conversation setup: {error:?}");
                RetryOutcome::of_error(error)
            }
        };
        retries.record(&request.conversation_id, outcome, now);
        changed = true;
    }
    Ok(changed)
}

/// The foundings of private conversations this device placed whose bind the project's anchor
/// has not sequenced yet, read from the device-local sync files. A member founds on their own
/// desktop, and the founding waits there until the bind comes back through the project's log.
#[derive(Default)]
pub(super) struct Foundings(Option<ganbaru_sync_replica::writer::SyncFiles>);

impl Foundings {
    /// The foundings kept for `vault_id`. Sync files that cannot be opened keep none, so a
    /// waiting founding reads as held and finishing it again finds the kept founding.
    pub(super) fn of<R: Runtime>(app: &AppHandle<R>, vault_id: &str) -> Self {
        match crate::sync::sync_files(app, vault_id) {
            Ok(files) => Self(Some(files)),
            Err(error) => {
                eprintln!("collaboration: open the sync files for the kept foundings: {error}");
                Self(None)
            }
        }
    }

    /// Whether a founding of `root` this device placed waits for its bind.
    fn waits(&self, root: &ScopeRoot) -> Result<bool, CollaborationError> {
        let Some(files) = &self.0 else {
            return Ok(false);
        };
        files
            .kept_founding_for(root)
            .map(|kept| kept.is_some())
            .map_err(|error| {
                CollaborationError::Failed(format!("read the kept foundings: {error}"))
            })
    }
}

/// The device key that signs the admissions into a child space this device anchors.
#[cfg(desktop)]
pub(super) struct DeviceSigner {
    pub(super) device: ganbaru_sync_contracts::DeviceKeyPair,
    /// The active vault, whose spaces the admissions go to.
    pub(super) vault_id: String,
    /// The foundings this device placed in the active vault.
    pub(super) foundings: Foundings,
}

#[cfg(desktop)]
impl DeviceSigner {
    /// The accepting device key of the active vault, the key its logs enroll.
    pub(super) async fn of<R: Runtime>(app: &AppHandle<R>) -> Result<Self, CollaborationError> {
        let vault_id = crate::vault::active_vault_id(app)?;
        let (device, _) = crate::sync::accepting_device_keys(app, &vault_id).await?;
        let foundings = Foundings::of(app, &vault_id);
        Ok(Self {
            device,
            vault_id,
            foundings,
        })
    }

    /// Signs the admission of `admission` into `space` under its charter `charter`.
    pub(super) fn admit(
        &self,
        space: SpaceId,
        charter: ganbaru_sync_contracts::Digest32,
        admission: &PrivateAdmission,
        now_ms: i64,
    ) -> Result<ganbaru_sync_contracts::SignedProposal, CollaborationError> {
        use ganbaru_sync_contracts::{AdminPublicKey, Entry, PersonAdmit, Proposal};
        ganbaru_sync_contracts::sign_device_proposal(
            &Proposal {
                space,
                charter,
                author: AdminPublicKey::from_bytes(*self.device.public_key().as_bytes()),
                created_at_ms: now_ms,
                entry: Entry::PersonAdmit(PersonAdmit {
                    person_key: admission.person,
                    capabilities: admission.capabilities,
                    expires_at_ms: admission.expires_at_ms,
                }),
            },
            &self.device,
        )
        .map_err(|error| CollaborationError::Failed(format!("sign the admission: {error}")))
    }
}

/// The create of a private channel: every check runs before a row is written, then the rows
/// and the people to admit are inserted and held in one transaction, the child is founded, and
/// each person admitted. The name must be free in the project, held channels included; a held
/// channel is finished or discarded by its id instead. The ids are random, or derive from the
/// id of the private conversation `start` the channel founds.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn create_private_channel(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    request: &PrivateChannelRequest,
    picks: &[PersonPublicKey],
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    start: Option<&str>,
) -> Result<PrivateChannelCreated, CollaborationError> {
    let now_ms = super::scoped::now_ms();
    refuse_blocked(pool, picks).await?;
    let parent = startable_parent(
        pool,
        &request.project_id,
        own,
        ScopeKind::ChatChannel,
        scopes,
        child_spaces,
        now_ms,
    )
    .await?;
    let admissions = plan(
        PrivateConversationKind::Channel,
        own,
        picks,
        pool,
        &parent,
        now_ms,
    )
    .await?;
    let name = normalized_channel_name(&request.name).map_err(chat_refusal)?;
    let (name, topic) = new_channel_details(pool, &request.project_id, &name, &request.topic)
        .await
        .map_err(chat_refusal)?;
    let rows = match start {
        Some(start) => {
            NewConversationRows::for_start(&own.contact_id(), &request.project_id, start, true)
                .map_err(chat_refusal)?
        }
        None => {
            let requested =
                ChatChannelId::new(ganbaru_chat::ids::new_id("channel").map_err(chat_refusal)?)
                    .map_err(CollaborationError::InvalidRequest)?;
            NewConversationRows::channel(&own.contact_id(), &request.project_id, &requested)
                .map_err(chat_refusal)?
        }
    };
    let waiting: Vec<PersonPublicKey> = admissions
        .iter()
        .map(|admission| admission.person)
        .collect();
    insert_held(pool, &rows, Some((&name, &topic)), &waiting, now_ms).await?;
    let channel_id = rows.channel_id().map_err(chat_refusal)?;
    let root = scope_root(ScopeKind::ChatChannel, channel_id.as_str())?;
    let settled = settle_held(
        pool,
        runtime,
        signer,
        &rows.conversation_id,
        root,
        &parent,
        own,
        child_spaces,
    )
    .await?;
    let channel = read_channel(pool, &channel_id)
        .await
        .map_err(chat_refusal)?;
    Ok(PrivateChannelCreated { channel, settled })
}

/// The open of a direct conversation: an existing one of either person whose people are
/// exactly the other person is returned, its setup finished first when `own` created it, and
/// otherwise `own` creates one and admits `other`, under a random id or one derived from the id
/// of the private conversation `start` it founds.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn open_direct_conversation(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    project_id: &str,
    own: &PersonPublicKey,
    other: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    start: Option<&str>,
) -> Result<PrivateSettled, CollaborationError> {
    let now_ms = super::scoped::now_ms();
    crate::chat::channels::validate_project_id(project_id).map_err(chat_refusal)?;
    refuse_blocked(pool, std::slice::from_ref(other)).await?;
    if let Some(found) =
        find_direct(pool, project_id, own, other, &signer.foundings, now_ms).await?
    {
        if !found.created_by_own || found.standing.complete() {
            return Ok(PrivateSettled {
                conversation_id: found.conversation_id,
                state: found.standing.state,
                not_added: Vec::new(),
                stopped: None,
            });
        }
        let parent = startable_parent(
            pool,
            project_id,
            own,
            ScopeKind::ChatConversation,
            scopes,
            child_spaces,
            now_ms,
        )
        .await?;
        let root = scope_root(ScopeKind::ChatConversation, &found.conversation_id)?;
        return settle(
            pool,
            runtime,
            signer,
            &found.conversation_id,
            root,
            &parent,
            own,
            child_spaces,
        )
        .await;
    }
    let parent = startable_parent(
        pool,
        project_id,
        own,
        ScopeKind::ChatConversation,
        scopes,
        child_spaces,
        now_ms,
    )
    .await?;
    plan(
        PrivateConversationKind::Direct,
        own,
        std::slice::from_ref(other),
        pool,
        &parent,
        now_ms,
    )
    .await?;
    crate::chat::channels::require_active_project(pool, project_id)
        .await
        .map_err(chat_refusal)?;
    let rows = match start {
        Some(start) => NewConversationRows::for_start(&own.contact_id(), project_id, start, false),
        None => NewConversationRows::direct(&own.contact_id(), project_id),
    }
    .map_err(chat_refusal)?;
    insert_held(pool, &rows, None, std::slice::from_ref(other), now_ms).await?;
    let root = scope_root(ScopeKind::ChatConversation, &rows.conversation_id)?;
    settle_held(
        pool,
        runtime,
        signer,
        &rows.conversation_id,
        root,
        &parent,
        own,
        child_spaces,
    )
    .await
}

/// The finish of a private conversation's setup, keyed by its id: refused unless `own`
/// created it and it is private, a no-op once it is founded with nobody waiting.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn finish_private_conversation(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    request: &PrivateConversationRequest,
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
) -> Result<PrivateSettled, CollaborationError> {
    let now_ms = super::scoped::now_ms();
    let root = own_private_root(pool, request, own).await?;
    let standing = private_standing(
        pool,
        &root,
        &request.conversation_id,
        own,
        &signer.foundings,
        now_ms,
    )
    .await?
    .ok_or_else(not_private)?;
    if standing.complete() {
        return Ok(PrivateSettled {
            conversation_id: request.conversation_id.clone(),
            state: standing.state,
            not_added: Vec::new(),
            stopped: None,
        });
    }
    let parent = startable_parent(
        pool,
        &request.project_id,
        own,
        root.kind,
        scopes,
        child_spaces,
        now_ms,
    )
    .await?;
    settle(
        pool,
        runtime,
        signer,
        &request.conversation_id,
        root,
        &parent,
        own,
        child_spaces,
    )
    .await
}

/// The discard of a held private conversation `own` created: in one transaction its rows go,
/// with the people waiting to be admitted, and the hold is released. A conversation whose
/// founding was placed is refused, since its root may be bound already.
pub(super) async fn discard_private_conversation(
    pool: &SqlitePool,
    request: &PrivateConversationRequest,
    own: &PersonPublicKey,
    foundings: &Foundings,
) -> Result<(), CollaborationError> {
    let root = own_private_root(pool, request, own).await?;
    let founded = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| failed("begin the discard", error))?;
    if founded.is_some() || foundings.waits(&root)? || !root_held(&mut transaction, &root).await? {
        return Err(CollaborationError::Refused(
            "only a private conversation whose setup never started its space can be discarded"
                .to_string(),
        ));
    }
    sqlx::query("DELETE FROM chat_conversations WHERE id = ?")
        .bind(&request.conversation_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed("delete the held rows", error))?;
    Engine::vault()
        .release_root(&mut transaction, &root)
        .await
        .map_err(|error| CollaborationError::Failed(format!("release the held rows: {error}")))?;
    transaction
        .commit()
        .await
        .map_err(|error| failed("commit the discard", error))
}

/// The root of the private conversation `request` names, refused unless it belongs to the
/// project and its root id commits to `own`.
async fn own_private_root(
    pool: &SqlitePool,
    request: &PrivateConversationRequest,
    own: &PersonPublicKey,
) -> Result<ScopeRoot, CollaborationError> {
    crate::chat::channels::validate_project_id(&request.project_id).map_err(chat_refusal)?;
    let row = sqlx::query(
        "SELECT channel.id AS channel_id
         FROM chat_conversations conversation
         LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
         WHERE conversation.id = ? AND conversation.project_id = ?
           AND conversation.conversation_kind IN ('channel', 'direct_message')",
    )
    .bind(&request.conversation_id)
    .bind(&request.project_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| failed("read the conversation", error))?
    .ok_or_else(|| {
        CollaborationError::Refused("the project has no such conversation".to_string())
    })?;
    let channel_id: Option<String> = row.get("channel_id");
    let root = conversation_root(&request.conversation_id, channel_id.as_deref())?;
    if !ganbaru_sync_contracts::key_commits_to(root.key.as_str(), &own.contact_id()) {
        return Err(CollaborationError::NotPermitted(
            "only the person who created a private conversation sets it up".to_string(),
        ));
    }
    Ok(root)
}

/// The project's shared space when `own` can start a private conversation of `kind` in it
/// from this device, refused with the reason otherwise.
async fn startable_parent(
    pool: &SqlitePool,
    project_id: &str,
    own: &PersonPublicKey,
    kind: ScopeKind,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<SharedParent, CollaborationError> {
    if !scopes.allows(kind) {
        return Err(ShareBlock::NotShareable.refusal());
    }
    let parent = project_parent(pool, project_id)
        .await?
        .ok_or_else(|| CollaborationError::NotShared("the project is not shared".to_string()))?;
    if let Some(block) =
        member_block(pool, &parent, own, needed(kind), child_spaces, now_ms).await?
    {
        return Err(block.refusal());
    }
    Ok(parent)
}

/// Why `own` cannot start a private conversation in the project's space `parent`. A device with
/// no `route` to a desktop of the person cannot start one, and a person who is not an active
/// member there reads the project as not shareable.
async fn start_block(
    pool: &SqlitePool,
    parent: &SharedParent,
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    route: Option<StartRoute>,
    now_ms: i64,
) -> Result<Option<ShareBlock>, CollaborationError> {
    if !scopes.allows(ScopeKind::ChatChannel) && !scopes.allows(ScopeKind::ChatConversation) {
        return Ok(Some(ShareBlock::NotShareable));
    }
    if route.is_none() {
        return Ok(Some(ShareBlock::NoLinkedDesktop));
    }
    let direct = needed(ScopeKind::ChatConversation);
    match member_block(pool, parent, own, direct, child_spaces, now_ms).await {
        Err(CollaborationError::NotPermitted(_) | CollaborationError::NotShared(_)) => {
            Ok(Some(ShareBlock::NotShareable))
        }
        other => other,
    }
}

/// The capability starting a private conversation of `kind` takes in the project's space: a
/// private channel needs channel management, while any member opens a direct conversation.
fn needed(kind: ScopeKind) -> Capabilities {
    if kind == ScopeKind::ChatChannel {
        Capabilities::MANAGE_CHANNELS
    } else {
        Capabilities::NONE
    }
}

/// The shared space the project's rows live in, `None` when the project is not shared. A
/// closed space is refused.
async fn project_parent(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Option<SharedParent>, CollaborationError> {
    shared_parent(pool, &scope_root(ScopeKind::Project, project_id)?).await
}

/// The admissions for `picks` among the active members of the project's space.
async fn plan(
    kind: PrivateConversationKind,
    own: &PersonPublicKey,
    picks: &[PersonPublicKey],
    pool: &SqlitePool,
    parent: &SharedParent,
    now_ms: i64,
) -> Result<Vec<PrivateAdmission>, CollaborationError> {
    let members = members_of_space(pool, &parent.space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    plan_private_members(kind, own, picks, &members)
        .map_err(|error| CollaborationError::InvalidRequest(error.to_string()))
}

/// Inserts `rows` with the people `waiting` to be admitted and holds their root back from every
/// seal, in one transaction.
async fn insert_held(
    pool: &SqlitePool,
    rows: &NewConversationRows,
    details: Option<(&str, &str)>,
    waiting: &[PersonPublicKey],
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let root = match &rows.channel_id {
        Some(channel_id) => scope_root(ScopeKind::ChatChannel, channel_id)?,
        None => scope_root(ScopeKind::ChatConversation, &rows.conversation_id)?,
    };
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| failed("begin the private rows", error))?;
    let participant = ganbaru_chat::local_participant::ensure_local_participant(&mut transaction)
        .await
        .map_err(chat_refusal)?;
    if participant != rows.local_id {
        return Err(CollaborationError::Failed(
            "the local participant is not the person creating the rows".to_string(),
        ));
    }
    insert_conversation_rows(&mut transaction, rows, details)
        .await
        .map_err(chat_refusal)?;
    for person in waiting {
        sqlx::query(
            "INSERT INTO collaboration_private_admissions (conversation_id, person_key, created_at_ms)
             VALUES (?, ?, ?)",
        )
        .bind(&rows.conversation_id)
        .bind(person.to_text())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await
        .map_err(|error| failed("keep the people to admit", error))?;
    }
    Engine::vault()
        .hold_root(&mut transaction, &root, u64::try_from(now_ms).unwrap_or(0))
        .await
        .map_err(|error| CollaborationError::Failed(format!("hold the private rows: {error}")))?;
    transaction
        .commit()
        .await
        .map_err(|error| failed("commit the private rows", error))
}

/// Founds `root` as a restricted child of `parent` when it is still held, then admits each
/// person waiting for `conversation_id`. A person stops waiting once the child lists them as
/// active, or once they are no longer a project member; a refused admission keeps waiting for
/// the next finish. While the founding waits for
/// its bind, everyone waiting is reported as founding.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
async fn settle(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    conversation_id: &str,
    root: ScopeRoot,
    parent: &SharedParent,
    own: &PersonPublicKey,
    child_spaces: ChildSpaces,
) -> Result<PrivateSettled, CollaborationError> {
    let waiting = waiting_people(pool, conversation_id).await?;
    let found = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let settled = |state, not_added| PrivateSettled {
        conversation_id: conversation_id.to_string(),
        state,
        not_added,
        stopped: None,
    };
    let (space, charter) = match found {
        Some(found) if found.state == ScopeState::Active => {
            let (_, charter) =
                super::scoped::space_authorization(pool, signer.vault_id.as_str(), found.space)
                    .await?;
            (found.space, charter.hash())
        }
        Some(_) => {
            let not_added = waiting
                .iter()
                .map(|person| not_added(person, NotAddedReason::Founding))
                .collect();
            return Ok(settled(PrivateStateView::Pending, not_added));
        }
        None => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|error| failed("acquire a connection", error))?;
            if !root_held(&mut conn, &root).await? {
                return Err(not_private());
            }
            drop(conn);
            let charter = super::scoped::found_child(
                pool,
                runtime,
                root,
                parent,
                SpaceMembership::Explicit,
                child_spaces,
            )
            .await?;
            // A member's founding waits for the project's anchor to sequence its bind, and the
            // admissions follow once the child is active here.
            if !super::scoped::anchors_space(pool, &parent.space)
                .await
                .map_err(CollaborationError::Failed)?
            {
                let not_added = waiting
                    .iter()
                    .map(|person| not_added(person, NotAddedReason::Founding))
                    .collect();
                return Ok(settled(PrivateStateView::Pending, not_added));
            }
            (charter.charter.space, charter.hash())
        }
    };
    let now_ms = super::scoped::now_ms();
    let project = members_of_space(pool, &parent.space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let members = members_of_space(pool, &space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let mut refused = Vec::new();
    for person in &waiting {
        if is_active(&members, person) {
            stop_waiting(pool, conversation_id, person).await?;
            continue;
        }
        let planned = plan_private_members(
            PrivateConversationKind::Channel,
            own,
            std::slice::from_ref(person),
            &project,
        );
        let Ok(admissions) = planned else {
            stop_waiting(pool, conversation_id, person).await?;
            refused.push(not_added(person, NotAddedReason::NotMember));
            continue;
        };
        for admission in &admissions {
            let proposal = signer.admit(space, charter, admission, now_ms)?;
            let placed = super::scoped::place_proposal(
                runtime,
                space,
                ganbaru_sync_replica::service::SpaceProposal::Signed(proposal),
                "admit a person to the private conversation",
                super::scoped::PASS_ANSWER_TIMEOUT,
            )
            .await;
            match placed {
                Ok(_) => {
                    let members = members_of_space(pool, &space, super::scoped::now_ms())
                        .await
                        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
                    if is_active(&members, person) {
                        stop_waiting(pool, conversation_id, person).await?;
                    }
                }
                Err(error) => {
                    eprintln!("collaboration: private conversation admission: {error:?}");
                    refused.push(not_added(person, NotAddedReason::Refused));
                }
            }
        }
        if admissions.is_empty() {
            stop_waiting(pool, conversation_id, person).await?;
        }
    }
    Ok(settled(PrivateStateView::Active, refused))
}

/// The first [`settle`] of a conversation whose rows this command just held. The rows are
/// committed by then, so a failed step answers where the setup stands instead of an error: the
/// conversation exists, and Finish setting up resumes it by its id, where creating it again
/// would find its name taken.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
async fn settle_held(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    conversation_id: &str,
    root: ScopeRoot,
    parent: &SharedParent,
    own: &PersonPublicKey,
    child_spaces: ChildSpaces,
) -> Result<PrivateSettled, CollaborationError> {
    let error = match settle(
        pool,
        runtime,
        signer,
        conversation_id,
        root.clone(),
        parent,
        own,
        child_spaces,
    )
    .await
    {
        Ok(settled) => return Ok(settled),
        Err(error) => error,
    };
    let Some(standing) = private_standing(
        pool,
        &root,
        conversation_id,
        own,
        &signer.foundings,
        super::scoped::now_ms(),
    )
    .await?
    else {
        return Err(error);
    };
    let reason = match standing.state {
        PrivateStateView::Held => NotAddedReason::Held,
        PrivateStateView::Pending => NotAddedReason::Founding,
        PrivateStateView::Active => NotAddedReason::Refused,
    };
    Ok(PrivateSettled {
        conversation_id: conversation_id.to_string(),
        state: standing.state,
        not_added: standing
            .people
            .iter()
            .filter(|(_, admitted)| !admitted)
            .map(|(person, _)| not_added(person, reason))
            .collect(),
        stopped: Some(error),
    })
}

/// How a private conversation stands for the reader.
struct Standing {
    state: PrivateStateView,
    /// Each person besides the reader, with whether they are admitted: the child's active
    /// members, then the people still waiting to be admitted.
    people: Vec<(PersonPublicKey, bool)>,
    /// The people a direct conversation's child removed, so a conversation whose other person
    /// left the project still names them.
    former: Vec<PersonPublicKey>,
}

impl Standing {
    /// Whether nothing of the setup is left: founded, with nobody waiting.
    fn complete(&self) -> bool {
        self.state == PrivateStateView::Active && self.people.iter().all(|(_, admitted)| *admitted)
    }

    /// Whether nobody it lists, admitted or waiting, is still an active member of the project,
    /// whose `members` are given: a direct conversation in that standing is read only, as its
    /// other person left the project and nothing written there reaches them.
    fn partner_left(&self, members: &HashSet<PersonPublicKey>) -> bool {
        !self
            .people
            .iter()
            .any(|(person, _)| members.contains(person))
    }

    /// The people a view names: the people it lists, or the people a direct conversation's
    /// child removed when it lists nobody.
    fn named(&self) -> Vec<(PersonPublicKey, bool)> {
        if self.people.is_empty() {
            self.former.iter().map(|person| (*person, true)).collect()
        } else {
            self.people.clone()
        }
    }

    /// Whether it lists anyone in `blocked`, admitted or waiting.
    fn with_blocked(&self, blocked: &HashSet<String>) -> bool {
        self.people
            .iter()
            .any(|(person, _)| blocked.contains(&person.to_text()))
    }
}

/// The public keys of the people this vault blocks.
pub(super) async fn blocked_people(
    pool: &SqlitePool,
) -> Result<HashSet<String>, CollaborationError> {
    crate::contacts::store::blocked_keys(pool)
        .await
        .map_err(CollaborationError::Failed)
}

/// Refuses a private conversation with anyone in `people` this vault blocks, so blocking a
/// person also stops starting one with them.
pub(super) async fn refuse_blocked(
    pool: &SqlitePool,
    people: &[PersonPublicKey],
) -> Result<(), CollaborationError> {
    let blocked = blocked_people(pool).await?;
    if people
        .iter()
        .any(|person| blocked.contains(&person.to_text()))
    {
        return Err(CollaborationError::Refused(
            "you blocked this person".to_string(),
        ));
    }
    Ok(())
}

/// Whether this vault blocks someone the direct conversation `conversation_id` lists besides
/// the local person, admitted or waiting. A conversation that is not private to its people, or
/// a vault with no person identity, lists nobody to block.
pub(crate) async fn direct_partner_blocked(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<bool, CollaborationError> {
    let own: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(pool)
            .await
            .map_err(|error| failed("read the person identity", error))?;
    let Some(own) = own.and_then(|key| PersonPublicKey::from_text(&key).ok()) else {
        return Ok(false);
    };
    let blocked = blocked_people(pool).await?;
    if blocked.is_empty() {
        return Ok(false);
    }
    let root = scope_root(ScopeKind::ChatConversation, conversation_id)?;
    let standing = private_standing(
        pool,
        &root,
        conversation_id,
        &own,
        &Foundings::default(),
        super::scoped::now_ms(),
    )
    .await?;
    Ok(standing.is_some_and(|standing| standing.with_blocked(&blocked)))
}

/// Whether the direct conversation `conversation_id` of a shared project lists nobody besides
/// the local person, admitted or waiting, who is still an active member of the project: its
/// other person left the project or was removed from it, so it is read only for whoever still
/// holds it. A conversation that is not private to its people, outside a shared project, or a
/// vault with no person identity answers `false`.
pub(crate) async fn direct_partner_left(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<bool, CollaborationError> {
    let own: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(pool)
            .await
            .map_err(|error| failed("read the person identity", error))?;
    let Some(own) = own.and_then(|key| PersonPublicKey::from_text(&key).ok()) else {
        return Ok(false);
    };
    let project_id: Option<Option<String>> =
        sqlx::query_scalar("SELECT project_id FROM chat_conversations WHERE id = ?")
            .bind(conversation_id)
            .fetch_optional(pool)
            .await
            .map_err(|error| failed("read the conversation's project", error))?;
    let Some(project_id) = project_id.flatten() else {
        return Ok(false);
    };
    let Some(parent) = project_parent(pool, &project_id).await? else {
        return Ok(false);
    };
    let now_ms = super::scoped::now_ms();
    let root = scope_root(ScopeKind::ChatConversation, conversation_id)?;
    let standing = private_standing(
        pool,
        &root,
        conversation_id,
        &own,
        &Foundings::default(),
        now_ms,
    )
    .await?;
    let Some(standing) = standing else {
        return Ok(false);
    };
    let members = active_members(pool, &parent.space, now_ms).await?;
    Ok(standing.partner_left(&members))
}

/// The people active in `space` at `now_ms`, its owner included.
async fn active_members(
    pool: &SqlitePool,
    space: &SpaceId,
    now_ms: i64,
) -> Result<HashSet<PersonPublicKey>, CollaborationError> {
    let members = members_of_space(pool, space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    Ok(members
        .into_iter()
        .filter(|member| member.status == MemberStatus::Active)
        .map(|member| member.person)
        .collect())
}

/// How the private conversation `conversation_id` rooted at `root` stands for `own`: held rows
/// of their own, or a restricted child space, with its people and the people still waiting to
/// be admitted. A waiting person the child already lists as a member stops waiting. `None` for
/// anything else, such as a channel every project member reads.
async fn private_standing(
    pool: &SqlitePool,
    root: &ScopeRoot,
    conversation_id: &str,
    own: &PersonPublicKey,
    foundings: &Foundings,
    now_ms: i64,
) -> Result<Option<Standing>, CollaborationError> {
    let found = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let mut people: Vec<(PersonPublicKey, bool)> = Vec::new();
    let mut former = Vec::new();
    let state = match found {
        None => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|error| failed("acquire a connection", error))?;
            if !root_held(&mut conn, root).await? {
                return Ok(None);
            }
            drop(conn);
            if foundings.waits(root)? {
                PrivateStateView::Pending
            } else {
                PrivateStateView::Held
            }
        }
        Some(found) => {
            let standing = super::scoped::space_standing(pool, &found.space).await?;
            if standing.child_membership != Some(SpaceMembership::Explicit) {
                return Ok(None);
            }
            let members = members_of_space(pool, &found.space, now_ms)
                .await
                .map_err(|error| CollaborationError::Failed(error.to_string()))?;
            people.extend(
                members
                    .iter()
                    .filter(|member| member.status == MemberStatus::Active && member.person != *own)
                    .map(|member| (member.person, true)),
            );
            if root.kind == ScopeKind::ChatConversation {
                former.extend(
                    members
                        .iter()
                        .filter(|member| {
                            member.status == MemberStatus::Removed && member.person != *own
                        })
                        .map(|member| member.person),
                );
            }
            match found.state {
                ScopeState::Pending => PrivateStateView::Pending,
                ScopeState::Active => PrivateStateView::Active,
            }
        }
    };
    let admitted: BTreeSet<PersonPublicKey> = people.iter().map(|(person, _)| *person).collect();
    for person in waiting_people(pool, conversation_id).await? {
        if admitted.contains(&person) {
            // The admission landed after the finish that placed it returned, so the person
            // stops waiting here; a later removal must not read as an unfinished setup.
            stop_waiting(pool, conversation_id, &person).await?;
        } else if person != *own {
            people.push((person, false));
        }
    }
    Ok(Some(Standing {
        state,
        people,
        former,
    }))
}

/// A direct conversation found for a pair of people.
struct FoundDirect {
    conversation_id: String,
    created_by_own: bool,
    standing: Standing,
}

/// The direct conversation of `project_id` between `own` and `other`: a private one created by
/// either of them whose people besides `own` are exactly `other`, the founded one first. Only
/// private roots are read, within the list bound.
async fn find_direct(
    pool: &SqlitePool,
    project_id: &str,
    own: &PersonPublicKey,
    other: &PersonPublicKey,
    foundings: &Foundings,
    now_ms: i64,
) -> Result<Option<FoundDirect>, CollaborationError> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT conversation.id FROM chat_conversations conversation
         WHERE conversation.project_id = ?
           AND conversation.conversation_kind = 'direct_message'
           AND conversation.archived_at IS NULL
           AND (EXISTS (SELECT 1 FROM sync_held_roots held
                        WHERE held.scope_kind = 'chat_conversation'
                          AND held.root_key = conversation.id)
                OR EXISTS (SELECT 1 FROM sync_scopes scope
                           WHERE scope.scope_kind = 'chat_conversation'
                             AND scope.root_key = conversation.id))
         ORDER BY conversation.created_at, conversation.id
         LIMIT ?",
    )
    .bind(project_id)
    .bind(MAX_LISTED_CONVERSATIONS)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the direct conversations", error))?;
    let own_id = own.contact_id();
    let other_id = other.contact_id();
    let mut best: Option<FoundDirect> = None;
    for id in ids {
        let created_by_own = ganbaru_sync_contracts::key_commits_to(&id, &own_id);
        if !created_by_own && !ganbaru_sync_contracts::key_commits_to(&id, &other_id) {
            continue;
        }
        let root = scope_root(ScopeKind::ChatConversation, &id)?;
        let Some(standing) = private_standing(pool, &root, &id, own, foundings, now_ms).await?
        else {
            continue;
        };
        if !matches!(standing.people.as_slice(), [(person, _)] if person == other) {
            continue;
        }
        let founded = standing.state == PrivateStateView::Active;
        let found = FoundDirect {
            conversation_id: id,
            created_by_own,
            standing,
        };
        if founded {
            return Ok(Some(found));
        }
        best.get_or_insert(found);
    }
    Ok(best)
}

/// The people waiting to be admitted to `conversation_id`, oldest first.
async fn waiting_people(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<Vec<PersonPublicKey>, CollaborationError> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT person_key FROM collaboration_private_admissions
         WHERE conversation_id = ? ORDER BY created_at_ms, person_key LIMIT ?",
    )
    .bind(conversation_id)
    .bind(MAX_WAITING_ADMISSIONS)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the people to admit", error))?;
    keys.iter().map(|key| parse_person_key(key)).collect()
}

/// Stops waiting to admit `person` to `conversation_id`.
async fn stop_waiting(
    pool: &SqlitePool,
    conversation_id: &str,
    person: &PersonPublicKey,
) -> Result<(), CollaborationError> {
    sqlx::query(
        "DELETE FROM collaboration_private_admissions WHERE conversation_id = ? AND person_key = ?",
    )
    .bind(conversation_id)
    .bind(person.to_text())
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|error| failed("forget a person to admit", error))
}

/// Whether this device holds `root` back.
async fn root_held(
    conn: &mut SqliteConnection,
    root: &ScopeRoot,
) -> Result<bool, CollaborationError> {
    Engine::vault()
        .root_held(conn, root)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the held roots: {error}")))
}

fn not_added(person: &PersonPublicKey, reason: NotAddedReason) -> NotAddedView {
    NotAddedView {
        person_key: person.to_text(),
        reason,
    }
}

fn not_private() -> CollaborationError {
    CollaborationError::Refused("the conversation is not private".to_string())
}

/// Whether `members` lists `person` as active.
fn is_active(members: &[Member], person: &PersonPublicKey) -> bool {
    members
        .iter()
        .any(|member| member.person == *person && member.status == MemberStatus::Active)
}

/// The root of a conversation: its channel when it has one, the conversation otherwise.
fn conversation_root(
    conversation_id: &str,
    channel_id: Option<&str>,
) -> Result<ScopeRoot, CollaborationError> {
    match channel_id {
        Some(channel_id) => scope_root(ScopeKind::ChatChannel, channel_id),
        None => scope_root(ScopeKind::ChatConversation, conversation_id),
    }
}

/// The scope root of `kind` at `key`.
fn scope_root(kind: ScopeKind, key: &str) -> Result<ScopeRoot, CollaborationError> {
    Ok(ScopeRoot {
        kind,
        key: RowKey::new(key.to_string())
            .map_err(|error| CollaborationError::InvalidRequest(error.to_string()))?,
    })
}

/// Parses picked person keys, at most one more than a private channel lists so the plan
/// reports the limit.
fn parse_keys(keys: &[String]) -> Result<Vec<PersonPublicKey>, CollaborationError> {
    if keys.len() > ganbaru_collaboration::MAX_PRIVATE_CHANNEL_MEMBERS + 1 {
        return Err(CollaborationError::InvalidRequest(
            "too many people are picked".to_string(),
        ));
    }
    keys.iter().map(|key| parse_person_key(key)).collect()
}

/// A Chat refusal as the collaboration error the interface reads.
fn chat_refusal(error: ChatError) -> CollaborationError {
    match error.code {
        ChatErrorCode::Validation => CollaborationError::InvalidRequest(error.message),
        ChatErrorCode::NotFound | ChatErrorCode::Conflict | ChatErrorCode::Permission => {
            CollaborationError::Refused(error.message)
        }
        _ => CollaborationError::Failed(error.message),
    }
}

fn failed(what: &str, error: sqlx::Error) -> CollaborationError {
    CollaborationError::Failed(format!("{what}: {error}"))
}

#[cfg(all(test, desktop))]
mod tests;
