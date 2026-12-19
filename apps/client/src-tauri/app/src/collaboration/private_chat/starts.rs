//! Private conversations started through one of the person's desktops.
//!
//! Founding a private conversation signs its charter with the person key and makes the founding
//! device the child space's anchor, which sequences admissions and serves the members. A phone
//! serves nobody while it is in the background, and a sync server holds no person key, so only a
//! desktop founds. A device without that standing records a start instead: a `start` row of the
//! personal `collaboration_records` table, which only the person's own devices replicate,
//! naming the request and the desktop that acts on it first. The phone writes no conversation
//! rows, so nothing of the conversation exists before its founding.
//!
//! A desktop claims the start with a compare-and-set of its state, runs the same founding a
//! create on that desktop runs, and records the outcome: founded with the conversation id, or
//! failed with the reason. Another live desktop claims a start whose named desktop stayed silent,
//! or whose claim lapsed. A desktop without the person key passes the start on to the others at
//! once, and the start fails for lack of the key only once every live desktop passed it. The
//! conversation's ids derive from the start id, so a second founding
//! of the same start names a root the project's log already bound and is refused there. A
//! discard that lands before the claim stops the founding; a founding that placed its bind
//! before it saw the discard records its conversation over the discard.
//!
//! The founded conversation reaches the requesting device through the project's space like any
//! other, and the start stays listed as created until it arrives, with Retry to sync again and
//! Dismiss. A failed start offers Retry, which records a new start, and Discard. Every device
//! prunes a start once its conversation reached the requesting device, and a failed or
//! discarded one after a retention.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use super::{
    DirectConversationRequest, Foundings, PrivateChannelRequest, PrivateConversationRequest,
    PrivateKindView, PrivatePersonView, chat_refusal, find_direct, parse_keys, plan,
    refuse_blocked, startable_parent,
};
use crate::chat::channels::{new_channel_details, normalized_channel_name, validate_project_id};
use crate::collaboration::CollaborationError;
use crate::collaboration::scoped::{ShareBlock, parse_person_key};
use ganbaru_collaboration::{
    ChildSpaces, CollaborationRecords, PeopleSources, PrivateConversationKind, PrivateStart,
    PrivateStartId, PrivateStartRequest, PrivateStartState, ShareableScopes, StartCandidate,
    StartFailure, choose_start_actor, start_row,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{DeviceKind, ScopeKind, SpaceId};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

/// Which device founds a private conversation started here.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartRoute {
    /// This desktop founds it.
    Here,
    /// One of the person's enrolled desktops founds it through a start.
    EnrolledDesktop,
}

/// A start of this person whose conversation has not reached this device.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrivateStartView {
    start_id: String,
    kind: PrivateKindView,
    /// The channel name, `None` for a direct conversation.
    name: Option<String>,
    /// The people it admits besides the reader.
    people: Vec<PrivatePersonView>,
    /// Whether a desktop founded it and the conversation is on its way to this device.
    founded: bool,
    /// Why a desktop did not found it, `None` while it is starting or once founded.
    failure: Option<StartFailureView>,
}

/// Why a start failed, as the interface names it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartFailureView {
    KeyUnavailable,
    NotPermitted,
    NotShared,
    Invalid,
    Failed,
}

impl From<StartFailure> for StartFailureView {
    fn from(failure: StartFailure) -> Self {
        match failure {
            StartFailure::KeyUnavailable => Self::KeyUnavailable,
            StartFailure::NotPermitted => Self::NotPermitted,
            StartFailure::NotShared => Self::NotShared,
            StartFailure::Invalid => Self::Invalid,
            StartFailure::Failed => Self::Failed,
        }
    }
}

/// What a start request answered.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartAnswer {
    /// The direct conversation already reached this device.
    Opened {
        #[serde(rename = "conversationId")]
        conversation_id: String,
    },
    /// A start waits for the acting desktop.
    Starting {
        #[serde(rename = "startId")]
        start_id: String,
    },
}

/// A request naming one start of a project.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateStartRef {
    pub(super) project_id: String,
    pub(super) start_id: String,
}

/// What a start request reads: the vault, the person, this device, and the personal log that
/// names the desktops able to act.
pub(super) struct Starter<'a> {
    pub(super) pool: &'a SqlitePool,
    pub(super) own: &'a PersonPublicKey,
    /// This device's id, recorded as the requesting device.
    pub(super) device_id: &'a str,
    pub(super) foundings: &'a Foundings,
    /// The personal space's authorization state, `None` before the space is initialized.
    pub(super) authorization: Option<&'a AuthorizationView>,
    pub(super) scopes: &'a ShareableScopes,
    pub(super) child_spaces: ChildSpaces,
    pub(super) now_ms: i64,
}

