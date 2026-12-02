//! Private conversations started through one of the person's desktops.
//!
//! Founding a private conversation signs its charter with the person key and makes the founding
//! device the child space's anchor, which sequences admissions and serves the members. A phone
//! serves nobody while it is in the background, and a sync server holds no person key, so only a
//! desktop founds. A device without that standing records a start instead: a `start` row of the
//! personal `collaboration_records` table, which only the person's own devices replicate,
//! naming the request and the one desktop that acts on it. The phone writes no conversation rows,
//! so nothing of the conversation exists before its founding.
//!
//! The acting desktop runs the same founding a create on that desktop runs and records the
//! outcome in the row: founded with the conversation id, or failed with the reason. The founded
//! conversation reaches the requesting device through the project's space like any other, and
//! the start stays listed as starting until it arrives. A failed start offers Retry, which
//! records a new start, and Discard.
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
    StartFailure, choose_start_actor,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{DeviceKind, ScopeKind, SpaceId};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

/// How long a founded start stays listed while its conversation has not reached this device,
/// after which a conversation that never arrives, for example because the other person left the
/// project, stops showing as starting.
const FOUNDED_START_SHOWN_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Which device founds a private conversation started here.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartRoute {
    /// This desktop founds it.
    Here,
    /// One of the person's linked desktops founds it through a start.
    LinkedDesktop,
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
    /// Why the acting desktop did not found it, `None` while it is starting.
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

/// Records a new start for the request of a failed one and discards the failed one.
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

/// Discards a start that is waiting or failed. A start the acting desktop already founded keeps
/// its conversation.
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
            .then_some(StartRoute::LinkedDesktop),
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
            && starting(start, &here, starter.now_ms)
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
    let members = picks
        .into_iter()
        .filter(|person| person != starter.own)
        .collect();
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
/// is discarded. A direct conversation that reached this device meanwhile opens instead.
pub(super) async fn retry_start(
    starter: &Starter<'_>,
    request: &PrivateStartRef,
) -> Result<StartAnswer, CollaborationError> {
    let records = load_records(starter.pool).await?;
    let mut failed = named_start(&records, request)?;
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
    failed.discard().map_err(not_pending)?;
    save_start(starter.pool, &failed).await?;
    Ok(answer)
}

/// Discards the waiting or failed start `request` names.
pub(super) async fn discard_start(
    pool: &SqlitePool,
    request: &PrivateStartRef,
) -> Result<(), CollaborationError> {
    let records = load_records(pool).await?;
    let mut start = named_start(&records, request)?;
    start.discard().map_err(not_pending)?;
    save_start(pool, &start).await
}

/// Records a waiting start of `request` that names the one desktop acting on it.
async fn record_start(
    starter: &Starter<'_>,
    records: &CollaborationRecords,
    project_id: &str,
    request: PrivateStartRequest,
) -> Result<StartAnswer, CollaborationError> {
    let actor = start_actor(starter.authorization, records)
        .ok_or_else(|| ShareBlock::NoLinkedDesktop.refusal())?;
    let start = PrivateStart::new(
        starter.device_id,
        &actor,
        project_id,
        request,
        starter.now_ms,
    )
    .map_err(|error| CollaborationError::InvalidRequest(error.to_string()))?;
    save_start(starter.pool, &start).await?;
    Ok(StartAnswer::Starting {
        start_id: start.id.to_hex(),
    })
}

/// The desktop a new start names: the personal log's live desktops, skipping each one whose
/// start failed for lack of the person key while that failure stands.
pub(super) fn start_actor(
    authorization: Option<&AuthorizationView>,
    records: &CollaborationRecords,
) -> Option<String> {
    let view = authorization?;
    let refused: Vec<&str> = records
        .starts
        .values()
        .filter(|start| start.state == PrivateStartState::Failed(StartFailure::KeyUnavailable))
        .map(|start| start.actor.as_str())
        .collect();
    let candidates: Vec<StartCandidate> = view
        .devices
        .iter()
        .map(|device| StartCandidate {
            device_id: device.device_id.clone(),
            desktop: device.kind == DeviceKind::Desktop,
            enrolled_revision: device.enrolled_revision,
            live: device.removed_revision.is_none() && !device.held,
        })
        .collect();
    choose_start_actor(&view.anchor_device_id, &candidates, &refused).map(str::to_string)
}

/// The starts of `project_id` to list: waiting, failed, or founded while the conversation has
/// not reached this device, oldest first.
pub(super) async fn listed_starts(
    pool: &SqlitePool,
    project_id: &str,
    people: &PeopleSources,
    space: Option<SpaceId>,
    now_ms: i64,
) -> Result<Vec<PrivateStartView>, CollaborationError> {
    let records = load_records(pool).await?;
    let here = conversations_here(pool, project_id).await?;
    let mut starts: Vec<&PrivateStart> = records
        .starts
        .values()
        .filter(|start| start.project_id == project_id && starting(start, &here, now_ms))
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
                failure: match start.state {
                    PrivateStartState::Failed(failure) => Some(failure.into()),
                    _ => None,
                },
            }
        })
        .collect())
}

