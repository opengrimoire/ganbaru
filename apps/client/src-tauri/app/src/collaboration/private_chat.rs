//! Private channels and direct conversations of a shared project.
//!
//! Each is a restricted child space of the project's space, rooted at the channel row or, for a
//! direct conversation, at the conversation row. Only the people the child's own list names
//! receive its rows. The rows are inserted and held back from every seal in one transaction
//! (`Engine::hold_root`), so nothing reaches the project's space before the child is founded;
//! the bind that founds the child releases the hold. Founding stays with the owner of the
//! project's space on the device that anchors it, the same checks a share inside a shared
//! space takes, and the root ids commit to their creator, which the bind requires.
//!
//! A founding that fails leaves the rows held: they stay on this device and reach nobody. The
//! create or open command run again for the same channel name or person picks the held rows up
//! and founds them, and admits whoever is not admitted yet.
//!
//! Android lists private conversations; creating and opening found spaces and sign admissions,
//! so they run on a desktop.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use super::CollaborationError;
use super::scoped::{ShareBlock, SharedParent, parent_block, parse_person_key, shared_parent};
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
use ganbaru_sync_contracts::{RowKey, ScopeKind, ScopeRoot, SpaceId, SpaceMembership};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use tauri::{AppHandle, Runtime};

/// Most private conversations of one project a list returns.
const MAX_LISTED_CONVERSATIONS: i64 = 256;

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
    conversations: Vec<PrivateConversationView>,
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
    /// The people the conversation admits besides the reader, as person key text.
    people: Vec<String>,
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

/// A created private channel and the people whose admission did not go through.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateChannelCreated {
    channel: ChatChannelRead,
    /// Person key text of each person not admitted; creating the channel again with the same
    /// name admits them.
    not_added: Vec<String>,
}

/// An opened direct conversation and whether the other person is admitted to it yet.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectConversationOpened {
    conversation_id: String,
    /// Whether the other person is admitted; opening again retries a failed admission.
    admitted: bool,
}

/// The private conversations of a project, with whether this device can start one.
#[tauri::command]
pub async fn collaboration_private_conversations<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateConversationsRequest,
) -> Result<PrivateConversationsView, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    private_conversations(
        &pool,
        &request.project_id,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        super::scoped::now_ms(),
    )
    .await
}

/// Lists the private conversations of `project_id` that `own` reads: held rows of their own,
/// and the restricted child spaces of the project rooted at a channel or direct conversation.
pub(super) async fn private_conversations(
    pool: &SqlitePool,
    project_id: &str,
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<PrivateConversationsView, CollaborationError> {
    let parent = project_parent(pool, project_id).await?;
    let block = match &parent {
        None => None,
        Some(parent) => start_block(pool, parent, own, scopes, child_spaces, now_ms).await?,
    };
    let rows = sqlx::query(
        "SELECT conversation.id AS conversation_id, channel.id AS channel_id, channel.name
         FROM chat_conversations conversation
         LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
         WHERE conversation.project_id = ?
           AND conversation.conversation_kind IN ('channel', 'direct_message')
           AND conversation.archived_at IS NULL
         ORDER BY conversation.created_at, conversation.id
         LIMIT ?",
    )
    .bind(project_id)
    .bind(MAX_LISTED_CONVERSATIONS)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the project's conversations", error))?;
    let mut conversations = Vec::new();
    for row in rows {
        let conversation_id: String = row.get("conversation_id");
        let channel_id: Option<String> = row.get("channel_id");
        let name: Option<String> = row.get("name");
        let root = conversation_root(&conversation_id, channel_id.as_deref())?;
        let Some((state, people)) = private_standing(pool, &root, own, now_ms).await? else {
            continue;
        };
        conversations.push(PrivateConversationView {
            kind: if channel_id.is_some() {
                PrivateKindView::Channel
            } else {
                PrivateKindView::Direct
            },
            conversation_id,
            channel_id,
            name,
            state,
            people,
        });
    }
    Ok(PrivateConversationsView {
        project_shared: parent.is_some(),
        block,
        conversations,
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
    )
    .await;
    super::emit_changed(&app);
    created
}

/// Opens the direct conversation of a shared project with one person, creating it when none
/// exists. Either person may have created it; only the project's owner creates one.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_open_direct_conversation<R: Runtime>(
    app: AppHandle<R>,
    request: DirectConversationRequest,
) -> Result<DirectConversationOpened, CollaborationError> {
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
    )
    .await;
    super::emit_changed(&app);
    opened
}

/// The device key that signs the admissions into a child space this device anchors.
#[cfg(desktop)]
pub(super) struct DeviceSigner {
    pub(super) device: ganbaru_sync_contracts::DeviceKeyPair,
    /// The active vault, whose spaces the admissions go to.
    pub(super) vault_id: String,
}