/// Asks one of the person's desktops to open the direct conversation of a shared project with
/// one person. A direct conversation that already reached this device opens instead.
#[tauri::command]
pub async fn collaboration_start_direct_conversation<R: Runtime>(
    app: AppHandle<R>,
    request: DirectConversationRequest,
) -> Result<StartAnswer, CollaborationError> {
    let other = parse_person_key(&request.person_key)?;
    let context = StartContext::of(&app).await?;
    let answer = start_direct(&context.starter(), &request.project_id, &other).await;
    after_start(&app);
    answer
}

/// Asks one of the person's desktops to create a private channel with its first members.
#[tauri::command]
pub async fn collaboration_start_private_channel<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateChannelRequest,
) -> Result<StartAnswer, CollaborationError> {
    let context = StartContext::of(&app).await?;
    let answer = start_channel(&context.starter(), &request).await;
    after_start(&app);
    answer
}

/// Records a new start for the request of a failed one and discards the failed one. A founded
/// start whose conversation has not arrived stays as it is while sync runs again.
#[tauri::command]
pub async fn collaboration_retry_private_start<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateStartRef,
) -> Result<StartAnswer, CollaborationError> {
    let context = StartContext::of(&app).await?;
    let answer = retry_start(&context.starter(), &request).await;
    after_start(&app);
    answer
}

/// Discards a start that is waiting or failed, or dismisses a founded one whose conversation has
/// not arrived, which keeps the conversation.
#[tauri::command]
pub async fn collaboration_discard_private_start<R: Runtime>(
    app: AppHandle<R>,
    request: PrivateStartRef,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let discarded = discard_start(&pool, &request).await;
    after_start(&app);
    discarded
}

/// The reads one start command shares, owned for the command's lifetime.
struct StartContext {
    pool: SqlitePool,
    own: PersonPublicKey,
    device_id: String,
    foundings: Foundings,
    authorization: Option<AuthorizationView>,
    scopes: ShareableScopes,
}

impl StartContext {
    async fn of<R: Runtime>(app: &AppHandle<R>) -> Result<Self, CollaborationError> {
        let pool = crate::contacts::contacts_pool(app).await?;
        let (own, _) = crate::collaboration::scoped::own_person(app, &pool).await?;
        let vault_id = crate::vault::active_vault_id(app)?;
        let authorization = crate::sync::personal_authorization(&pool, &vault_id).await?;
        Ok(Self {
            own,
            device_id: crate::vault::ensure_device_id(app)?,
            foundings: Foundings::of(app, &vault_id),
            authorization,
            scopes: ShareableScopes::released(),
            pool,
        })
    }

    fn starter(&self) -> Starter<'_> {
        Starter {
            pool: &self.pool,
            own: &self.own,
            device_id: &self.device_id,
            foundings: &self.foundings,
            authorization: self.authorization.as_ref(),
            scopes: &self.scopes,
            child_spaces: ChildSpaces::released(),
            now_ms: crate::collaboration::scoped::now_ms(),
        }
    }
}

/// Sends a changed start toward the acting desktop and refreshes the lists. A desktop that acts
/// on its own starts runs its collaboration pass now.
fn after_start<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Manager;
    app.state::<crate::sync::SyncRuntime>().sync_now();
    #[cfg(desktop)]
    app.state::<crate::collaboration::CollaborationPass>()
        .wake();
    crate::collaboration::emit_changed(app);
}

/// Which device founds a private conversation started from this device, `None` when no desktop
/// of the person can.
pub(super) async fn start_route<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Option<StartRoute> {
    if cfg!(desktop) {
        return Some(StartRoute::Here);
    }
    let authorization = match crate::vault::active_vault_id(app) {
        Ok(vault_id) => crate::sync::personal_authorization(pool, &vault_id).await,
        Err(error) => Err(error),
    };
    let records = crate::contacts::collaboration::load(pool).await;
    match (authorization, records) {
        (Ok(authorization), Ok(records)) => start_actor(authorization.as_ref(), &records)
            .is_some()
            .then_some(StartRoute::EnrolledDesktop),
        (Err(error), _) | (_, Err(error)) => {
            eprintln!("collaboration: read the desktops that start private conversations: {error}");
            None
        }
    }
}

