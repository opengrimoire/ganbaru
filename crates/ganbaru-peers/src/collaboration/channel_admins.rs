//! Admins of the private channels of a shared project.
//!
//! A private channel that its admins opened to the project keeps them, see
//! [`super::private_chat::convert`], so everything below holds for it too. An admin of a private
//! channel is its owner or a person whose grant holds
//! [`Capabilities::CHANNEL_ADMIN`], which only a current admin grants or takes away. Admins
//! manage the channel's people and settings, and an admin whose grant never ends may take the
//! channel's anchor once its owner steps down or leaves the project. The last such admin names
//! another before leaving the channel, or the project while a private channel in it would be
//! left without one: these commands refuse otherwise with
//! [`CollaborationError::LastChannelAdmin`]. The owner leaves a channel by stepping down: the
//! sync pass moves the anchor to the named admin's desktop, and only then proposes the owner's
//! removal.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use super::CollaborationError;
use super::scoped::{Caller, ScopeTarget};
use crate::{PeersStore, SyncServices};
use ganbaru_collaboration::{
    GrantSource, Member, MemberStatus, PeopleSources, PrivateAdmission, members_of_space,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{Capabilities, Entry, PersonAccess, PersonRemove, ScopeKind, SpaceId};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use std::collections::HashSet;

#[cfg(desktop)]
use super::emit_changed;
#[cfg(desktop)]
use ganbaru_sync_replica::service::SpaceProposal;

/// Whether `member` administers a private channel: its owner, or an active person whose grant
/// holds every capability of [`Capabilities::CHANNEL_ADMIN`].
pub(super) fn administers(member: &Member) -> bool {
    member.status == MemberStatus::Active
        && (member.source == GrantSource::Owner
            || member.capabilities.grants(Capabilities::CHANNEL_ADMIN))
}

/// Whether `member` is an admin who may take the channel's anchor: one whose access never ends.
fn takes_over(member: &Member) -> bool {
    administers(member) && member.access_end_ms.is_none()
}

/// Whether `caller` administers the channel and no other admin who could take its anchor
/// remains, so leaving needs a successor.
pub(super) fn needs_successor(caller: &Caller) -> bool {
    administers(&caller.member)
        && !caller
            .members
            .iter()
            .any(|member| member.person != caller.member.person && takes_over(member))
}

/// The entry that makes `member` an admin whose access never ends, keeping what they hold.
fn admin_grant(member: &Member) -> Entry {
    Entry::PersonAccess(PersonAccess {
        person_key: member.person,
        capabilities: member.capabilities.union(Capabilities::CHANNEL_ADMIN),
        expires_at_ms: None,
    })
}

/// The project members a channel's last admin may bring in as the next admin: active people of
/// the project whose access never ends, other than `own`, whom the channel does not list as
/// active and this vault does not block, in key order.
pub(super) fn admin_candidates(
    project: &[Member],
    channel: &[Member],
    own: &PersonPublicKey,
    blocked: &HashSet<String>,
) -> Vec<Member> {
    let mut candidates: Vec<Member> = project
        .iter()
        .filter(|member| {
            member.person != *own
                && member.status == MemberStatus::Active
                && member.access_end_ms.is_none()
                && !blocked.contains(&member.person.to_text())
                && !channel.iter().any(|listed| {
                    listed.person == member.person && listed.status == MemberStatus::Active
                })
        })
        .copied()
        .collect();
    candidates.sort_by_key(|member| member.person);
    candidates
}

/// The admission that brings `candidate`, a project member from [`admin_candidates`], into the
/// channel as an admin whose access never ends, commenting when the project lets them comment.
pub(super) fn admin_admission(candidate: &Member) -> PrivateAdmission {
    let base = if candidate.capabilities.grants(Capabilities::COMMENT) {
        Capabilities::COMMENT
    } else {
        Capabilities::NONE
    };
    PrivateAdmission {
        person: candidate.person,
        capabilities: base.union(Capabilities::CHANNEL_ADMIN),
        expires_at_ms: None,
    }
}

/// How the person a leaving admin names becomes an admin of the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Succession {
    /// A person of the channel, whose grant becomes an admin grant.
    Grant(Box<Entry>),
    /// A project member the channel does not list itself, admitted as an admin.
    Admit(PrivateAdmission),
}