#[cfg(desktop)]
impl DeviceSigner {
    /// The accepting device key of the active vault, the key its logs enroll.
    async fn of<R: Runtime>(app: &AppHandle<R>) -> Result<Self, CollaborationError> {
        let vault_id = crate::vault::active_vault_id(app)?;
        let (device, _) = crate::sync::accepting_device_keys(app, &vault_id).await?;
        Ok(Self { device, vault_id })
    }

    /// Signs the admission of `admission` into `space` under its charter `charter`.
    fn admit(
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
/// are inserted and held in one transaction, the child is founded, and each person admitted.
/// A held or founded private channel of `own` with the same name in the project is picked up
/// instead of refused as a taken name.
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
) -> Result<PrivateChannelCreated, CollaborationError> {
    let now_ms = super::scoped::now_ms();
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
    let local_id = own.contact_id();
    let name = normalized_channel_name(&request.name).map_err(chat_refusal)?;
    let channel_id = match own_channel_named(pool, &request.project_id, &name, own).await? {
        Some(channel_id) => channel_id,
        None => {
            let (name, topic) =
                new_channel_details(pool, &request.project_id, &name, &request.topic)
                    .await
                    .map_err(chat_refusal)?;
            let requested =
                ChatChannelId::new(ganbaru_chat::ids::new_id("channel").map_err(chat_refusal)?)
                    .map_err(CollaborationError::InvalidRequest)?;
            let rows = NewConversationRows::channel(&local_id, &request.project_id, &requested)
                .map_err(chat_refusal)?;
            insert_held(pool, &rows, Some((&name, &topic)), now_ms).await?;
            rows.channel_id().map_err(chat_refusal)?
        }
    };
    let root = scope_root(ScopeKind::ChatChannel, channel_id.as_str())?;
    let not_added = found_and_admit(
        pool,
        runtime,
        signer,
        root,
        &parent,
        &admissions,
        child_spaces,
    )
    .await?;
    let channel = read_channel(pool, &channel_id)
        .await
        .map_err(chat_refusal)?;
    Ok(PrivateChannelCreated {
        channel,
        not_added: not_added.iter().map(PersonPublicKey::to_text).collect(),
    })
}

/// The open of a direct conversation: the conversation either person created is returned
/// when it exists and is founded, and otherwise `own` creates or resumes their own, founded
/// as a child space that admits `other`.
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
) -> Result<DirectConversationOpened, CollaborationError> {
    let now_ms = super::scoped::now_ms();
    crate::chat::channels::validate_project_id(project_id).map_err(chat_refusal)?;
    let own_id = own.contact_id();
    let other_id = other.contact_id();
    let mine = NewConversationRows::direct(&own_id, project_id, &other_id).map_err(chat_refusal)?;
    let theirs =
        NewConversationRows::direct(&other_id, project_id, &own_id).map_err(chat_refusal)?;
    for rows in [&theirs, &mine] {
        if !conversation_exists(pool, &rows.conversation_id).await? {
            continue;
        }
        let root = scope_root(ScopeKind::ChatConversation, &rows.conversation_id)?;
        if let Some((PrivateStateView::Active | PrivateStateView::Pending, people)) =
            private_standing(pool, &root, own, now_ms).await?
        {
            return Ok(DirectConversationOpened {
                conversation_id: rows.conversation_id.clone(),
                admitted: people.contains(&other.to_text()),
            });
        }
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
    let admissions = plan(
        PrivateConversationKind::Direct,
        own,
        std::slice::from_ref(other),
        pool,
        &parent,
        now_ms,
    )
    .await?;
    if !conversation_exists(pool, &mine.conversation_id).await? {
        crate::chat::channels::require_active_project(pool, project_id)
            .await
            .map_err(chat_refusal)?;
        insert_held(pool, &mine, None, now_ms).await?;
    }
    let root = scope_root(ScopeKind::ChatConversation, &mine.conversation_id)?;
    let not_added = found_and_admit(
        pool,
        runtime,
        signer,
        root,
        &parent,
        &admissions,
        child_spaces,
    )
    .await?;
    Ok(DirectConversationOpened {
        conversation_id: mine.conversation_id,
        admitted: not_added.is_empty(),
    })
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
    if let Some(block) = parent_block(pool, &parent, own, child_spaces, now_ms).await? {
        return Err(block.refusal());
    }
    Ok(parent)
}

/// Why `own` cannot start a private conversation in the project's space `parent`.
async fn start_block(
    pool: &SqlitePool,
    parent: &SharedParent,
    own: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<Option<ShareBlock>, CollaborationError> {
    if !scopes.allows(ScopeKind::ChatChannel) && !scopes.allows(ScopeKind::ChatConversation) {
        return Ok(Some(ShareBlock::NotShareable));
    }
    if cfg!(mobile) {
        return Ok(Some(ShareBlock::DesktopOnly));
    }
    parent_block(pool, parent, own, child_spaces, now_ms).await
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

/// Inserts `rows` and holds their root back from every seal, in one transaction.
async fn insert_held(
    pool: &SqlitePool,
    rows: &NewConversationRows,
    details: Option<(&str, &str)>,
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
    Engine::vault()
        .hold_root(&mut *transaction, &root, u64::try_from(now_ms).unwrap_or(0))
        .await
        .map_err(|error| CollaborationError::Failed(format!("hold the private rows: {error}")))?;
    transaction
        .commit()
        .await
        .map_err(|error| failed("commit the private rows", error))
}

/// Founds `root` as a restricted child of `parent` when it is still held, then admits each of
/// `admissions` not admitted yet. Returns the people whose admission the anchor did not take.
#[cfg(desktop)]
async fn found_and_admit(
    pool: &SqlitePool,
    runtime: &ganbaru_sync_replica::service::SyncRuntime,
    signer: &DeviceSigner,
    root: ScopeRoot,
    parent: &SharedParent,
    admissions: &[PrivateAdmission],
    child_spaces: ChildSpaces,
) -> Result<Vec<PersonPublicKey>, CollaborationError> {
    let found = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let (space, charter) = match found {
        Some(found) if found.state == ScopeState::Pending => {
            return Err(CollaborationError::Refused(
                "the private conversation is still being founded".to_string(),
            ));
        }
        Some(found) => {
            let vault_id = signer.vault_id.as_str();
            let (_, charter) =
                super::scoped::space_authorization(pool, vault_id, found.space).await?;
            (found.space, charter.hash())
        }
        None => {
            let charter = super::scoped::found_child(
                pool,
                runtime,
                root,
                parent,
                SpaceMembership::Explicit,
                child_spaces,
            )
            .await?;
            (charter.charter.space, charter.hash())
        }
    };
    let now_ms = super::scoped::now_ms();
    let members = members_of_space(pool, &space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let mut not_added = Vec::new();
    for admission in admissions {
        if is_active(&members, &admission.person) {
            continue;
        }
        let proposal = signer.admit(space, charter, admission, now_ms)?;
        let placed = super::scoped::place_proposal(
            runtime,
            space,
            ganbaru_sync_replica::service::SpaceProposal::Signed(proposal),
            "admit a person to the private conversation",
            super::scoped::PASS_ANSWER_TIMEOUT,
        )
        .await;
        if let Err(error) = placed {
            eprintln!("collaboration: private conversation admission: {error:?}");
            not_added.push(admission.person);
        }
    }
    Ok(not_added)
}

/// How the private conversation rooted at `root` stands for `own`: held rows of their own,
/// or a restricted child space with the people it admits besides `own`. `None` for anything
/// else, such as a channel every project member reads.
async fn private_standing(
    pool: &SqlitePool,
    root: &ScopeRoot,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<Option<(PrivateStateView, Vec<String>)>, CollaborationError> {
    let found = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let Some(found) = found else {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| failed("acquire a connection", error))?;
        let held = Engine::vault()
            .root_held(&mut conn, root)
            .await
            .map_err(|error| CollaborationError::Failed(format!("read the held roots: {error}")))?;
        return Ok(held.then(|| (PrivateStateView::Held, Vec::new())));
    };
    let standing = super::scoped::space_standing(pool, &found.space).await?;
    if standing.child_membership != Some(SpaceMembership::Explicit) {
        return Ok(None);
    }
    let state = match found.state {
        ScopeState::Pending => PrivateStateView::Pending,
        ScopeState::Active => PrivateStateView::Active,
    };
    let members = members_of_space(pool, &found.space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let people = members
        .iter()
        .filter(|member| member.status == MemberStatus::Active && member.person != *own)
        .map(|member| member.person.to_text())
        .collect();
    Ok(Some((state, people)))
}

/// The channel named `name` in the project whose id commits to `own` and that is private,
/// held or a restricted child, so a create with that name resumes it.
async fn own_channel_named(
    pool: &SqlitePool,
    project_id: &str,
    name: &str,
    own: &PersonPublicKey,
) -> Result<Option<ChatChannelId>, CollaborationError> {
    let id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM chat_channels WHERE project_id = ? AND name = ? COLLATE NOCASE",
    )
    .bind(project_id)
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|error| failed("read the channel names", error))?;
    let local_id = own.contact_id();
    let Some(id) = id.filter(|id| ganbaru_sync_contracts::key_commits_to(id, &local_id)) else {
        return Ok(None);
    };
    let root = scope_root(ScopeKind::ChatChannel, &id)?;
    if private_standing(pool, &root, own, super::scoped::now_ms())
        .await?
        .is_none()
    {
        return Ok(None);
    }
    ChatChannelId::new(id)
        .map(Some)
        .map_err(CollaborationError::InvalidRequest)
}

/// Whether a conversation row `id` exists.
async fn conversation_exists(pool: &SqlitePool, id: &str) -> Result<bool, CollaborationError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM chat_conversations WHERE id = ?)")
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|error| failed("read the conversation", error))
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