/// The start of a direct conversation with `other`: the conversation itself when it already
/// reached this device, the start that already waits for it, or a new start once every check a
/// desktop runs before founding passes here.
pub(super) async fn start_direct(
    starter: &Starter<'_>,
    project_id: &str,
    other: &PersonPublicKey,
) -> Result<StartAnswer, CollaborationError> {
    validate_project_id(project_id).map_err(chat_refusal)?;
    refuse_blocked(starter.pool, std::slice::from_ref(other)).await?;
    if let Some(found) = find_direct(
        starter.pool,
        project_id,
        starter.own,
        other,
        starter.foundings,
        starter.now_ms,
    )
    .await?
    {
        return Ok(StartAnswer::Opened {
            conversation_id: found.conversation_id,
        });
    }
    let records = load_records(starter.pool).await?;
    let here = conversations_here(starter.pool, project_id).await?;
    if let Some(start) = records.starts.values().find(|start| {
        start.project_id == project_id
            && !matches!(start.state, PrivateStartState::Failed(_))
            && starting(start, starter.own, &here)
            && matches!(&start.request, PrivateStartRequest::Direct { person } if person == other)
    }) {
        return Ok(StartAnswer::Starting {
            start_id: start.id.to_hex(),
        });
    }
    let parent = startable_parent(
        starter.pool,
        project_id,
        starter.own,
        ScopeKind::ChatConversation,
        starter.scopes,
        starter.child_spaces,
        starter.now_ms,
    )
    .await?;
    plan(
        PrivateConversationKind::Direct,
        starter.own,
        std::slice::from_ref(other),
        starter.pool,
        &parent,
        starter.now_ms,
    )
    .await?;
    record_start(
        starter,
        &records,
        project_id,
        PrivateStartRequest::Direct { person: *other },
    )
    .await
}

/// The start of a private channel, recorded once every check a desktop runs before founding
/// passes here.
pub(super) async fn start_channel(
    starter: &Starter<'_>,
    request: &PrivateChannelRequest,
) -> Result<StartAnswer, CollaborationError> {
    let picks = parse_keys(&request.member_keys)?;
    refuse_blocked(starter.pool, &picks).await?;
    let parent = startable_parent(
        starter.pool,
        &request.project_id,
        starter.own,
        ScopeKind::ChatChannel,
        starter.scopes,
        starter.child_spaces,
        starter.now_ms,
    )
    .await?;
    plan(
        PrivateConversationKind::Channel,
        starter.own,
        &picks,
        starter.pool,
        &parent,
        starter.now_ms,
    )
    .await?;
    let name = normalized_channel_name(&request.name).map_err(chat_refusal)?;
    let (name, topic) =
        new_channel_details(starter.pool, &request.project_id, &name, &request.topic)
            .await
            .map_err(chat_refusal)?;
    let members: Vec<PersonPublicKey> = picks
        .into_iter()
        .filter(|person| person != starter.own)
        .collect();
    if members.len() > ganbaru_collaboration::MAX_START_MEMBERS {
        return Err(CollaborationError::InvalidRequest(format!(
            "a private channel started here lists at most {} people",
            ganbaru_collaboration::MAX_START_MEMBERS
        )));
    }
    let records = load_records(starter.pool).await?;
    record_start(
        starter,
        &records,
        &request.project_id,
        PrivateStartRequest::Channel {
            name,
            topic,
            members,
        },
    )
    .await
}

/// A new start for the request of the failed start `request` names, after which the failed one
/// is discarded. A direct conversation that reached this device meanwhile opens instead. A
/// founded start answers as starting, since only another sync brings its conversation.
pub(super) async fn retry_start(
    starter: &Starter<'_>,
    request: &PrivateStartRef,
) -> Result<StartAnswer, CollaborationError> {
    let records = load_records(starter.pool).await?;
    let mut failed = named_start(&records, request)?;
    if matches!(failed.state, PrivateStartState::Founded { .. }) {
        return Ok(StartAnswer::Starting {
            start_id: failed.id.to_hex(),
        });
    }
    if !matches!(failed.state, PrivateStartState::Failed(_)) {
        return Err(CollaborationError::Refused(
            "only a start that failed can be retried".to_string(),
        ));
    }
    let answer = match &failed.request {
        PrivateStartRequest::Direct { person } => {
            start_direct(starter, &failed.project_id, person).await?
        }
        PrivateStartRequest::Channel {
            name,
            topic,
            members,
        } => {
            let channel = PrivateChannelRequest {
                project_id: failed.project_id.clone(),
                name: name.clone(),
                topic: topic.clone(),
                member_keys: members.iter().map(PersonPublicKey::to_text).collect(),
            };
            start_channel(starter, &channel).await?
        }
    };
    let before = failed.state.clone();
    failed.discard().map_err(not_pending)?;
    move_start(starter.pool, &before, &failed).await?;
    Ok(answer)
}