/// How `person` succeeds as admin: a grant for an active person `channel` lists itself, an
/// admission for one who only follows the project into it or is one of `candidates`, refused for
/// anyone else.
fn succession(
    channel: &[Member],
    candidates: &[Member],
    person: &PersonPublicKey,
) -> Result<Succession, CollaborationError> {
    if let Some(member) = channel
        .iter()
        .find(|member| member.person == *person && member.status == MemberStatus::Active)
    {
        return Ok(if member.direct || member.source == GrantSource::Owner {
            Succession::Grant(Box::new(admin_grant(member)))
        } else {
            Succession::Admit(admin_admission(member))
        });
    }
    candidates
        .iter()
        .find(|member| member.person == *person)
        .map(|member| Succession::Admit(admin_admission(member)))
        .ok_or_else(|| {
            CollaborationError::Refused(
                "the successor is neither in the channel nor a project member it may add"
                    .to_string(),
            )
        })
}

/// The `PersonAccess` entry that makes `target` an admin of the channel or takes admin away,
/// refused unless the caller administers it and `target` is another active person who is not
/// its owner. Taking admin away never leaves the channel without one, since the caller stays.
pub(super) fn plan_admin_change(
    caller: &Caller,
    target: &PersonPublicKey,
    admin: bool,
) -> Result<Entry, CollaborationError> {
    if !administers(&caller.member) {
        return Err(CollaborationError::NotPermitted(
            "only an admin of the channel changes who administers it".to_string(),
        ));
    }
    if *target == caller.member.person {
        return Err(CollaborationError::NotPermitted(
            "a person cannot change their own access".to_string(),
        ));
    }
    let member = caller
        .member_of(target)
        .filter(|member| member.status == MemberStatus::Active)
        .ok_or_else(|| CollaborationError::Refused("the person is not a member".to_string()))?;
    if member.source == GrantSource::Owner {
        return Err(CollaborationError::NotPermitted(
            "the owner's access changes only by a transfer".to_string(),
        ));
    }
    if !member.direct {
        return Err(CollaborationError::Refused(
            "the person follows the project into the channel".to_string(),
        ));
    }
    if admin {
        return Ok(admin_grant(member));
    }
    Ok(Entry::PersonAccess(PersonAccess {
        person_key: *target,
        capabilities: member.capabilities.without(Capabilities::CHANNEL_ADMIN),
        expires_at_ms: member.access_end_ms,
    }))
}

/// What leaving a private channel takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChannelLeave {
    /// The grant that makes the named successor an admin first, `None` when no successor was
    /// named or they already are one whose access never ends.
    pub grant: Option<Entry>,
    /// How the caller leaves.
    pub exit: ChannelExit,
}

/// How a person leaves a private channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ChannelExit {
    /// The caller removes themselves.
    Remove(Box<Entry>),
    /// The caller owns the channel and steps down to `successor`, whose desktop takes the
    /// anchor before the caller's removal is proposed.
    StepDown { successor: PersonPublicKey },
}

/// Plans `caller` leaving a private channel, naming `successor` as the next admin when given.
/// The last admin who could take the anchor must name one; the owner steps down to the named
/// successor or, without one, to the first other such admin in key order.
pub(super) fn plan_channel_leave(
    caller: &Caller,
    successor: Option<&PersonPublicKey>,
) -> Result<ChannelLeave, CollaborationError> {
    let named = match successor {
        Some(person) => {
            if *person == caller.member.person {
                return Err(CollaborationError::InvalidRequest(
                    "a person cannot succeed themselves".to_string(),
                ));
            }
            Some(
                caller
                    .member_of(person)
                    .filter(|member| member.status == MemberStatus::Active)
                    .ok_or_else(|| {
                        CollaborationError::Refused("the successor is not a member".to_string())
                    })?,
            )
        }
        None => None,
    };
    if named.is_some() && !administers(&caller.member) {
        return Err(CollaborationError::NotPermitted(
            "only an admin of the channel names another".to_string(),
        ));
    }
    if named.is_none() && needs_successor(caller) {
        return Err(CollaborationError::LastChannelAdmin(
            "the last admin names another before leaving the channel".to_string(),
        ));
    }
    let grant = named.filter(|member| !takes_over(member)).map(admin_grant);
    let exit = if caller.member.source == GrantSource::Owner {
        let successor = match named {
            Some(member) => member.person,
            None => {
                let mut others: Vec<PersonPublicKey> = caller
                    .members
                    .iter()
                    .filter(|member| member.person != caller.member.person && takes_over(member))
                    .map(|member| member.person)
                    .collect();
                others.sort();
                others.into_iter().next().ok_or_else(|| {
                    CollaborationError::LastChannelAdmin(
                        "the last admin names another before leaving the channel".to_string(),
                    )
                })?
            }
        };
        ChannelExit::StepDown { successor }
    } else {
        ChannelExit::Remove(Box::new(Entry::PersonRemove(PersonRemove {
            person_key: caller.member.person,
        })))
    };
    Ok(ChannelLeave { grant, exit })
}