/// Whether `start` still shows: waiting, failed, or founded recently with its conversation not
/// on this device yet.
fn starting(start: &PrivateStart, here: &[String], now_ms: i64) -> bool {
    match &start.state {
        PrivateStartState::Waiting | PrivateStartState::Failed(_) => true,
        PrivateStartState::Founded { conversation_id } => {
            !here.contains(conversation_id)
                && now_ms.saturating_sub(start.created_at_ms) < FOUNDED_START_SHOWN_MS
        }
        PrivateStartState::Discarded => false,
    }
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

/// Writes `start` alone; its row moves only toward a later stage.
pub(super) async fn save_start(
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

/// Acts on every start that names this desktop: founds the conversation and records the outcome.
/// Returns whether a start moved.
#[cfg(desktop)]
pub(in crate::collaboration) async fn act_on_starts<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<bool, CollaborationError> {
    use tauri::Manager;
    let pool = crate::contacts::contacts_pool(app).await?;
    let device_id = crate::vault::ensure_device_id(app)?;
    let records = load_records(&pool).await?;
    if !records
        .starts
        .values()
        .any(|start| start.acts_here(&device_id))
    {
        return Ok(false);
    }
    let identity = crate::contacts::identity::load_identity(app, &pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))?;
    let signer = super::DeviceSigner::of(app).await?;
    let runtime = app.state::<ganbaru_sync_replica::service::SyncRuntime>();
    act_on_starts_with(
        &Actor {
            pool: &pool,
            runtime: runtime.inner(),
            signer: &signer,
            own: &identity.public_key,
            device_id: &device_id,
            holds_person_key: identity.key.is_some(),
            scopes: &ShareableScopes::released(),
            child_spaces: ChildSpaces::released(),
        },
        &records,
    )
    .await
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
    pub(super) scopes: &'a ShareableScopes,
    pub(super) child_spaces: ChildSpaces,
}

/// [`act_on_starts`] against explicit records and founding inputs.
#[cfg(desktop)]
pub(super) async fn act_on_starts_with(
    actor: &Actor<'_>,
    records: &CollaborationRecords,
) -> Result<bool, CollaborationError> {
    let due: Vec<PrivateStart> = records
        .starts
        .values()
        .filter(|start| start.acts_here(actor.device_id))
        .cloned()
        .collect();
    let mut changed = false;
    for mut start in due {
        let outcome = if actor.holds_person_key {
            found_start(actor, &start).await
        } else {
            Err(StartFailure::KeyUnavailable)
        };
        let moved = match outcome {
            Ok(conversation_id) => start.found(&conversation_id),
            Err(failure) => start.fail(failure),
        };
        if let Err(error) = moved {
            eprintln!("collaboration: record a private conversation start: {error}");
            continue;
        }
        save_start(actor.pool, &start).await?;
        changed = true;
    }
    Ok(changed)
}

/// Founds the conversation `start` asks for and answers its id. A founding that stopped while
/// its rows were still held is discarded, so a failed start leaves nothing behind; a held
/// conversation the discard refuses stays, and its setup retries on later passes.
#[cfg(desktop)]
async fn found_start(actor: &Actor<'_>, start: &PrivateStart) -> Result<String, StartFailure> {
    let settled = match &start.request {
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
            )
            .await
        }
        PrivateStartRequest::Channel {
            name,
            topic,
            members,
        } => match own_channel_named(actor, &start.project_id, name).await {
            Ok(Some(conversation_id)) => {
                // A founding that ran before this desktop recorded its outcome left the channel
                // in place, so its setup is finished instead of creating it again.
                super::finish_private_conversation(
                    actor.pool,
                    actor.runtime,
                    actor.signer,
                    &PrivateConversationRequest {
                        project_id: start.project_id.clone(),
                        conversation_id,
                    },
                    actor.own,
                    actor.scopes,
                    actor.child_spaces,
                )
                .await
            }
            Ok(None) => {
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
                )
                .await
                .map(|created| created.settled)
            }
            Err(error) => Err(error),
        },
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

/// The conversation of a private channel, held or founded, named `name` in `project_id` that this person created,
/// `None` when there is none.
#[cfg(desktop)]
async fn own_channel_named(
    actor: &Actor<'_>,
    project_id: &str,
    name: &str,
) -> Result<Option<String>, CollaborationError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT channel.id, channel.conversation_id FROM chat_channels channel
         JOIN chat_conversations conversation ON conversation.id = channel.conversation_id
         WHERE conversation.project_id = ? AND channel.name = ?
           AND (EXISTS (SELECT 1 FROM sync_held_roots held
                        WHERE held.scope_kind = 'chat_channel' AND held.root_key = channel.id)
                OR EXISTS (SELECT 1 FROM sync_scopes scope
                           WHERE scope.scope_kind = 'chat_channel'
                             AND scope.root_key = channel.id))",
    )
    .bind(project_id)
    .bind(name)
    .fetch_all(actor.pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("read the project's channels: {error}")))?;
    let own_id = actor.own.contact_id();
    Ok(rows
        .into_iter()
        .find(|(channel_id, _)| ganbaru_sync_contracts::key_commits_to(channel_id, &own_id))
        .map(|(_, conversation_id)| conversation_id))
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