/// Discards the pending or failed start `request` names, or drops the row of a founded one, which
/// keeps its conversation.
pub(super) async fn discard_start(
    pool: &SqlitePool,
    request: &PrivateStartRef,
) -> Result<(), CollaborationError> {
    let records = load_records(pool).await?;
    let mut start = named_start(&records, request)?;
    if matches!(start.state, PrivateStartState::Founded { .. }) {
        return delete_start(pool, &start).await;
    }
    let before = start.state.clone();
    start.discard().map_err(not_pending)?;
    if move_start(pool, &before, &start).await? {
        Ok(())
    } else {
        Err(CollaborationError::Refused(
            "the start changed meanwhile, so read it again".to_string(),
        ))
    }
}

/// Records a waiting start of `request` that names the desktop acting on it first.
async fn record_start(
    starter: &Starter<'_>,
    records: &CollaborationRecords,
    project_id: &str,
    request: PrivateStartRequest,
) -> Result<StartAnswer, CollaborationError> {
    let actor = start_actor(starter.authorization, records)
        .ok_or_else(|| ShareBlock::NoEnrolledDesktop.refusal())?;
    let start = PrivateStart::new(
        starter.device_id,
        &actor,
        project_id,
        request,
        starter.now_ms,
    )
    .map_err(|error| CollaborationError::InvalidRequest(error.to_string()))?;
    insert_start(starter.pool, &start).await?;
    Ok(StartAnswer::Starting {
        start_id: start.id.to_hex(),
    })
}

/// The desktop a new start names: the personal log's live desktops, skipping each one that
/// reported lacking the person key, by passing a start or failing one, while that report stands.
pub(super) fn start_actor(
    authorization: Option<&AuthorizationView>,
    records: &CollaborationRecords,
) -> Option<String> {
    let view = authorization?;
    let refused: Vec<&str> = records
        .starts
        .values()
        .flat_map(|start| {
            let failed = (start.state == PrivateStartState::Failed(StartFailure::KeyUnavailable))
                .then_some(start.actor.as_str());
            failed
                .into_iter()
                .chain(start.state.passed_by().iter().map(String::as_str))
        })
        .collect();
    let candidates = start_candidates(view);
    choose_start_actor(&view.anchor_device_id, &candidates, &refused).map(str::to_string)
}

/// The devices of the personal log as the choice of an acting desktop reads them.
fn start_candidates(view: &AuthorizationView) -> Vec<StartCandidate> {
    view.devices
        .iter()
        .map(|device| StartCandidate {
            device_id: device.device_id.clone(),
            desktop: device.kind == DeviceKind::Desktop,
            enrolled_revision: device.enrolled_revision,
            live: device.removed_revision.is_none() && !device.held,
        })
        .collect()
}

/// The live desktops of the personal log, or only `device_id` when there is no personal log.
pub(super) fn live_desktops(
    authorization: Option<&AuthorizationView>,
    device_id: &str,
) -> Vec<String> {
    match authorization {
        Some(view) => start_candidates(view)
            .into_iter()
            .filter(|candidate| candidate.desktop && candidate.live)
            .map(|candidate| candidate.device_id)
            .collect(),
        None => vec![device_id.to_string()],
    }
}

/// The starts of `project_id` to list, oldest first: pending, failed, or founded, while the
/// conversation has not reached this device.
pub(super) async fn listed_starts(
    pool: &SqlitePool,
    project_id: &str,
    own: &PersonPublicKey,
    people: &PeopleSources,
    space: Option<SpaceId>,
) -> Result<Vec<PrivateStartView>, CollaborationError> {
    let records = load_records(pool).await?;
    let here = conversations_here(pool, project_id).await?;
    let mut starts: Vec<&PrivateStart> = records
        .starts
        .values()
        .filter(|start| start.project_id == project_id && starting(start, own, &here))
        .collect();
    starts.sort_by_key(|start| (start.created_at_ms, *start.id.as_bytes()));
    let person = |person: &PersonPublicKey| PrivatePersonView {
        person_key: person.to_text(),
        name: people.resolve_in(space, person).name,
        admitted: false,
    };
    Ok(starts
        .into_iter()
        .map(|start| {
            let (kind, name, people) = match &start.request {
                PrivateStartRequest::Direct { person: other } => {
                    (PrivateKindView::Direct, None, vec![person(other)])
                }
                PrivateStartRequest::Channel { name, members, .. } => (
                    PrivateKindView::Channel,
                    Some(name.clone()),
                    members.iter().map(person).collect(),
                ),
            };
            PrivateStartView {
                start_id: start.id.to_hex(),
                kind,
                name,
                people,
                founded: matches!(start.state, PrivateStartState::Founded { .. }),
                failure: match start.state {
                    PrivateStartState::Failed(failure) => Some(failure.into()),
                    _ => None,
                },
            }
        })
        .collect())
}