/// One private channel, opened to its project or not, that the project's log binds, by its child
/// space and channel id.
struct BoundChannel {
    space: SpaceId,
    channel_id: String,
}

/// The private channels `project` binds as this device records its log.
async fn bound_channels(
    pool: &SqlitePool,
    project: &SpaceId,
) -> Result<Vec<BoundChannel>, CollaborationError> {
    let rows = sqlx::query(
        "SELECT bind.child_space_id, bind.root_key
         FROM sync_binds bind
         JOIN sync_spaces space ON space.space_id = bind.child_space_id
         WHERE bind.space_id = ? AND bind.scope_kind = 'chat_channel'
           AND bind.charter_digest IS NOT NULL AND bind.outcome <> 'void'
           AND (space.membership = 'explicit' OR space.membership_revision IS NOT NULL)
         ORDER BY bind.revision",
    )
    .bind(project.as_bytes().as_slice())
    .fetch_all(pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("read the bound channels: {error}")))?;
    rows.into_iter()
        .map(|row| {
            let space: Vec<u8> = row.get("child_space_id");
            Ok(BoundChannel {
                space: SpaceId::from_slice(&space).ok_or_else(|| {
                    CollaborationError::Failed("a bound channel id is malformed".to_string())
                })?,
                channel_id: row.get("root_key"),
            })
        })
        .collect()
}

/// How many private channels of `project` `person` founded, as the project's log records
/// them. A channel's id commits to its founder, so a device that holds none of the channel
/// still counts it; later admins are known only inside the channel.
pub(super) async fn founded_channels(
    pool: &SqlitePool,
    project: &SpaceId,
    person: &PersonPublicKey,
) -> Result<u32, CollaborationError> {
    let founder = person.contact_id();
    let count = bound_channels(pool, project)
        .await?
        .iter()
        .filter(|channel| ganbaru_sync_contracts::key_commits_to(&channel.channel_id, &founder))
        .count();
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// A person of a private channel the leaving admin may name.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPersonView {
    person_key: String,
    /// The contact or member directory name, `None` when neither names the person.
    name: Option<String>,
}

/// A private channel the caller is the last admin of, with the people who could succeed them.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SoleAdminChannelView {
    channel_id: String,
    /// The channel name, `None` when this vault holds no channel row.
    name: Option<String>,
    people: Vec<ChannelPersonView>,
    /// Project members the channel does not list whom the caller may add as the next admin.
    candidates: Vec<ChannelPersonView>,
}

/// A private channel the caller would leave without an admin, with its space.
pub(super) struct SoleAdminChannel {
    pub space: SpaceId,
    pub view: SoleAdminChannelView,
    members: Vec<Member>,
    candidates: Vec<Member>,
}

/// The view of `member` for a leaving admin, named as `channel`'s people name them.
fn person_view(people: &PeopleSources, space: SpaceId, member: &Member) -> ChannelPersonView {
    ChannelPersonView {
        person_key: member.person.to_text(),
        name: people.resolve_in(Some(space), &member.person).name,
    }
}