/// Whether `start` still shows: pending, failed, or founded, while neither the conversation it
/// records nor the one its ids derive does is on this device. A discarded start never shows.
fn starting(start: &PrivateStart, own: &PersonPublicKey, here: &[String]) -> bool {
    if start.state == PrivateStartState::Discarded {
        return false;
    }
    !start_conversations(start, own)
        .iter()
        .any(|conversation_id| here.contains(conversation_id))
}

/// The conversations `start` may have founded: the one whose ids derive from the start, and the
/// one its founded state records when that differs, as for a direct conversation that already
/// existed.
pub(super) fn start_conversations(start: &PrivateStart, own: &PersonPublicKey) -> Vec<String> {
    let mut conversations = Vec::with_capacity(2);
    match start_rows(start, own) {
        Ok(rows) => conversations.push(rows.conversation_id),
        Err(error) => eprintln!("collaboration: derive a start's conversation id: {error:?}"),
    }
    if let PrivateStartState::Founded { conversation_id } = &start.state
        && !conversations.contains(conversation_id)
    {
        conversations.push(conversation_id.clone());
    }
    conversations
}

/// The rows `start` founds, with ids derived from its id.
pub(super) fn start_rows(
    start: &PrivateStart,
    own: &PersonPublicKey,
) -> Result<crate::chat::channels::NewConversationRows, CollaborationError> {
    crate::chat::channels::NewConversationRows::for_start(
        &own.contact_id(),
        &start.project_id,
        &start.id.to_hex(),
        matches!(start.request, PrivateStartRequest::Channel { .. }),
    )
    .map_err(chat_refusal)
}

/// Prunes the starts every device of the person may drop, see [`PrivateStart::prunable`]. A
/// founded start counts as arrived on this device when it requested it and holds the
/// conversation. Without the personal log every requesting device counts as live. Returns
/// whether a start was pruned.
pub(super) async fn prune_starts(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    device_id: &str,
    authorization: Option<&AuthorizationView>,
    now_ms: i64,
) -> Result<bool, CollaborationError> {
    let records = load_records(pool).await?;
    let mut pruned = false;
    for start in records.starts.values() {
        let requester_live = authorization.is_none_or(|view| {
            view.devices.iter().any(|device| {
                device.device_id == start.requested_by && device.removed_revision.is_none()
            })
        });
        let arrived = start.requested_by == device_id
            && matches!(start.state, PrivateStartState::Founded { .. })
            && {
                let here = conversations_here(pool, &start.project_id).await?;
                start_conversations(start, own)
                    .iter()
                    .any(|conversation_id| here.contains(conversation_id))
            };
        if start.prunable(now_ms, arrived, requester_live) {
            delete_start(pool, start).await?;
            pruned = true;
        }
    }
    Ok(pruned)
}

/// Prunes the starts of the active vault, see [`prune_starts`]. A device that cannot read its
/// records yet prunes nothing.
pub(super) async fn prune_active_starts<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    own: &PersonPublicKey,
) -> Result<bool, CollaborationError> {
    let device_id = crate::vault::ensure_device_id(app)?;
    let vault_id = crate::vault::active_vault_id(app)?;
    let authorization = crate::sync::personal_authorization(pool, &vault_id).await?;
    prune_starts(
        pool,
        own,
        &device_id,
        authorization.as_ref(),
        crate::collaboration::scoped::now_ms(),
    )
    .await
}

/// The private conversation ids of `project_id` this device holds, archived ones included.
async fn conversations_here(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Vec<String>, CollaborationError> {
    sqlx::query_scalar(
        "SELECT id FROM chat_conversations
         WHERE project_id = ? AND conversation_kind IN ('channel', 'direct_message')",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        CollaborationError::Failed(format!("read the project's conversations: {error}"))
    })
}

/// The start `request` names, refused when it belongs to another project or does not exist.
fn named_start(
    records: &CollaborationRecords,
    request: &PrivateStartRef,
) -> Result<PrivateStart, CollaborationError> {
    let id = PrivateStartId::from_hex(&request.start_id).ok_or_else(|| {
        CollaborationError::InvalidRequest("the start id is malformed".to_string())
    })?;
    records
        .starts
        .get(&id)
        .filter(|start| start.project_id == request.project_id)
        .cloned()
        .ok_or_else(|| CollaborationError::Refused("the project has no such start".to_string()))
}

fn not_pending(_: ganbaru_collaboration::CollaborationError) -> CollaborationError {
    CollaborationError::Refused("the start was already founded or discarded".to_string())
}

async fn load_records(pool: &SqlitePool) -> Result<CollaborationRecords, CollaborationError> {
    crate::contacts::collaboration::load(pool)
        .await
        .map_err(CollaborationError::Failed)
}

/// Inserts the new start `start`.
pub(super) async fn insert_start(
    pool: &SqlitePool,
    start: &PrivateStart,
) -> Result<(), CollaborationError> {
    let mut records = CollaborationRecords::default();
    records.starts.insert(start.id, start.clone());
    crate::contacts::collaboration::save(pool, &records)
        .await
        .map(|_| ())
        .map_err(CollaborationError::Failed)
}

/// Moves the stored start to the state of `start` when the stored state is still `before`, or
/// when the new state outranks the stored one. Returns whether it moved. Only an existing row
/// moves, so a pruned start is never written again.
pub(super) async fn move_start(
    pool: &SqlitePool,
    before: &PrivateStartState,
    start: &PrivateStart,
) -> Result<bool, CollaborationError> {
    let row = start_row(start);
    let mut previous = start.clone();
    previous.state = before.clone();
    let expected = start_row(&previous).state;
    let moved = sqlx::query(
        "UPDATE collaboration_records SET state = ?
         WHERE key = ? AND kind = 'start'
           AND (state = ? OR substr(state, 1, 2) < substr(?, 1, 2))",
    )
    .bind(&row.state)
    .bind(&row.key)
    .bind(&expected)
    .bind(&row.state)
    .execute(pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("move a start: {error}")))?;
    Ok(moved.rows_affected() > 0)
}

/// Deletes the row of `start`, which every device of the person then drops.
async fn delete_start(pool: &SqlitePool, start: &PrivateStart) -> Result<(), CollaborationError> {
    sqlx::query("DELETE FROM collaboration_records WHERE key = ? AND kind = 'start'")
        .bind(start_row(start).key)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|error| CollaborationError::Failed(format!("prune a start: {error}")))
}

/// Prunes the finished starts, then acts on every pending start due on this desktop: claims it,
/// founds the conversation, and records the outcome. Returns whether a start moved.
#[cfg(desktop)]
pub(in crate::collaboration) async fn act_on_starts<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<bool, CollaborationError> {
    use tauri::Manager;
    let pool = crate::contacts::contacts_pool(app).await?;
    let identity = crate::contacts::identity::load_identity(app, &pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))?;
    let pruned = prune_active_starts(app, &pool, &identity.public_key).await?;
    let records = load_records(&pool).await?;
    if records.starts.is_empty() {
        return Ok(pruned);
    }
    let device_id = crate::vault::ensure_device_id(app)?;
    let vault_id = crate::vault::active_vault_id(app)?;
    let authorization = crate::sync::personal_authorization(&pool, &vault_id).await?;
    let desktops = live_desktops(authorization.as_ref(), &device_id);
    let signer = super::DeviceSigner::of(app).await?;
    let runtime = app.state::<ganbaru_sync_replica::service::SyncRuntime>();
    let acted = act_on_starts_with(
        &Actor {
            pool: &pool,
            runtime: runtime.inner(),
            signer: &signer,
            own: &identity.public_key,
            device_id: &device_id,
            holds_person_key: identity.key.is_some(),
            live_desktops: &desktops,
            scopes: &ShareableScopes::released(),
            child_spaces: ChildSpaces::released(),
        },
        &records,
        crate::collaboration::scoped::now_ms(),
    )
    .await?;
    Ok(pruned || acted)
}

/// What the acting desktop founds with.
#[cfg(desktop)]
pub(super) struct Actor<'a> {
    pub(super) pool: &'a SqlitePool,
    pub(super) runtime: &'a ganbaru_sync_replica::service::SyncRuntime,
    pub(super) signer: &'a super::DeviceSigner,
    pub(super) own: &'a PersonPublicKey,
    pub(super) device_id: &'a str,
    /// Whether this desktop holds the person key a founding signs with.
    pub(super) holds_person_key: bool,
    /// The live desktops of the personal log, which a start passes through before it fails for
    /// lack of the person key.
    pub(super) live_desktops: &'a [String],
    pub(super) scopes: &'a ShareableScopes,
    pub(super) child_spaces: ChildSpaces,
}