/// The private channels of `project` that `own` is the last admin of, in bind order, each with
/// the project members not in it whom `own` may add as the next admin.
pub(super) async fn sole_admin_channels(
    pool: &SqlitePool,
    project: &SpaceId,
    own: &PersonPublicKey,
    people: &PeopleSources,
    now_ms: i64,
) -> Result<Vec<SoleAdminChannel>, CollaborationError> {
    let project_members = members_of_space(pool, project, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let blocked = ganbaru_people::store::blocked_keys(pool)
        .await
        .map_err(CollaborationError::Failed)?;
    let mut found = Vec::new();
    for channel in bound_channels(pool, project).await? {
        let members = members_of_space(pool, &channel.space, now_ms)
            .await
            .map_err(|error| CollaborationError::Failed(error.to_string()))?;
        let Some(member) = members
            .iter()
            .find(|member| member.person == *own && member.status == MemberStatus::Active)
            .copied()
        else {
            continue;
        };
        let caller = Caller {
            space: channel.space,
            member,
            members,
        };
        if !needs_successor(&caller) {
            continue;
        }
        let name: Option<String> =
            sqlx::query_scalar("SELECT name FROM chat_channels WHERE id = ?")
                .bind(&channel.channel_id)
                .fetch_optional(pool)
                .await
                .map_err(|error| {
                    CollaborationError::Failed(format!("read a channel name: {error}"))
                })?;
        let candidates = admin_candidates(&project_members, &caller.members, own, &blocked);
        let view = SoleAdminChannelView {
            channel_id: channel.channel_id,
            name,
            people: caller
                .members
                .iter()
                .filter(|member| member.person != *own && member.status == MemberStatus::Active)
                .map(|member| person_view(people, channel.space, member))
                .collect(),
            candidates: candidates
                .iter()
                .map(|member| person_view(people, *project, member))
                .collect(),
        };
        found.push(SoleAdminChannel {
            space: channel.space,
            view,
            members: caller.members,
            candidates,
        });
    }
    Ok(found)
}

/// The succession each channel `own` is the last admin of needs before `own` leaves the
/// project, one per channel from `successors`, refusing with
/// [`CollaborationError::LastChannelAdmin`] when a channel has none.
pub(super) fn plan_project_leave(
    channels: &[SoleAdminChannel],
    successors: &[ChannelSuccessor],
) -> Result<Vec<(SpaceId, Succession)>, CollaborationError> {
    channels
        .iter()
        .map(|channel| {
            let named = successors
                .iter()
                .find(|successor| successor.channel_id == channel.view.channel_id)
                .ok_or_else(|| {
                    CollaborationError::LastChannelAdmin(
                        "the last admin of a private channel names another before leaving the project"
                            .to_string(),
                    )
                })?;
            let key = super::scoped::parse_person_key(&named.person_key)?;
            Ok((
                channel.space,
                succession(&channel.members, &channel.candidates, &key)?,
            ))
        })
        .collect()
}

/// The person who succeeds the caller as admin of one private channel.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelSuccessor {
    channel_id: String,
    person_key: String,
}

/// A request to make a person of a private channel an admin or take admin away.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelAdminRequest {
    channel_id: String,
    person_key: String,
    admin: bool,
}

/// A request to leave a private channel, naming the next admin when the caller is the last.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelLeaveRequest {
    channel_id: String,
    #[serde(default)]
    successor_key: Option<String>,
}

/// The channel scope of `channel_id`.
fn channel_scope(channel_id: &str) -> Result<ScopeTarget, CollaborationError> {
    if channel_id.is_empty() || channel_id.len() > 128 {
        return Err(CollaborationError::InvalidRequest(
            "the channel id is empty or too long".to_string(),
        ));
    }
    Ok(ScopeTarget {
        kind: ScopeKind::ChatChannel,
        root_key: channel_id.to_string(),
    })
}

/// The caller's standing in the private channel `channel_id`, refused for a channel that is
/// not a private child space. A private channel opened to its project still stands.
pub(super) async fn private_channel_caller(
    pool: &SqlitePool,
    channel_id: &str,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<Caller, CollaborationError> {
    let scope = channel_scope(channel_id)?;
    let caller =
        super::scoped::require_capability(pool, &scope, own, Capabilities::NONE, now_ms).await?;
    let standing =
        ganbaru_chat_services::private_standing::space_standing(pool, &caller.space).await?;
    if !standing.keeps_admins() {
        return Err(CollaborationError::NotChildSpace(
            "the channel is not private".to_string(),
        ));
    }
    Ok(caller)
}

/// Makes a person of a private channel an admin, or takes admin away from them.
#[cfg(desktop)]
pub async fn collaboration_set_channel_admin(
    peers: &SyncServices,
    request: ChannelAdminRequest,
) -> Result<(), CollaborationError> {
    let person = super::scoped::parse_person_key(&request.person_key)?;
    let pool = peers.vault().connect().await?;
    let (own, _) = super::scoped::own_person(peers, &pool).await?;
    let caller =
        private_channel_caller(&pool, &request.channel_id, &own, super::scoped::now_ms()).await?;
    let entry = plan_admin_change(&caller, &person, request.admin)?;
    peers
        .runtime()
        .request_space_proposal(caller.space, SpaceProposal::Sign(entry))?;
    emit_changed(peers);
    Ok(())
}

/// Leaves a private channel. The last admin names the next one, whose admin grant lands before
/// the caller leaves; the owner steps down, and the sync pass proposes their removal once the
/// successor's desktop took the anchor.
#[cfg(desktop)]
pub async fn collaboration_leave_private_channel(
    peers: &SyncServices,
    request: ChannelLeaveRequest,
) -> Result<(), CollaborationError> {
    let successor = request
        .successor_key
        .as_deref()
        .map(super::scoped::parse_person_key)
        .transpose()?;
    let pool = peers.vault().connect().await?;
    let (own, _) = super::scoped::own_person(peers, &pool).await?;
    let caller =
        private_channel_caller(&pool, &request.channel_id, &own, super::scoped::now_ms()).await?;
    leave_channel(peers, &caller, successor.as_ref()).await
}

/// The project space whose log binds the private channel `space`.
async fn bound_project(pool: &SqlitePool, space: &SpaceId) -> Result<SpaceId, CollaborationError> {
    let parent: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT space_id FROM sync_binds
         WHERE child_space_id = ? AND scope_kind = 'chat_channel' AND outcome <> 'void'
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("read the channel's project: {error}")))?;
    parent
        .as_deref()
        .and_then(SpaceId::from_slice)
        .ok_or_else(|| {
            CollaborationError::NotChildSpace("no project binds the channel".to_string())
        })
}

/// Places `succession` in the private channel `space`: the admin grant this device signs, or the
/// admission of a project member as an admin, which the device key of the channel's anchor signs.
#[cfg(desktop)]
async fn place_succession(
    peers: &SyncServices,
    pool: &SqlitePool,
    space: SpaceId,
    succession: Succession,
) -> Result<(), CollaborationError> {
    let runtime = peers.runtime();
    let proposal = match succession {
        Succession::Grant(grant) => SpaceProposal::Sign(*grant),
        Succession::Admit(admission) => {
            let signer = super::private_chat::DeviceSigner::of(peers).await?;
            let (_, charter) =
                super::scoped::space_authorization(pool, &signer.vault_id, space).await?;
            SpaceProposal::Signed(signer.admit(
                space,
                charter.hash(),
                &admission,
                super::scoped::now_ms(),
            )?)
        }
    };
    super::scoped::place_proposal(
        runtime,
        space,
        proposal,
        "make the successor an admin of the channel",
        super::scoped::PASS_ANSWER_TIMEOUT,
    )
    .await
}