/// [`act_on_starts`] against explicit records, founding inputs, and clock. A start whose
/// founding this device already knows was placed, by any desktop, is recorded as founded first,
/// so no desktop founds it again.
#[cfg(desktop)]
pub(super) async fn act_on_starts_with(
    actor: &Actor<'_>,
    records: &CollaborationRecords,
    now_ms: i64,
) -> Result<bool, CollaborationError> {
    let mut changed = false;
    for start in records.starts.values() {
        if matches!(start.state, PrivateStartState::Founded { .. }) {
            continue;
        }
        if let Some(conversation_id) = placed_founding(actor.pool, start, actor.own).await? {
            changed |= record_founded(actor.pool, start, &start.state, &conversation_id).await?;
            continue;
        }
        if start.state.pending() && start.due_for(actor.device_id, now_ms) {
            changed |= act_on_start(actor, start, now_ms).await?;
        }
    }
    Ok(changed)
}

/// Claims the due start `start`, founds its conversation, and records the outcome. A desktop
/// without the person key claims nothing: it passes a waiting or passed start on to the other
/// live desktops, which fails it only once every one of them passed it, and leaves a lapsed
/// claim to a desktop that can found.
#[cfg(desktop)]
async fn act_on_start(
    actor: &Actor<'_>,
    start: &PrivateStart,
    now_ms: i64,
) -> Result<bool, CollaborationError> {
    if !actor.holds_person_key {
        if matches!(start.state, PrivateStartState::Claimed { .. }) {
            return Ok(false);
        }
        let desktops: Vec<&str> = actor.live_desktops.iter().map(String::as_str).collect();
        let mut passed = start.clone();
        passed
            .pass(actor.device_id, &desktops)
            .map_err(not_pending)?;
        return move_start(actor.pool, &start.state, &passed).await;
    }
    let Some(claimed) = claim_start(actor.pool, start, actor.device_id, now_ms).await? else {
        return Ok(false);
    };
    let outcome = found_start(actor, &claimed).await;
    record_outcome(actor, &claimed, outcome).await?;
    Ok(true)
}

/// Claims `start` for `device_id` when its stored state is still the one read, so a discard or
/// another desktop's claim that landed first wins. Returns the claimed start, `None` when the
/// claim lost.
pub(super) async fn claim_start(
    pool: &SqlitePool,
    start: &PrivateStart,
    device_id: &str,
    now_ms: i64,
) -> Result<Option<PrivateStart>, CollaborationError> {
    let mut claimed = start.clone();
    claimed.claim(device_id, now_ms).map_err(not_pending)?;
    Ok(move_start(pool, &start.state, &claimed)
        .await?
        .then_some(claimed))
}

/// Records the outcome of founding the claimed start `claimed`. A failure is written only while
/// the claim stands, and becomes the founding another desktop placed when this device learned of
/// it. A founding that lands after a discard is undone when its rows are still held, and
/// otherwise recorded over the discard, since the conversation exists.
#[cfg(desktop)]
pub(super) async fn record_outcome(
    actor: &Actor<'_>,
    claimed: &PrivateStart,
    outcome: Result<String, StartFailure>,
) -> Result<bool, CollaborationError> {
    let conversation_id = match outcome {
        Ok(conversation_id) => conversation_id,
        Err(failure) => {
            if let Some(conversation_id) = placed_founding(actor.pool, claimed, actor.own).await? {
                return record_founded(actor.pool, claimed, &claimed.state, &conversation_id).await;
            }
            let mut failed = claimed.clone();
            failed.fail(failure).map_err(not_pending)?;
            return move_start(actor.pool, &claimed.state, &failed).await;
        }
    };
    let records = load_records(actor.pool).await?;
    let discarded = records
        .starts
        .get(&claimed.id)
        .is_some_and(|stored| stored.state == PrivateStartState::Discarded);
    if discarded {
        let held = PrivateConversationRequest {
            project_id: claimed.project_id.clone(),
            conversation_id: conversation_id.clone(),
        };
        if super::discard_private_conversation(
            actor.pool,
            &held,
            actor.own,
            &actor.signer.foundings,
        )
        .await
        .is_ok()
        {
            return Ok(false);
        }
    }
    record_founded(actor.pool, claimed, &claimed.state, &conversation_id).await
}

/// Records `start` as founded with `conversation_id`, which outranks every other stage.
async fn record_founded(
    pool: &SqlitePool,
    start: &PrivateStart,
    before: &PrivateStartState,
    conversation_id: &str,
) -> Result<bool, CollaborationError> {
    let mut founded = start.clone();
    founded.found(conversation_id).map_err(not_pending)?;
    move_start(pool, before, &founded).await
}

/// The conversation of `start` when this device knows its founding was placed: the root its ids
/// derive is bound in a space, by whichever desktop founded it.
async fn placed_founding(
    pool: &SqlitePool,
    start: &PrivateStart,
    own: &PersonPublicKey,
) -> Result<Option<String>, CollaborationError> {
    let rows = start_rows(start, own)?;
    let (kind, root_key) = match &rows.channel_id {
        Some(channel_id) => (ScopeKind::ChatChannel, channel_id.as_str()),
        None => (ScopeKind::ChatConversation, rows.conversation_id.as_str()),
    };
    let placed = ganbaru_collaboration::space_of_scope(pool, kind, root_key)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read a start's root: {error}")))?;
    Ok(placed.map(|_| rows.conversation_id))
}

/// Founds the conversation `start` asks for under ids derived from the start, and answers its
/// id. Rows a previous founding of the start left here are finished instead of created again. A
/// founding that stopped while its rows were still held is discarded, so a failed start leaves
/// nothing behind; a held conversation the discard refuses stays, and its setup retries on later
/// passes.
#[cfg(desktop)]
pub(super) async fn found_start(
    actor: &Actor<'_>,
    start: &PrivateStart,
) -> Result<String, StartFailure> {
    let rows = start_rows(start, actor.own).map_err(|error| start_failure(&error))?;
    let start_id = start.id.to_hex();
    let existing = conversation_exists(actor.pool, &rows.conversation_id)
        .await
        .map_err(|error| start_failure(&error))?;
    let settled = if existing {
        super::finish_private_conversation(
            actor.pool,
            actor.runtime,
            actor.signer,
            &PrivateConversationRequest {
                project_id: start.project_id.clone(),
                conversation_id: rows.conversation_id.clone(),
            },
            actor.own,
            actor.scopes,
            actor.child_spaces,
        )
        .await
    } else {
        match &start.request {
            PrivateStartRequest::Direct { person } => {
                super::open_direct_conversation(
                    actor.pool,
                    actor.runtime,
                    actor.signer,
                    &start.project_id,
                    actor.own,
                    person,
                    actor.scopes,
                    actor.child_spaces,
                    Some(&start_id),
                )
                .await
            }
            PrivateStartRequest::Channel {
                name,
                topic,
                members,
            } => {
                let request = PrivateChannelRequest {
                    project_id: start.project_id.clone(),
                    name: name.clone(),
                    topic: topic.clone(),
                    member_keys: members.iter().map(PersonPublicKey::to_text).collect(),
                };
                super::create_private_channel(
                    actor.pool,
                    actor.runtime,
                    actor.signer,
                    &request,
                    members,
                    actor.own,
                    actor.scopes,
                    actor.child_spaces,
                    Some(&start_id),
                )
                .await
                .map(|created| created.settled)
            }
        }
    };
    let settled = settled.map_err(|error| {
        eprintln!("collaboration: found a private conversation start: {error:?}");
        start_failure(&error)
    })?;
    match (&settled.stopped, settled.state) {
        (Some(error), super::PrivateStateView::Held) => {
            let held = PrivateConversationRequest {
                project_id: start.project_id.clone(),
                conversation_id: settled.conversation_id.clone(),
            };
            match super::discard_private_conversation(
                actor.pool,
                &held,
                actor.own,
                &actor.signer.foundings,
            )
            .await
            {
                Ok(()) => Err(start_failure(error)),
                Err(_) => Ok(settled.conversation_id),
            }
        }
        _ => Ok(settled.conversation_id),
    }
}

/// Whether the conversation `conversation_id` is on this device.
#[cfg(desktop)]
async fn conversation_exists(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<bool, CollaborationError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM chat_conversations WHERE id = ?)")
        .bind(conversation_id)
        .fetch_one(pool)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read a conversation: {error}")))
}

/// The start failure a founding error reads as.
fn start_failure(error: &CollaborationError) -> StartFailure {
    match error {
        CollaborationError::KeyUnavailable(_) => StartFailure::KeyUnavailable,
        CollaborationError::NotPermitted(_) => StartFailure::NotPermitted,
        CollaborationError::NotShared(_)
        | CollaborationError::NotShareable(_)
        | CollaborationError::ChildSpacesClosed(_) => StartFailure::NotShared,
        CollaborationError::InvalidRequest(_) => StartFailure::Invalid,
        _ => StartFailure::Failed,
    }
}