/// Carries out `caller` leaving a private channel, see
/// [`collaboration_leave_private_channel`]. A successor the channel does not list is admitted
/// as an admin first when they are a project member the caller may add.
#[cfg(desktop)]
pub(super) async fn leave_channel(
    peers: &SyncServices,
    caller: &Caller,
    successor: Option<&PersonPublicKey>,
) -> Result<(), CollaborationError> {
    let admitted = match successor {
        Some(person)
            if caller
                .member_of(person)
                .is_none_or(|member| member.status != MemberStatus::Active || !member.direct) =>
        {
            if !administers(&caller.member) {
                return Err(CollaborationError::NotPermitted(
                    "only an admin of the channel names another".to_string(),
                ));
            }
            let pool = peers.vault().connect().await?;
            let now_ms = super::scoped::now_ms();
            let project = bound_project(&pool, &caller.space).await?;
            let project_members = members_of_space(&pool, &project, now_ms)
                .await
                .map_err(|error| CollaborationError::Failed(error.to_string()))?;
            let blocked = ganbaru_people::store::blocked_keys(&pool)
                .await
                .map_err(CollaborationError::Failed)?;
            let candidates = admin_candidates(
                &project_members,
                &caller.members,
                &caller.member.person,
                &blocked,
            );
            let admission = succession(&caller.members, &candidates, person)?;
            place_succession(peers, &pool, caller.space, admission).await?;
            let members = super::scoped::await_members(
                &pool,
                &caller.space,
                "make the successor an admin of the channel",
                |members| {
                    members
                        .iter()
                        .any(|member| member.person == *person && takes_over(member))
                },
            )
            .await?;
            Some(Caller {
                space: caller.space,
                member: caller.member,
                members,
            })
        }
        _ => None,
    };
    let caller = admitted.as_ref().unwrap_or(caller);
    let plan = plan_channel_leave(caller, successor)?;
    let runtime = peers.runtime();
    if let Some(grant) = plan.grant {
        super::scoped::place_proposal(
            runtime,
            caller.space,
            SpaceProposal::Sign(grant),
            "make the successor an admin of the channel",
            super::scoped::PASS_ANSWER_TIMEOUT,
        )
        .await?;
    }
    match plan.exit {
        ChannelExit::Remove(entry) => {
            runtime.request_space_proposal(caller.space, SpaceProposal::Sign(*entry))?;
        }
        ChannelExit::StepDown { successor } => {
            let vault_id = peers.vault().vault_id()?;
            crate::sync::sync_files(peers, &vault_id)?
                .space(&caller.space)
                .write_step_down(&successor)?;
            runtime.sync_now();
        }
    }
    emit_changed(peers);
    Ok(())
}

/// Hands each private channel of `project` that `own` is the last admin of to the successor
/// `successors` names for it, before `own` leaves the project, admitting a successor the
/// channel does not list. Refuses with [`CollaborationError::LastChannelAdmin`] before placing
/// anything when a channel has none.
#[cfg(desktop)]
pub(super) async fn hand_over_channels(
    peers: &SyncServices,
    pool: &SqlitePool,
    project: &SpaceId,
    own: &PersonPublicKey,
    successors: &[ChannelSuccessor],
) -> Result<(), CollaborationError> {
    let now_ms = super::scoped::now_ms();
    let people = ganbaru_people::sources::people_sources(pool, None, Some(*project), now_ms)
        .await
        .map_err(CollaborationError::Failed)?;
    let channels = sole_admin_channels(pool, project, own, &people, now_ms).await?;
    for (space, succession) in plan_project_leave(&channels, successors)? {
        place_succession(peers, pool, space, succession).await?;
    }
    Ok(())
}

/// A request naming the project space joined through one invitation.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeaveBlockersRequest {
    id: String,
}

/// The private channels of the space joined through invitation `id` that the caller is the
/// last admin of, each with the people who could succeed them.
#[cfg(desktop)]
pub async fn collaboration_leave_blockers(
    peers: &PeersStore,
    request: LeaveBlockersRequest,
) -> Result<Vec<SoleAdminChannelView>, CollaborationError> {
    let id = super::invitations::parse_invitation_id(&request.id)?;
    let pool = peers.vault().connect().await?;
    let (own, _) = super::scoped::own_person(peers, &pool).await?;
    let records = crate::contacts::collaboration::load(&pool).await?;
    let join = records
        .joins
        .get(&id)
        .ok_or_else(|| CollaborationError::Refused("no join for this invitation".to_string()))?;
    let now_ms = super::scoped::now_ms();
    let people = ganbaru_people::sources::people_sources(&pool, None, Some(join.space), now_ms)
        .await
        .map_err(CollaborationError::Failed)?;
    Ok(
        sole_admin_channels(&pool, &join.space, &own, &people, now_ms)
            .await?
            .into_iter()
            .map(|channel| channel.view)
            .collect(),
    )
}

#[cfg(test)]
mod tests;
