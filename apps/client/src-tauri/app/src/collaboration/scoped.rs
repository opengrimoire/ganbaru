//! Commands over one shared scope: its access list, member changes, invitation withdrawal,
//! sharing, stopping, and ownership transfer, plus the member directory row this person
//! publishes in every shared space they hold access to.
//!
//! Every command finds the scope's space and checks the caller's standing through
//! [`require_capability`] before anything is read, signed, or queued. The checks mirror the
//! anchor's own person entry rules and are stricter where unsure: the anchor still judges each
//! proposal when it sequences it, so these checks only keep a refused change from being
//! queued at all.
//!
//! Android builds the access view and share summary only: the commands that sign, queue, or
//! deliver run on a desktop, so the mobile build compiles them out.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use super::commands::{capability_names, invitation_id_text, parse_invitation_id, time_text};
use super::member_cards::published_card_text;
use super::{CollaborationError, emit_changed};
use crate::chat::organization::review_queue::project_picture_from_row;
use crate::contacts::collaboration as records_store;
use crate::contacts::store as contact_store;
use delivery::{ScopeDeliveryView, with_delivery};
use ganbaru_chat_contracts::models::ChatProjectPictureRead;
use ganbaru_collaboration::limits::{MAX_ANCHOR_ENDPOINTS, MAX_INVITATION_LIFETIME_MS};
use ganbaru_collaboration::{
    Adoption, AnchorAddress, ChildSpaces, CollaborationRecords, EarlierShare, GrantSource,
    InvitationDraft, InvitationId, InviteeStanding, InviterDevice, InviterStanding, IssuedState,
    MAX_EARLIER_SHARES, Member, MemberStatus, PeopleSources, PersonEntry, PersonSource, ScopeState,
    ShareableScopes, SignedInvitation, earlier_shares_in_project, invitation_message,
    invitations_of_space, key_hue, members_of_space, space_of_scope,
};
use ganbaru_contacts::{PersonPublicKey, SignedCard};
use ganbaru_sync::domains::collaboration::MAX_MEMBER_FULL_NAME_CHARS;
use ganbaru_sync::manifest::vault::collaboration::MEMBER_KEY_PREFIX;
use ganbaru_sync::{AuthorizationView, Engine, SpaceContext};
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, DeviceKeyPair, Entry, PersonAccess, PersonRemove, RowKey, ScopeKind,
    ScopeRoot, SignedCharter, SignedDeviceCertificate, SignedProposal, SpaceId, SpaceMembership,
    SpaceParent, derived_key,
};
#[cfg(desktop)]
use ganbaru_sync_replica::service::{SpaceProposal, SyncRuntime};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager, Runtime};

/// Most characters a published member name keeps, as the directory table allows.
const MAX_MEMBER_NAME_CHARS: usize = 40;

/// A scope root as the interface names it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeRequest {
    kind: String,
    root_key: String,
}

/// A request naming one person in a scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopePersonRequest {
    scope: ScopeRequest,
    person_key: String,
}

/// A request to change a member's access in a scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeAccessRequest {
    scope: ScopeRequest,
    person_key: String,
    capabilities: Vec<String>,
    access_ends_at: Option<String>,
}

/// A request naming one invitation issued for a scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeInvitationRequest {
    scope: ScopeRequest,
    id: String,
}

/// A scope root parsed and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ScopeTarget {
    pub kind: ScopeKind,
    pub root_key: String,
}

/// Most bytes a scope root key carries, the bound of row keys.
const MAX_ROOT_KEY_BYTES: usize = 128;

impl ScopeTarget {
    /// Parses a scope request, refusing an unknown kind or an empty or oversized root key.
    pub(super) fn parse(request: &ScopeRequest) -> Result<Self, CollaborationError> {
        let kind = ScopeKind::from_name(&request.kind).ok_or_else(|| {
            CollaborationError::InvalidRequest("the scope kind is unknown".to_string())
        })?;
        if request.root_key.is_empty() || request.root_key.len() > MAX_ROOT_KEY_BYTES {
            return Err(CollaborationError::InvalidRequest(
                "the scope root key is empty or too long".to_string(),
            ));
        }
        Ok(Self {
            kind,
            root_key: request.root_key.clone(),
        })
    }

    /// The scope root the sync engine names.
    pub(super) fn root(&self) -> Result<ScopeRoot, CollaborationError> {
        Ok(ScopeRoot {
            kind: self.kind,
            key: RowKey::new(self.root_key.clone())
                .map_err(|error| CollaborationError::InvalidRequest(error.to_string()))?,
        })
    }
}

/// The caller's standing in the space of a scope.
#[derive(Debug, Clone)]
pub(super) struct Caller {
    /// The space the scope belongs to.
    pub space: SpaceId,
    /// The caller's own active member entry.
    pub member: Member,
    /// Every person the space records, the caller included.
    pub members: Vec<Member>,
}

impl Caller {
    /// Whether the caller owns the space.
    pub(super) fn is_owner(&self) -> bool {
        self.member.source == GrantSource::Owner
    }

    /// The entry of `person`, if the space records them.
    pub(super) fn member_of(&self, person: &PersonPublicKey) -> Option<&Member> {
        self.members.iter().find(|member| member.person == *person)
    }
}

/// Finds the space of `scope` and the caller's active entry in it, and refuses unless that
/// entry grants `capability`. Fails closed: an unshared or pending scope, a caller the space
/// does not record, and a caller whose access expired or was removed are all refused.
pub(super) async fn require_capability(
    pool: &SqlitePool,
    scope: &ScopeTarget,
    caller: &PersonPublicKey,
    capability: Capabilities,
    now_ms: i64,
) -> Result<Caller, CollaborationError> {
    let found = space_of_scope(pool, scope.kind, &scope.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let Some(found) = found.filter(|found| found.state == ScopeState::Active) else {
        return Err(CollaborationError::NotShared(
            "the scope is not shared".to_string(),
        ));
    };
    let members = members_of_space(pool, &found.space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let member = members
        .iter()
        .find(|member| member.person == *caller && member.status == MemberStatus::Active)
        .copied()
        .ok_or_else(|| {
            CollaborationError::NotPermitted("this person holds no access to the scope".into())
        })?;
    if !member.capabilities.grants(capability) {
        return Err(CollaborationError::NotPermitted(
            "this person's access does not allow the change".to_string(),
        ));
    }
    Ok(Caller {
        space: found.space,
        member,
        members,
    })
}

/// Parses capability names, refusing an unknown one.
pub(super) fn parse_capabilities(names: &[String]) -> Result<Capabilities, CollaborationError> {
    names.iter().try_fold(Capabilities::NONE, |mask, name| {
        let capability = match name.as_str() {
            "comment" => Capabilities::COMMENT,
            "edit_tasks" => Capabilities::EDIT_TASKS,
            "edit_notes" => Capabilities::EDIT_NOTES,
            "manage_channels" => Capabilities::MANAGE_CHANNELS,
            "invite" => Capabilities::INVITE,
            "manage_members" => Capabilities::MANAGE_MEMBERS,
            "manage_space" => Capabilities::MANAGE_SPACE,
            _ => {
                return Err(CollaborationError::InvalidRequest(format!(
                    "unknown capability {name:?}"
                )));
            }
        };
        Ok(mask.union(capability))
    })
}

pub(super) fn parse_person_key(text: &str) -> Result<PersonPublicKey, CollaborationError> {
    PersonPublicKey::from_text(text)
        .map_err(|_| CollaborationError::InvalidRequest("the person key is malformed".to_string()))
}

/// Parses an RFC 3339 access end that must lie after `now_ms`.
pub(super) fn parse_access_end(
    text: Option<&str>,
    now_ms: i64,
) -> Result<Option<i64>, CollaborationError> {
    let Some(text) = text else { return Ok(None) };
    let end = chrono::DateTime::parse_from_rfc3339(text)
        .map_err(|_| CollaborationError::InvalidRequest("the access end is malformed".into()))?
        .timestamp_millis();
    if end <= now_ms {
        return Err(CollaborationError::InvalidRequest(
            "the access end has passed".to_string(),
        ));
    }
    Ok(Some(end))
}

/// The `PersonAccess` entry that sets `target`'s access, refused as the anchor would refuse it
/// and stricter: the caller manages members, the target is admitted, not removed, not the
/// owner, and not the caller, and the new access is no wider than the caller's own.
pub(super) fn plan_set_access(
    caller: &Caller,
    target: &PersonPublicKey,
    capabilities: Capabilities,
    expires_at_ms: Option<i64>,
) -> Result<Entry, CollaborationError> {
    if !caller
        .member
        .capabilities
        .grants(Capabilities::MANAGE_MEMBERS)
    {
        return Err(CollaborationError::NotPermitted(
            "changing access needs the manage members capability".to_string(),
        ));
    }
    if *target == caller.member.person {
        return Err(CollaborationError::NotPermitted(
            "a person cannot change their own access".to_string(),
        ));
    }
    let member = caller
        .member_of(target)
        .filter(|member| member.status != MemberStatus::Removed)
        .ok_or_else(|| CollaborationError::Refused("the person is not a member".to_string()))?;
    if member.source == GrantSource::Owner {
        return Err(CollaborationError::NotPermitted(
            "the owner's access changes only by a transfer".to_string(),
        ));
    }
    if !caller.member.capabilities.grants(capabilities) {
        return Err(CollaborationError::NotPermitted(
            "the access is wider than the caller's own".to_string(),
        ));
    }
    if let Some(end) = caller.member.access_end_ms
        && expires_at_ms.is_none_or(|grant_end| grant_end > end)
    {
        return Err(CollaborationError::NotPermitted(
            "the access outlasts the caller's own".to_string(),
        ));
    }
    Ok(Entry::PersonAccess(PersonAccess {
        person_key: *target,
        capabilities,
        expires_at_ms,
    }))
}

/// The `PersonRemove` entry that removes `target`: a person may always remove themselves,
/// anyone else needs the manage members capability, and nobody removes the owner.
pub(super) fn plan_remove(
    caller: &Caller,
    target: &PersonPublicKey,
) -> Result<Entry, CollaborationError> {
    let member = caller
        .member_of(target)
        .filter(|member| member.status != MemberStatus::Removed)
        .ok_or_else(|| CollaborationError::Refused("the person is not a member".to_string()))?;
    if member.source == GrantSource::Owner {
        return Err(CollaborationError::NotPermitted(
            "the owner cannot be removed".to_string(),
        ));
    }
    if *target != caller.member.person
        && !caller
            .member
            .capabilities
            .grants(Capabilities::MANAGE_MEMBERS)
    {
        return Err(CollaborationError::NotPermitted(
            "removing a person needs the manage members capability".to_string(),
        ));
    }
    Ok(Entry::PersonRemove(PersonRemove {
        person_key: *target,
    }))
}

/// Whether this device anchors `space`.
pub(super) async fn anchors_space(pool: &SqlitePool, space: &SpaceId) -> Result<bool, String> {
    let row = sqlx::query(
        "SELECT anchor_device_id IS NOT NULL AND anchor_device_id = local_device_id AS anchors
         FROM sync_spaces WHERE space_id = ? AND state = 'active'",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read the space anchor: {error}"))?;
    Ok(row.is_some_and(|row| row.get::<bool, _>("anchors")))
}

/// Whether another shared space hangs from `space`: one recorded under it, or an earlier share
/// whose own log adopted it into `space` and that is still open.
pub(super) async fn has_child_spaces(pool: &SqlitePool, space: &SpaceId) -> Result<bool, String> {
    let nested = sqlx::query("SELECT 1 FROM sync_spaces WHERE parent_space_id = ? LIMIT 1")
        .bind(space.as_bytes().as_slice())
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the child spaces: {error}"))?;
    if nested.is_some() {
        return Ok(true);
    }
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire a connection: {error}"))?;
    ganbaru_sync::local::adopted_children(&mut conn, *space)
        .await
        .map(|adopted| !adopted.is_empty())
        .map_err(|error| format!("read the adopted spaces: {error}"))
}

/// How a scope is shared, as the interface shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeAccessView {
    /// `private`, `pending`, or `shared`.
    sharing: &'static str,
    /// The caller's own capabilities, empty unless shared.
    own_capabilities: Vec<&'static str>,
    is_owner: bool,
    /// Whether the scope is a space inside another shared space.
    is_child: bool,
    /// Whether the scope is a child space that only its own list reaches, rather than one
    /// following its parent's members.
    restricted: bool,
    /// Whether this device anchors the scope's space, so invitations, stopping, and transfer
    /// run here.
    anchored_here: bool,
    /// Whether this build founds a space inside a shared space, so the interface can explain a
    /// closed build instead of offering to share or restrict a scope inside one. Set whatever
    /// the scope's sharing.
    child_spaces_open: bool,
    /// Why this build or device cannot share the scope, for a private scope only, so the
    /// interface says so before asking for a person, a level, or an invite. `None` when the
    /// share can start here, and for a pending or shared scope.
    share_block: Option<ShareBlock>,
    members: Vec<ScopeMemberView>,
    invitations: Vec<ScopeInvitationView>,
    /// For a shared project read by its owner, the shares made earlier inside it with what the
    /// project share did to each as the space logs now say, so a request to join that is still
    /// pending or was refused shows. Empty otherwise.
    earlier_shares: Vec<EarlierShareView>,
    /// How the changes of a shared scope travel, `None` for a scope that is not shared.
    delivery: Option<ScopeDeliveryView>,
    /// Whether the scope is a private channel whose owner left and no admin remains to take its
    /// anchor, so nobody can be added or removed.
    channel_frozen: bool,
}

/// Why a private scope cannot be shared from this build and device. The share command refuses
/// for the same reason, from the same checks: see [`founding`].
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShareBlock {
    /// The build does not open the scope's kind, or the shared space it lives in is closed.
    NotShareable,
    /// Sharing starts on a computer.
    DesktopOnly,
    /// A private conversation starts on one of the person's computers, and the personal space
    /// enrolls none that could.
    NoEnrolledDesktop,
    /// The scope lives in a shared space, and this build founds no space inside one.
    ChildSpacesClosed,
    /// The scope lives in a shared space the caller does not own.
    NotParentOwner,
    /// The scope lives in a shared space another device anchors.
    ParentAnchoredElsewhere,
    /// The scope lives in a shared space and holds a row another person or an agent created,
    /// which the sharer's baseline could not restate into a space of its own.
    HoldsOthersRows,
}

impl ShareBlock {
    /// The error the share command answers with for this reason.
    pub(super) fn refusal(self) -> CollaborationError {
        match self {
            Self::NotShareable => CollaborationError::NotShareable(
                "the scope cannot be shared in this build".to_string(),
            ),
            Self::DesktopOnly => {
                CollaborationError::DesktopOnly("sharing starts on a computer".to_string())
            }
            Self::NoEnrolledDesktop => CollaborationError::DesktopOnly(
                "no enrolled computer can start a private conversation".to_string(),
            ),
            Self::ChildSpacesClosed => CollaborationError::ChildSpacesClosed(
                "a scope inside a shared space cannot be shared on its own in this build"
                    .to_string(),
            ),
            Self::NotParentOwner => CollaborationError::NotPermitted(
                "only the owner of the shared space founds a space inside it".to_string(),
            ),
            Self::ParentAnchoredElsewhere => CollaborationError::Refused(
                "a space inside a shared space is founded on the device that anchors it"
                    .to_string(),
            ),
            Self::HoldsOthersRows => CollaborationError::HoldsOthersRows(
                "the scope holds rows other people created, so it cannot be shared on its own"
                    .to_string(),
            ),
        }
    }
}

/// One person a shared scope records.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeMemberView {
    person_key: String,
    /// The person id assignees, reviewers, and task activity name the person by.
    person_id: String,
    name: Option<String>,
    hue: u16,
    name_source: &'static str,
    status: &'static str,
    /// `owner`, `direct`, or `inherited`.
    source: &'static str,
    /// The parent scope's title for an inherited grant, `None` otherwise or when this device
    /// does not hold the parent.
    parent_title: Option<String>,
    level: Option<&'static str>,
    capabilities: Vec<&'static str>,
    access_ends_at: Option<String>,
    is_self: bool,
    /// Whether the person administers the private channel the scope is, `false` for any other
    /// scope.
    channel_admin: bool,
    /// For a shared project read by a member who manages its people, how many private channels
    /// of the project the person founded, as the project's log records them; `0` otherwise.
    founded_private_channels: u32,
}

/// One invitation this vault issued for a shared scope.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeInvitationView {
    id: String,
    invitee_key: String,
    name: Option<String>,
    hue: u16,
    capabilities: Vec<&'static str>,
    state: &'static str,
    expires_at: Option<String>,
}

fn level_name(level: AccessLevel) -> &'static str {
    match level {
        AccessLevel::CanView => "can_view",
        AccessLevel::CanComment => "can_comment",
        AccessLevel::CanEdit => "can_edit",
        AccessLevel::FullAccess => "full_access",
        AccessLevel::Owner => "owner",
    }
}

fn name_source(source: PersonSource) -> &'static str {
    match source {
        PersonSource::Own => "own",
        PersonSource::Contact => "contact",
        PersonSource::Member => "member",
        PersonSource::Unknown => "unknown",
    }
}

fn member_view(
    member: &Member,
    space: SpaceId,
    people: &PeopleSources,
    caller: &PersonPublicKey,
    parent_titles: &BTreeMap<SpaceId, String>,
) -> ScopeMemberView {
    let person = people.resolve_in(Some(space), &member.person);
    let parent_title = match member.source {
        GrantSource::Inherited { parent } => parent_titles.get(&parent).cloned(),
        GrantSource::Owner | GrantSource::Direct => None,
    };
    ScopeMemberView {
        person_key: member.person.to_text(),
        person_id: member.person.contact_id(),
        name: person.name,
        hue: person.hue,
        name_source: name_source(person.source),
        status: match member.status {
            MemberStatus::Active => "active",
            MemberStatus::Expired => "expired",
            MemberStatus::Removed => "removed",
            MemberStatus::Pending => "pending",
        },
        source: match member.source {
            GrantSource::Owner => "owner",
            GrantSource::Direct => "direct",
            GrantSource::Inherited { .. } => "inherited",
        },
        parent_title,
        level: member.level.map(level_name),
        capabilities: capability_names(member.capabilities),
        access_ends_at: member.access_end_ms.and_then(time_text),
        is_self: member.person == *caller,
        channel_admin: false,
        founded_private_channels: 0,
    }
}

/// The access view of `scope` for `caller`. An unshared or pending scope shows no members; a
/// shared one shows its members only to an active member, and the invitations issued for it
/// only to a member who may invite or manage members.
pub(super) async fn access_view(
    pool: &SqlitePool,
    scope: &ScopeTarget,
    caller: &PersonPublicKey,
    people: &PeopleSources,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<ScopeAccessView, CollaborationError> {
    let found = space_of_scope(pool, scope.kind, &scope.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let sharing = match found.map(|found| found.state) {
        None => "private",
        Some(ScopeState::Pending) => "pending",
        Some(ScopeState::Active) => "shared",
    };
    if sharing != "shared" {
        let share_block = if sharing == "private" {
            share_block(pool, scope, caller, scopes, child_spaces, now_ms).await?
        } else {
            None
        };
        return Ok(ScopeAccessView {
            sharing,
            own_capabilities: Vec::new(),
            is_owner: false,
            is_child: false,
            restricted: false,
            anchored_here: false,
            child_spaces_open: child_spaces.is_open(),
            share_block,
            members: Vec::new(),
            invitations: Vec::new(),
            earlier_shares: Vec::new(),
            delivery: None,
            channel_frozen: false,
        });
    }
    let standing = require_capability(pool, scope, caller, Capabilities::NONE, now_ms).await?;
    let tree = space_standing(pool, &standing.space).await?;
    let mut parent_titles = BTreeMap::new();
    for member in &standing.members {
        if let GrantSource::Inherited { parent } = member.source
            && !parent_titles.contains_key(&parent)
            && let Some(title) = space_title(pool, &parent).await?
        {
            parent_titles.insert(parent, title);
        }
    }
    let private_channel = scope.kind == ScopeKind::ChatChannel
        && tree.child_membership == Some(SpaceMembership::Explicit);
    let counts_founders = scope.kind == ScopeKind::Project
        && standing
            .member
            .capabilities
            .grants(Capabilities::MANAGE_MEMBERS);
    let mut members = Vec::with_capacity(standing.members.len());
    for member in &standing.members {
        let mut view = member_view(member, standing.space, people, caller, &parent_titles);
        view.channel_admin = private_channel && super::channel_admins::administers(member);
        if counts_founders && member.person != *caller {
            view.founded_private_channels =
                super::channel_admins::founded_channels(pool, &standing.space, &member.person)
                    .await?;
        }
        members.push(view);
    }
    let channel_frozen = private_channel && channel_frozen(pool, standing.space).await?;
    let sees_invitations = standing.member.capabilities.grants(Capabilities::INVITE)
        || standing
            .member
            .capabilities
            .grants(Capabilities::MANAGE_MEMBERS);
    let invitations = if sees_invitations {
        let records = records_store::load(pool).await?;
        invitations_of_space(
            &standing.space,
            &records.ledger,
            &records.inbox,
            records.joins.values(),
        )
        .issued
        .iter()
        .map(|issued| {
            let invitation = &issued.invitation.invitation;
            let person = people.resolve_in(Some(standing.space), &invitation.invitee);
            ScopeInvitationView {
                id: invitation_id_text(&invitation.id),
                invitee_key: invitation.invitee.to_text(),
                name: person.name,
                hue: person.hue,
                capabilities: capability_names(invitation.capabilities),
                state: match issued.state {
                    IssuedState::Pending => "pending",
                    IssuedState::Accepted { .. } => "accepted",
                    IssuedState::Revoked { .. } => "revoked",
                },
                expires_at: time_text(invitation.expires_at_ms),
            }
        })
        .collect()
    } else {
        Vec::new()
    };
    let earlier_shares = if scope.kind == ScopeKind::Project && standing.is_owner() {
        shared_project_earlier_shares(pool, standing.space, &scope.root_key, caller).await?
    } else {
        Vec::new()
    };
    Ok(ScopeAccessView {
        sharing,
        own_capabilities: capability_names(standing.member.capabilities),
        is_owner: standing.is_owner(),
        is_child: tree.child_membership.is_some(),
        restricted: tree.child_membership == Some(SpaceMembership::Explicit),
        anchored_here: tree.anchored_here,
        child_spaces_open: child_spaces.is_open(),
        share_block: None,
        members,
        invitations,
        earlier_shares,
        delivery: None,
        channel_frozen,
    })
}

/// The title of the scope `space` shares as this vault holds it: a project's or channel's
/// name, a folder's name, or a page's title. `None` when this vault holds no root row for the
/// space, its title is empty, or the scope is a conversation, which has no title.
pub(crate) async fn space_title(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Option<String>, String> {
    let Some((kind, root_key)) = ganbaru_collaboration::scope_of_space(pool, space)
        .await
        .map_err(|error| format!("read the parent scope: {error}"))?
    else {
        return Ok(None);
    };
    let query = match kind {
        ScopeKind::Project => "SELECT name FROM projects WHERE id = ?",
        ScopeKind::NotesFolder => "SELECT name FROM notes_folders WHERE id = ?",
        ScopeKind::NotesPage => "SELECT title FROM notes_pages WHERE id = ?",
        ScopeKind::ChatChannel => "SELECT name FROM chat_channels WHERE id = ?",
        ScopeKind::ChatConversation => return Ok(None),
    };
    let title: Option<String> = sqlx::query_scalar(query)
        .bind(&root_key)
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the parent scope's title: {error}"))?;
    Ok(title.filter(|title| !title.trim().is_empty()))
}

/// The project an item belongs to, as notification rows name it and draw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScopeProjectView {
    name: String,
    picture: ChatProjectPictureRead,
}

/// The project the scope of `kind` rooted at `root_key` belongs to as this vault holds it: the
/// project itself, or the project of the channel, conversation, folder, or page. `None` when this
/// vault holds no such root or a page lies outside every project.
pub(crate) async fn scope_project(
    pool: &SqlitePool,
    kind: ScopeKind,
    root_key: &str,
) -> Result<Option<ScopeProjectView>, String> {
    let lookup = match kind {
        ScopeKind::Project => return project_view(pool, root_key).await,
        ScopeKind::NotesPage => {
            let held: Option<i64> = sqlx::query_scalar("SELECT 1 FROM notes_pages WHERE id = ?")
                .bind(root_key)
                .fetch_optional(pool)
                .await
                .map_err(|error| format!("read the shared page: {error}"))?;
            if held.is_none() {
                return Ok(None);
            }
            let project = ganbaru_notes::reads::page_project_id(pool, root_key).await?;
            return match project {
                Some(project) => project_view(pool, &project).await,
                None => Ok(None),
            };
        }
        ScopeKind::NotesFolder => "SELECT project_id FROM notes_folders WHERE id = ?",
        ScopeKind::ChatChannel => "SELECT project_id FROM chat_channels WHERE id = ?",
        ScopeKind::ChatConversation => "SELECT project_id FROM chat_conversations WHERE id = ?",
    };
    let project: Option<String> = sqlx::query_scalar(lookup)
        .bind(root_key)
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the shared item's project: {error}"))?;
    match project {
        Some(project) => project_view(pool, &project).await,
        None => Ok(None),
    }
}

/// The name and picture of project `project_id`, `None` when this vault does not hold it.
async fn project_view(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Option<ScopeProjectView>, String> {
    let row = sqlx::query(
        "SELECT name, color AS project_color, icon_name AS project_icon_name,
                icon_enabled AS project_icon_enabled, image_path AS project_image_path,
                image_center_x AS project_image_center_x,
                image_center_y AS project_image_center_y, image_zoom AS project_image_zoom,
                image_enabled AS project_image_enabled
         FROM projects WHERE id = ?",
    )
    .bind(project_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read the shared item's project: {error}"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let picture = project_picture_from_row(&row)
        .map_err(|error| format!("read the shared item's project picture: {error}"))?;
    Ok(Some(ScopeProjectView {
        name: row.get("name"),
        picture,
    }))
}

/// The published member rows of `space`, keyed by person id.
async fn member_rows(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<BTreeMap<String, PersonEntry>, String> {
    let rows =
        sqlx::query("SELECT person_id, name, hue FROM collab_space_members WHERE space_id = ?")
            .bind(space.to_hex())
            .fetch_all(pool)
            .await
            .map_err(|error| format!("read the member directory: {error}"))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let hue = u16::try_from(row.get::<i64, _>("hue")).ok();
            (
                row.get::<String, _>("person_id"),
                PersonEntry {
                    name: row.get("name"),
                    hue,
                },
            )
        })
        .collect())
}

/// The people sources for viewing the scope's space: the own profile name, every contact, and
/// the directory rows the space's members published.
pub(crate) async fn people_sources(
    pool: &SqlitePool,
    own: Option<(PersonPublicKey, String)>,
    space: Option<SpaceId>,
    now_ms: i64,
) -> Result<PeopleSources, String> {
    let mut sources = PeopleSources {
        own: own.map(|(key, name)| (key, PersonEntry { name, hue: None })),
        ..PeopleSources::default()
    };
    for contact in contact_store::list_contacts(pool).await? {
        if let Ok(key) = PersonPublicKey::from_text(&contact.public_key) {
            sources.contacts.insert(
                key,
                PersonEntry {
                    name: contact.display_name,
                    hue: None,
                },
            );
        }
    }
    if let Some(space) = space {
        let rows = member_rows(pool, &space).await?;
        let members = members_of_space(pool, &space, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        for member in members {
            if let Some(entry) = rows.get(&member.person.contact_id()) {
                sources
                    .members
                    .insert((space, member.person), entry.clone());
            }
        }
    }
    Ok(sources)
}

/// The name a member row publishes for `display_name`: trimmed and cut to the directory bound,
/// or `None` when nothing remains.
pub(super) fn member_name(display_name: &str) -> Option<String> {
    let cut: String = display_name
        .trim()
        .chars()
        .take(MAX_MEMBER_NAME_CHARS)
        .collect();
    let cut = cut.trim();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// The full name a member row publishes for `full_name`: without characters no reader shows,
/// trimmed and cut to the directory bound, and empty when the person shares none.
pub(super) fn member_full_name(full_name: &str) -> String {
    let shown: String = full_name
        .chars()
        .filter(|character| !ganbaru_contacts::is_disallowed_display_character(*character))
        .collect();
    let cut: String = shown
        .trim()
        .chars()
        .take(MAX_MEMBER_FULL_NAME_CHARS)
        .collect();
    cut.trim().to_string()
}

/// Writes this person's directory row in every active shared space where they hold access,
/// and leaves an unchanged row untouched so no operation is sealed. The hue is the key's stable
/// hue: the profile color is a theme palette slot, which has no hue other devices could show.
/// The full name is shared with the members of those spaces, empty when the profile has none,
/// and so is the signed contact card `card`, which only a device holding the person key can
/// sign; without one, each row keeps the card it holds. Returns whether any row changed.
pub(super) async fn publish_member_rows(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    display_name: &str,
    full_name: &str,
    card: Option<&SignedCard>,
    now_ms: i64,
) -> Result<bool, String> {
    let Some(name) = member_name(display_name) else {
        return Ok(false);
    };
    let full_name = member_full_name(full_name);
    let hue = i64::from(key_hue(own));
    let person_id = own.contact_id();
    let mut changed = false;
    for space in active_shared_spaces(pool).await? {
        let members = members_of_space(pool, &space, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        if !members
            .iter()
            .any(|member| member.person == *own && member.status == MemberStatus::Active)
        {
            continue;
        }
        let space_hex = space.to_hex();
        let key = derived_key(MEMBER_KEY_PREFIX, &[&space_hex, &person_id])
            .map_err(|error| format!("derive the member row key: {error}"))?;
        let stored: Option<String> = sqlx::query_scalar(
            "SELECT card FROM collab_space_members WHERE space_id = ? AND person_id = ?",
        )
        .bind(&space_hex)
        .bind(&person_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the member row card: {error}"))?;
        let card_text = published_card_text(stored.as_deref().unwrap_or_default(), own, card);
        let written = sqlx::query(
            "INSERT INTO collab_space_members
                 (space_id, person_id, name, hue, full_name, card, sync_key)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (space_id, person_id) DO UPDATE SET name = excluded.name,
                 hue = excluded.hue, full_name = excluded.full_name, card = excluded.card
             WHERE name IS NOT excluded.name OR hue IS NOT excluded.hue
                 OR full_name IS NOT excluded.full_name OR card IS NOT excluded.card",
        )
        .bind(&space_hex)
        .bind(&person_id)
        .bind(&name)
        .bind(hue)
        .bind(&full_name)
        .bind(&card_text)
        .bind(key.as_str())
        .execute(pool)
        .await
        .map_err(|error| format!("write the member row: {error}"))?;
        changed |= written.rows_affected() > 0;
    }
    Ok(changed)
}

/// The active shared spaces this device holds.
pub(super) async fn active_shared_spaces(pool: &SqlitePool) -> Result<Vec<SpaceId>, String> {
    let spaces: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT space_id FROM sync_spaces WHERE kind = 'shared' AND state = 'active'",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the shared spaces: {error}"))?;
    Ok(spaces
        .iter()
        .filter_map(|bytes| SpaceId::from_slice(bytes))
        .collect())
}

/// The caller's person key and profile name, refused without a person identity.
pub(super) async fn own_person<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<(PersonPublicKey, Option<String>), CollaborationError> {
    let identity = crate::contacts::identity::load_identity(app, pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))?;
    let name = crate::contacts::card::read_profile(app)
        .await
        .ok()
        .map(|profile| profile.display_name);
    Ok((identity.public_key, name))
}

/// Publishes this person's member rows from the current profile and, on a device holding the
/// person key, the current signed card. Without a vault, an identity, or a profile name there is
/// nothing to publish, and without a shared space nothing is signed.
pub(super) async fn reconcile_member_rows<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    let Ok(pool) = crate::contacts::contacts_pool(app).await else {
        return Ok(false);
    };
    if active_shared_spaces(&pool).await?.is_empty() {
        return Ok(false);
    }
    let Some(identity) = crate::contacts::identity::load_identity_row(&pool).await? else {
        return Ok(false);
    };
    let Ok(own) = PersonPublicKey::from_text(&identity.public_key) else {
        return Ok(false);
    };
    let Ok(profile) = crate::contacts::card::read_profile(app).await else {
        return Ok(false);
    };
    let card = signed_member_card(app, &pool).await;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    publish_member_rows(
        &pool,
        &own,
        &profile.display_name,
        &profile.full_name,
        card.as_ref(),
        now_ms,
    )
    .await
}

/// The current card signed for the member rows, or `None` on a device without the person key.
/// A key that cannot be read is logged, and the rows keep the card they hold.
async fn signed_member_card<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Option<SignedCard> {
    let identity = match crate::contacts::identity::load_identity(app, pool).await {
        Ok(Some(identity)) if identity.key.is_some() => identity,
        Ok(_) => return None,
        Err(error) => {
            eprintln!("collaboration: read the person key for the member card: {error}");
            return None;
        }
    };
    match crate::contacts::card::sign_local_card(app, &identity).await {
        Ok(card) => Some(card),
        Err(error) => {
            eprintln!("collaboration: sign the member card: {error:?}");
            None
        }
    }
}

pub(super) fn now_ms() -> i64 {
    crate::vault::now_utc().timestamp_millis()
}

/// How the scope is shared, its members with resolved people, and the invitations issued for
/// it.
#[tauri::command]
pub async fn collaboration_scope_access<R: Runtime>(
    app: AppHandle<R>,
    scope: ScopeRequest,
) -> Result<ScopeAccessView, CollaborationError> {
    let target = ScopeTarget::parse(&scope)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, name) = own_person(&app, &pool).await?;
    let now_ms = now_ms();
    let space = space_of_scope(&pool, target.kind, &target.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?
        .map(|found| found.space);
    let people = people_sources(&pool, name.map(|name| (own, name)), space, now_ms).await?;
    let view = access_view(
        &pool,
        &target,
        &own,
        &people,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        now_ms,
    )
    .await?;
    Ok(with_delivery(&app, &pool, space, &people, now_ms, view).await)
}

/// What sharing a scope shares, counted before or after it is shared.
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShareSummaryView {
    /// Notes pages under the scope root.
    pages: u64,
    /// Notes databases under the scope root.
    databases: u64,
    /// Distinct pages and databases outside the scope that its pages link to, mention, or
    /// relate to, which other members see as "No access".
    outside_links: u64,
    /// Project tasks under the scope root.
    tasks: u64,
    /// Chat channels under the scope root.
    channels: u64,
    /// Distinct managed asset files the scope's rows reference.
    files: u64,
    /// Total size of those files in bytes.
    asset_bytes: u64,
    /// Whether the count stopped at the engine's walk limit, so every count is a lower bound.
    capped: bool,
    /// For a project, the shares made earlier inside it and what sharing the whole project does
    /// to each, as [`EarlierShareEffect`] names it when nothing is kept separate.
    earlier_shares: Vec<EarlierShareView>,
}

/// What a share did: to each share made earlier inside a project, and how many Chat agents it
/// took off the project's tasks and person fields because the new space could not resolve them.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShareOutcomeView {
    /// The shares made earlier inside the project and what the share did to each.
    pub(super) earlier_shares: Vec<EarlierShareView>,
    /// How many agent entries the share removed from the project's tasks and person values.
    pub(super) removed_agents: u64,
}

/// One share made earlier inside a project, as the share summary and the share command name it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EarlierShareView {
    /// The kind of its root.
    kind: &'static str,
    /// The key of its root.
    root_key: String,
    /// The root's title.
    title: String,
    /// How many people other than the owner hold access to it.
    others: u64,
    /// What sharing the project does, or did, to it.
    effect: EarlierShareEffect,
}

/// What sharing the whole project does to one earlier share inside it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EarlierShareEffect {
    /// Sharing the project asks it to join, a prediction the share summary makes.
    Joins,
    /// The share command placed the request to join, and the anchor has not sequenced it yet.
    Requested,
    /// Its space follows the project: the project's people reach it, and its own people keep
    /// their access.
    Joined,
    /// The sharer keeps it to its own people.
    KeptSeparate,
    /// Another person owns it, so it stays as it is.
    NotOwner,
    /// Another device anchors it, so it stays as it is.
    AnchoredElsewhere,
    /// Shares of its own hang from it, so it stays as it is.
    HasChildSpaces,
    /// It could follow the project and does not: the share kept it separate, or the sync pass
    /// or the anchor refused the request, or never answered it.
    NotJoined,
}

impl EarlierShareView {
    fn of(share: &EarlierShare, effect: EarlierShareEffect) -> Self {
        Self {
            kind: share.kind.as_str(),
            root_key: share.root_key.clone(),
            title: share.title.clone(),
            others: share.others,
            effect,
        }
    }
}

/// The effect [`Adoption`] names before the share command asks the pass anything.
fn predicted_effect(adoption: Adoption) -> EarlierShareEffect {
    match adoption {
        Adoption::Inherit => EarlierShareEffect::Joins,
        Adoption::Restricted => EarlierShareEffect::KeptSeparate,
        Adoption::NotOwner => EarlierShareEffect::NotOwner,
        Adoption::AnchoredElsewhere => EarlierShareEffect::AnchoredElsewhere,
        Adoption::HasChildSpaces => EarlierShareEffect::HasChildSpaces,
    }
}

/// The earlier shares inside project `project_id` as `reader` sees them, with the effect of
/// sharing the project while keeping the shares in `keep_separate` to their own people.
async fn earlier_share_views(
    pool: &SqlitePool,
    project_id: &str,
    reader: &PersonPublicKey,
    keep_separate: &[(ScopeKind, String)],
) -> Result<Vec<EarlierShareView>, CollaborationError> {
    let shares = earlier_shares_in_project(pool, project_id, reader)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the earlier shares: {error}")))?;
    Ok(shares
        .iter()
        .map(|share| EarlierShareView::of(share, predicted_effect(share.adoption(keep_separate))))
        .collect())
}

/// A request naming one scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeOnlyRequest {
    scope: ScopeRequest,
}

/// Counts what sharing the scope would share, or shares now: its pages, databases, tasks,
/// channels, the managed files its rows reference, and the links that leave it, and for a
/// project the shares made earlier inside it.
#[tauri::command]
pub async fn collaboration_share_summary<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeOnlyRequest,
) -> Result<ShareSummaryView, CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let reader = crate::contacts::identity::load_identity_row(&pool)
        .await
        .map_err(CollaborationError::Failed)?
        .and_then(|identity| PersonPublicKey::from_text(&identity.public_key).ok());
    share_summary(&pool, &target, reader.as_ref()).await
}

/// The counts of [`collaboration_share_summary`], from the rows whose scope walk passes the
/// root, the same rows a share moves. A root the sync engine has not homed counts nothing. The
/// earlier shares of a project are read as `reader` sees them; without a person identity there
/// are none.
pub(super) async fn share_summary(
    pool: &SqlitePool,
    target: &ScopeTarget,
    reader: Option<&PersonPublicKey>,
) -> Result<ShareSummaryView, CollaborationError> {
    let earlier_shares = match (target.kind, reader) {
        (ScopeKind::Project, Some(reader)) => {
            earlier_share_views(pool, &target.root_key, reader, &[]).await?
        }
        _ => Vec::new(),
    };
    let root = target.root()?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let contents = Engine::vault()
        .scope_contents(&mut conn, &root)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the scope's rows: {error}")))?
        .unwrap_or_default();
    // The outside link count reads through the pool, which may hold this one connection.
    drop(conn);
    let keys = |table: &str| -> Vec<String> {
        contents
            .rows
            .iter()
            .filter(|(name, _)| *name == table)
            .map(|(_, key)| key.clone())
            .collect()
    };
    let count = |table: &str| keys(table).len() as u64;
    let pages = keys("notes_pages");
    let databases = keys("notes_databases");
    let outside_links =
        ganbaru_notes::links::backlinks::outside_link_targets(pool, &pages, &databases)
            .await
            .map_err(|error| CollaborationError::Failed(format!("count outside links: {error}")))?;
    Ok(ShareSummaryView {
        pages: pages.len() as u64,
        databases: databases.len() as u64,
        outside_links,
        tasks: count("project_tasks"),
        channels: count("chat_channels"),
        files: contents.assets.len() as u64,
        asset_bytes: contents
            .assets
            .iter()
            .map(|asset| u64::from(asset.byte_size()))
            .sum(),
        capped: contents.capped,
        earlier_shares,
    })
}

/// Proposes a new access for a member of the scope. The anchor applies it when it sequences
/// the proposal; the view changes once the log carries it.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_set_access<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeAccessRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let person = parse_person_key(&request.person_key)?;
    let capabilities = parse_capabilities(&request.capabilities)?;
    let now_ms = now_ms();
    let expires_at_ms = parse_access_end(request.access_ends_at.as_deref(), now_ms)?;
    set_access(&app, &target, &person, capabilities, expires_at_ms, now_ms).await
}

/// Proposes `capabilities` until `expires_at_ms` as the access of `person` in `target`.
#[cfg(desktop)]
pub(super) async fn set_access<R: Runtime>(
    app: &AppHandle<R>,
    target: &ScopeTarget,
    person: &PersonPublicKey,
    capabilities: Capabilities,
    expires_at_ms: Option<i64>,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(app).await?;
    let (own, _) = own_person(app, &pool).await?;
    let caller =
        require_capability(&pool, target, &own, Capabilities::MANAGE_MEMBERS, now_ms).await?;
    let entry = plan_set_access(&caller, person, capabilities, expires_at_ms)?;
    app.state::<SyncRuntime>()
        .request_space_proposal(caller.space, SpaceProposal::Sign(entry))?;
    emit_changed(app);
    Ok(())
}

/// Proposes removing a person from the scope, or the caller leaving it.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_remove_person<R: Runtime>(
    app: AppHandle<R>,
    request: ScopePersonRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let person = parse_person_key(&request.person_key)?;
    remove_person(&app, &target, &person, now_ms()).await
}

/// Proposes removing `person` from `target`, handing over or leaving the caller's channels
/// first when the caller removes themselves.
#[cfg(desktop)]
pub(super) async fn remove_person<R: Runtime>(
    app: &AppHandle<R>,
    target: &ScopeTarget,
    person: &PersonPublicKey,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(app).await?;
    let (own, _) = own_person(app, &pool).await?;
    let caller = require_capability(&pool, target, &own, Capabilities::NONE, now_ms).await?;
    if *person == own {
        if target.kind == ScopeKind::ChatChannel
            && space_standing(&pool, &caller.space).await?.child_membership
                == Some(SpaceMembership::Explicit)
        {
            return super::channel_admins::leave_channel(app, &caller, None).await;
        }
        super::channel_admins::hand_over_channels(app, &pool, &caller.space, &own, &[]).await?;
    }
    let entry = plan_remove(&caller, person)?;
    app.state::<SyncRuntime>()
        .request_space_proposal(caller.space, SpaceProposal::Sign(entry))?;
    emit_changed(app);
    Ok(())
}

/// Withdraws a pending invitation issued for the scope: the ledger marks it revoked, so its
/// acceptance is refused, and the removal of the invitee's admission is proposed.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_withdraw_invitation<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeInvitationRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let id = parse_invitation_id(&request.id)?;
    let now_ms = now_ms();
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = own_person(&app, &pool).await?;
    let caller =
        require_capability(&pool, &target, &own, Capabilities::MANAGE_MEMBERS, now_ms).await?;
    let mut records = records_store::load(&pool).await?;
    let vault_id = crate::vault::active_vault_id(&app)?;
    let (device, _) = crate::sync::accepting_device_keys(&app, &vault_id).await?;
    let remove = plan_withdraw(&mut records, &id, caller.space, &device, now_ms)?;
    withdraw(
        &pool,
        app.state::<SyncRuntime>().inner(),
        caller.space,
        &records,
        remove,
    )
    .await?;
    emit_changed(&app);
    Ok(())
}

/// Places the removal of a withdrawn invitee in the space's outbox, then saves the `records`
/// that hold the invitation revoked. The removal comes first: once the revoked record is saved
/// the invitation no longer counts as pending, so a restart between the two must not leave the
/// invitee admitted with nothing proposing their removal. A crash before the save leaves the
/// invitation pending with its removal queued, and withdrawing again finds the removal already
/// in the outbox.
#[cfg(desktop)]
pub(super) async fn withdraw(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    space: SpaceId,
    records: &CollaborationRecords,
    remove: SignedProposal,
) -> Result<(), CollaborationError> {
    place_proposal(
        runtime,
        space,
        SpaceProposal::Signed(remove),
        "queue the removal",
        PASS_ANSWER_TIMEOUT,
    )
    .await?;
    records_store::save(pool, records).await?;
    Ok(())
}

/// Revokes the pending invitation `id` issued for `space` in `records` and returns the signed
/// removal of its invitee. Refuses an unknown invitation, one for another space, and one that
/// is no longer pending.
pub(super) fn plan_withdraw(
    records: &mut CollaborationRecords,
    id: &InvitationId,
    space: SpaceId,
    device: &DeviceKeyPair,
    now_ms: i64,
) -> Result<SignedProposal, CollaborationError> {
    let issued = records
        .ledger
        .get(id)
        .ok_or_else(|| CollaborationError::Refused("unknown invitation".to_string()))?;
    if issued.invitation.invitation.charter.charter.space != space {
        return Err(CollaborationError::Refused(
            "the invitation is for another scope".to_string(),
        ));
    }
    records
        .ledger
        .revoke(id, device, now_ms)
        .map(|revocation| revocation.remove)
        .map_err(|error| CollaborationError::Refused(error.to_string()))
}

/// Shares a scope as a new space anchored by this device. Founding is decided by the shareable
/// scope kinds, so a closed kind is refused before anything of the scope is written; only sync
/// may be on by then. A scope whose root lives in a shared space becomes a child space of it when the
/// [`ChildSpaces`] switch is open, as the released one is. Sharing a project brings in the
/// shares made earlier inside it, except those named in `keep_separate`, and returns what it did
/// to each and how many Chat agents it took off the project because the space cannot resolve them.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_share<R: Runtime>(
    app: AppHandle<R>,
    scope: ScopeRequest,
    keep_separate: Option<Vec<ScopeRequest>>,
) -> Result<ShareOutcomeView, CollaborationError> {
    let target = ScopeTarget::parse(&scope)?;
    let keep_separate = parse_keep_separate(keep_separate.as_deref().unwrap_or_default())?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = own_person(&app, &pool).await?;
    super::ensure_syncing(&app).await?;
    let shared = share_keeping_separate(
        &pool,
        app.state::<SyncRuntime>().inner(),
        &target,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        &keep_separate,
    )
    .await;
    emit_changed(&app);
    shared
}

/// The earlier shares a project share keeps to their own people, refusing more than a project
/// lists and any scope that does not parse.
fn parse_keep_separate(
    requests: &[ScopeRequest],
) -> Result<Vec<(ScopeKind, String)>, CollaborationError> {
    if requests.len() > MAX_EARLIER_SHARES {
        return Err(CollaborationError::InvalidRequest(
            "too many shares to keep separate".to_string(),
        ));
    }
    requests
        .iter()
        .map(|request| ScopeTarget::parse(request).map(|target| (target.kind, target.root_key)))
        .collect()
}

/// [`share_keeping_separate`] that brings every earlier share of a project in.
#[cfg(all(desktop, test))]
pub(super) async fn share(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    target: &ScopeTarget,
    caller: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
) -> Result<Vec<EarlierShareView>, CollaborationError> {
    share_keeping_separate(pool, runtime, target, caller, scopes, child_spaces, &[])
        .await
        .map(|outcome| outcome.earlier_shares)
}

/// The share: a kind the build does not open is not shareable and a scope that already belongs
/// to a space is refused, both before anything is asked. A root in the personal space founds a
/// top-level space; a root in a shared space founds an `inherit` child of it when
/// `child_spaces` is open, see [`found_child`]. The coordinator's sync pass founds the space,
/// refusing a root whose rows its baseline cannot restate.
///
/// A project carries its Chat agents into the space, forgets its Calendar event activity, and
/// adopts its task history that names no actor before the pass is asked, see
/// [`carry_agents_into_space`], [`forget_event_activity`], and [`adopt_unattributed_activity`].
/// The pass publishes the carried agents once it founds the space, before its baseline, see
/// [`super::agent_grants::publish_founded_project_agents`], which the command repeats in case that
/// failed. Once founded, the command asks each earlier share inside the project to follow it,
/// see [`adopt_earlier_shares`]. A founding the pass refuses afterwards leaves the agents carried
/// under their published ids, which a later share keeps and publishes, the activity forgotten,
/// and the history adopted.
#[cfg(desktop)]
pub(super) async fn share_keeping_separate(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    target: &ScopeTarget,
    caller: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    keep_separate: &[(ScopeKind, String)],
) -> Result<ShareOutcomeView, CollaborationError> {
    let root = unshared_root(pool, target, scopes).await?;
    match founding(pool, &root, caller, child_spaces, now_ms()).await? {
        Err(block) => Err(block.refusal()),
        Ok(None) => {
            let project = (target.kind == ScopeKind::Project).then_some(target.root_key.as_str());
            let mut removed_agents = 0;
            if let Some(project) = project {
                removed_agents = carry_agents_into_space(pool, project, caller).await?;
                forget_event_activity(pool, project).await?;
                adopt_unattributed_activity(pool, project, caller).await?;
            }
            let founded = runtime.request_shared_space(root)?;
            let charter = pass_answer(founded, "found the shared space").await?;
            publish_context(pool, &charter).await;
            await_bound(pool, target).await?;
            let Some(project) = project else {
                return Ok(ShareOutcomeView::default());
            };
            if let Err(error) = super::agent_grants::publish_founded_project_agents(
                pool,
                &charter.charter.space,
                caller,
                project,
            )
            .await
            {
                eprintln!("collaboration: publish the shared project's agents: {error:?}");
            }
            let earlier_shares = adopt_earlier_shares(
                pool,
                runtime,
                charter.charter.space,
                project,
                caller,
                keep_separate,
            )
            .await?;
            Ok(ShareOutcomeView {
                earlier_shares,
                removed_agents,
            })
        }
        Ok(Some(parent)) => {
            found_child(
                pool,
                runtime,
                root,
                &parent,
                SpaceMembership::Inherit,
                child_spaces,
            )
            .await?;
            await_bound(pool, target).await?;
            Ok(ShareOutcomeView::default())
        }
    }
}

/// Carries the Chat agents of project `project_id` into the space its share founds: the agents
/// of `caller` on its roster that the space publishes keep being named under their published
/// ids, and the others are taken off its tasks and person values, each removal recorded in task
/// history. Returns how many entries it took off.
#[cfg(desktop)]
async fn carry_agents_into_space(
    pool: &SqlitePool,
    project_id: &str,
    caller: &PersonPublicKey,
) -> Result<u64, CollaborationError> {
    let published = super::agent_grants::roster_agents_to_publish(pool, caller, project_id).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    ganbaru_projects::carry_agents_into_space(
        &mut conn,
        project_id,
        &caller.contact_id(),
        &published,
    )
    .await
    .map_err(|error| CollaborationError::Failed(format!("carry the project's agents: {error}")))
}

/// Forgets the Calendar event activity of the tasks of project `project_id`, which names
/// personal events. The Projects manifest already keeps those rows out of every space wherever
/// and whenever they are written; forgetting them here drops this device's copy too, so a shared
/// project's history reads the same on every device.
#[cfg(desktop)]
async fn forget_event_activity(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<(), CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    ganbaru_projects::forget_event_activity(&mut conn, project_id)
        .await
        .map(|_| ())
        .map_err(|error| CollaborationError::Failed(format!("forget event activity: {error}")))
}

/// Records the caller as the actor of the task history of project `project_id` that names no
/// actor, written before this vault had a person identity, so the space baseline can restate it.
#[cfg(desktop)]
async fn adopt_unattributed_activity(
    pool: &SqlitePool,
    project_id: &str,
    caller: &PersonPublicKey,
) -> Result<(), CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    ganbaru_projects::adopt_unattributed_activity(&mut conn, project_id, &caller.contact_id())
        .await
        .map(|_| ())
        .map_err(|error| {
            CollaborationError::Failed(format!("adopt unattributed activity: {error}"))
        })
}

/// Asks the pass of each earlier share inside project `project_id` that the caller owns and this
/// device anchors to make it an `inherit` child of `project_space`, except those named in
/// `keep_separate`, and returns what happened to each. Every entry is requested at once and
/// the whole adoption waits at most [`PASS_ANSWER_TIMEOUT`]. A placed entry still waits for the
/// anchor to sequence it, which refuses one whose owner, depth, or parent no longer fits, so a
/// share counts as joined only once its space parent link names the project space, and as
/// requested while the link has not arrived within [`ADOPTION_LINK_WAIT`]. A share that stays
/// separate keeps its own people, so a guest of one share never reaches the project.
#[cfg(desktop)]
async fn adopt_earlier_shares(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    project_space: SpaceId,
    project_id: &str,
    caller: &PersonPublicKey,
    keep_separate: &[(ScopeKind, String)],
) -> Result<Vec<EarlierShareView>, CollaborationError> {
    const WHAT: &str = "bring an earlier share into the project";
    let deadline = tokio::time::Instant::now() + PASS_ANSWER_TIMEOUT;
    let shares = earlier_shares_in_project(pool, project_id, caller)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the earlier shares: {error}")))?;
    let proposal = SpaceProposal::Sign(Entry::SpaceParent(SpaceParent {
        parent: project_space,
        membership: SpaceMembership::Inherit,
    }));
    // Each share's request, or the effect it ends with when none is made.
    let requests: Vec<_> = shares
        .iter()
        .map(|share| match share.adoption(keep_separate) {
            Adoption::Inherit => runtime
                .request_space_proposal(share.space, proposal.clone())
                .map_err(|error| {
                    eprintln!("collaboration: earlier share {}: {error}", share.root_key);
                    EarlierShareEffect::NotJoined
                }),
            other => Err(predicted_effect(other)),
        })
        .collect();
    let mut effects = Vec::with_capacity(shares.len());
    for (share, request) in shares.iter().zip(requests) {
        let effect = match request {
            Err(effect) => effect,
            Ok(receiver) => {
                let wait = deadline.saturating_duration_since(tokio::time::Instant::now());
                match placement_answer(runtime, share.space, &proposal, receiver, WHAT, wait).await
                {
                    Ok(()) => EarlierShareEffect::Requested,
                    Err(error) => {
                        eprintln!("collaboration: earlier share {}: {error:?}", share.root_key);
                        EarlierShareEffect::NotJoined
                    }
                }
            }
        };
        effects.push(effect);
    }
    let link_deadline = deadline.min(tokio::time::Instant::now() + ADOPTION_LINK_WAIT);
    loop {
        for (share, effect) in shares.iter().zip(effects.iter_mut()) {
            if *effect == EarlierShareEffect::Requested
                && joined_project(pool, share.space, project_space).await?
            {
                *effect = EarlierShareEffect::Joined;
            }
        }
        let waiting = effects.contains(&EarlierShareEffect::Requested);
        if !waiting || tokio::time::Instant::now() >= link_deadline {
            break;
        }
        tokio::time::sleep_until(
            link_deadline.min(tokio::time::Instant::now() + ADOPTION_LINK_POLL),
        )
        .await;
    }
    Ok(shares
        .iter()
        .zip(effects)
        .map(|(share, effect)| EarlierShareView::of(share, effect))
        .collect())
}

/// How long a project share waits, once its earlier shares' entries are placed, for the anchor
/// to sequence them. The anchoring device sequences its own entries in the pass that placed them,
/// so this covers that pass, and a share still unlinked after it reads as requested.
#[cfg(desktop)]
const ADOPTION_LINK_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How often a project share reads the earlier shares' links while it waits for them.
#[cfg(desktop)]
const ADOPTION_LINK_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// Whether the space parent link the selected chain of `space` sequenced names `project_space`,
/// the one sign that an earlier share follows the project. A space this vault holds no charter
/// for has no link.
async fn joined_project(
    pool: &SqlitePool,
    space: SpaceId,
    project_space: SpaceId,
) -> Result<bool, CollaborationError> {
    Ok(space_parent_link(pool, space)
        .await?
        .is_some_and(|link| link.parent == project_space))
}

/// Whether the private channel `space` is frozen: its owner left the project and no admin
/// remains whose desktop could take its anchor, so nobody can be added or removed.
async fn channel_frozen(pool: &SqlitePool, space: SpaceId) -> Result<bool, CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let Some(charter) = ganbaru_sync::local::installed_charter(&mut conn, space)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the space charter: {error}")))?
    else {
        return Ok(false);
    };
    let ctx = SpaceContext {
        space,
        person_key: charter.charter.founder,
    };
    let admins = Engine::vault()
        .channel_admins(&mut conn, &ctx)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the channel admins: {error}")))?;
    Ok(admins.is_some_and(|admins| admins.orphaned && admins.successor.is_none()))
}
/// The space parent link the selected chain of `space` sequenced, or `None` for a space this
/// vault holds no charter for or whose log links it to no parent.
async fn space_parent_link(
    pool: &SqlitePool,
    space: SpaceId,
) -> Result<Option<SpaceParent>, CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let Some(charter) = ganbaru_sync::local::installed_charter(&mut conn, space)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the space charter: {error}")))?
    else {
        return Ok(None);
    };
    let ctx = SpaceContext {
        space,
        person_key: charter.charter.founder,
    };
    Engine::vault()
        .space_parent(&mut conn, &ctx)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the space log: {error}")))
}

/// The earlier shares inside the shared project `project_id`, whose space is `project_space`,
/// with what its share did to each as the space logs now say: joined when the share's sequenced
/// parent link names the project space, and otherwise the reason it stays as it is, which for a
/// share the caller could have brought in is that it has not joined.
async fn shared_project_earlier_shares(
    pool: &SqlitePool,
    project_space: SpaceId,
    project_id: &str,
    caller: &PersonPublicKey,
) -> Result<Vec<EarlierShareView>, CollaborationError> {
    let shares = earlier_shares_in_project(pool, project_id, caller)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the earlier shares: {error}")))?;
    let mut views = Vec::with_capacity(shares.len());
    for share in &shares {
        let effect = if joined_project(pool, share.space, project_space).await? {
            EarlierShareEffect::Joined
        } else {
            match share.adoption(&[]) {
                Adoption::Inherit => EarlierShareEffect::NotJoined,
                other => predicted_effect(other),
            }
        };
        views.push(EarlierShareView::of(share, effect));
    }
    Ok(views)
}

/// A request to bring one earlier share into the shared project that holds it.
#[cfg(desktop)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdoptEarlierShareRequest {
    project: ScopeRequest,
    share: ScopeRequest,
}

/// Asks again for one earlier share inside a shared project to follow it, after the share of
/// the project kept it separate or its join was refused or never answered. Only the project's
/// owner asks, and a share that has joined or cannot join is answered with its effect as the
/// space logs say, without asking anything.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_adopt_earlier_share<R: Runtime>(
    app: AppHandle<R>,
    request: AdoptEarlierShareRequest,
) -> Result<EarlierShareView, CollaborationError> {
    let project = ScopeTarget::parse(&request.project)?;
    let share = ScopeTarget::parse(&request.share)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = own_person(&app, &pool).await?;
    let adopted = adopt_earlier_share(
        &pool,
        app.state::<SyncRuntime>().inner(),
        &project,
        &share,
        &own,
    )
    .await;
    emit_changed(&app);
    adopted
}

/// [`collaboration_adopt_earlier_share`] once the request parses: the earlier share `share`
/// of project `project` is asked to join through [`adopt_earlier_shares`] with every other
/// earlier share kept out of the request.
#[cfg(desktop)]
pub(super) async fn adopt_earlier_share(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    project: &ScopeTarget,
    share: &ScopeTarget,
    caller: &PersonPublicKey,
) -> Result<EarlierShareView, CollaborationError> {
    if project.kind != ScopeKind::Project {
        return Err(CollaborationError::InvalidRequest(
            "only a project brings earlier shares in".to_string(),
        ));
    }
    let standing = require_capability(pool, project, caller, Capabilities::NONE, now_ms()).await?;
    if !standing.is_owner() {
        return Err(CollaborationError::NotPermitted(
            "only the project's owner brings an earlier share in".to_string(),
        ));
    }
    let current =
        shared_project_earlier_shares(pool, standing.space, &project.root_key, caller).await?;
    let matches = |view: &EarlierShareView| {
        view.kind == share.kind.as_str() && view.root_key == share.root_key
    };
    let Some(found) = current.iter().find(|view| matches(view)) else {
        return Err(CollaborationError::InvalidRequest(
            "the share is not an earlier share of the project".to_string(),
        ));
    };
    if found.effect != EarlierShareEffect::NotJoined {
        return Ok(found.clone());
    }
    let others: Vec<(ScopeKind, String)> = current
        .iter()
        .filter(|view| !matches(view))
        .filter_map(|view| {
            ScopeKind::from_name(view.kind).map(|kind| (kind, view.root_key.clone()))
        })
        .collect();
    let adopted = adopt_earlier_shares(
        pool,
        runtime,
        standing.space,
        &project.root_key,
        caller,
        &others,
    )
    .await?;
    adopted
        .into_iter()
        .find(matches)
        .ok_or_else(|| CollaborationError::Failed("the earlier share left the project".to_string()))
}

/// Why the private scope `target` cannot be shared from this build and device, checked in the
/// order the share command meets them: a kind the build does not open, a phone, and then the
/// founding checks of [`founding`]. `None` when the share can start here.
async fn share_block(
    pool: &SqlitePool,
    target: &ScopeTarget,
    caller: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<Option<ShareBlock>, CollaborationError> {
    if !scopes.allows(target.kind) {
        return Ok(Some(ShareBlock::NotShareable));
    }
    if cfg!(mobile) {
        return Ok(Some(ShareBlock::DesktopOnly));
    }
    let root = target.root()?;
    Ok(founding(pool, &root, caller, child_spaces, now_ms)
        .await?
        .err())
}

/// Where an unshared `root` would be founded: `Ok(None)` for a top-level space when it lives in
/// the personal space, or the shared space it would become a child of. A child space is an
/// entry the parent's anchor signs with the parent's admin key, so founding one needs an open
/// `child_spaces` switch, a caller who owns the parent and holds the manage space capability
/// there, and this device anchoring the parent; the replica also refuses a founder other than the
/// parent's owner (`crates/ganbaru-sync-replica/src/service/space_pass/founding.rs`,
/// `bind_log`). A conversation outside a shared space is not shareable. A parent that is closed
/// shares nothing new, and a scope holding rows other people created stays in its parent, see
/// [`holds_others_rows`]. Each failed check is the
/// [`ShareBlock`] the access view reports and the share command refuses with.
async fn founding(
    pool: &SqlitePool,
    root: &ScopeRoot,
    caller: &PersonPublicKey,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<Result<Option<SharedParent>, ShareBlock>, CollaborationError> {
    let parent = match shared_parent(pool, root).await {
        // A conversation is shared only as a child of the shared project it lives in; a
        // personal one founded alone would hand a contact a conversation with no project.
        Ok(None) if root.kind == ScopeKind::ChatConversation => {
            return Ok(Err(ShareBlock::NotShareable));
        }
        Ok(None) => return Ok(Ok(None)),
        Ok(Some(parent)) => parent,
        Err(CollaborationError::Refused(_)) => return Ok(Err(ShareBlock::NotShareable)),
        Err(error) => return Err(error),
    };
    if let Some(block) = parent_block(pool, &parent, caller, child_spaces, now_ms).await? {
        return Ok(Err(block));
    }
    if holds_others_rows(pool, &parent.space, root, caller).await? {
        return Ok(Err(ShareBlock::HoldsOthersRows));
    }
    Ok(Ok(Some(parent)))
}

/// Why `caller` cannot found a child space of `parent` from this device, see [`founding`]:
/// the `child_spaces` switch, the caller's ownership and manage space capability there, and
/// this device anchoring the parent. `None` when every check passes.
async fn parent_block(
    pool: &SqlitePool,
    parent: &SharedParent,
    caller: &PersonPublicKey,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<Option<ShareBlock>, CollaborationError> {
    if !child_spaces.is_open() {
        return Ok(Some(ShareBlock::ChildSpacesClosed));
    }
    match require_capability(
        pool,
        &parent.scope,
        caller,
        Capabilities::MANAGE_SPACE,
        now_ms,
    )
    .await
    {
        Ok(standing) if standing.is_owner() => {}
        Ok(_) | Err(CollaborationError::NotPermitted(_) | CollaborationError::NotShared(_)) => {
            return Ok(Some(ShareBlock::NotParentOwner));
        }
        Err(error) => return Err(error),
    }
    if !anchors_space(pool, &parent.space).await? {
        return Ok(Some(ShareBlock::ParentAnchoredElsewhere));
    }
    Ok(None)
}

/// Why `caller` cannot start a private conversation needing `needed` in `parent` from this
/// device: the `child_spaces` switch, then an active membership there that grants `needed`,
/// refused with [`CollaborationError::NotPermitted`] otherwise. Any such member founds the
/// private conversation from their own desktop, which anchors it. `None` when both pass.
pub(super) async fn member_block(
    pool: &SqlitePool,
    parent: &SharedParent,
    caller: &PersonPublicKey,
    needed: Capabilities,
    child_spaces: ChildSpaces,
    now_ms: i64,
) -> Result<Option<ShareBlock>, CollaborationError> {
    if !child_spaces.is_open() {
        return Ok(Some(ShareBlock::ChildSpacesClosed));
    }
    require_capability(pool, &parent.scope, caller, needed, now_ms).await?;
    Ok(None)
}

/// Whether a share of `root` out of the shared space `parent` by `caller` would move a row its
/// baseline could not restate: a row another person or an agent created, or one naming such a
/// row. Restating those rows under a new space's log is not built, so the share is refused
/// instead of leaving them behind in the parent.
async fn holds_others_rows(
    pool: &SqlitePool,
    parent: &SpaceId,
    root: &ScopeRoot,
    caller: &PersonPublicKey,
) -> Result<bool, CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let rows = Engine::vault()
        .unrestatable_rows(&mut conn, *parent, root, caller)
        .await
        .map_err(|error| {
            CollaborationError::Failed(format!("read the rows the share would move: {error}"))
        })?;
    Ok(!rows.is_empty())
}

/// The root of `target` once checked shareable: a kind the build does not open is
/// [`NotShareable`], and a scope that already belongs to a space is refused.
///
/// [`NotShareable`]: CollaborationError::NotShareable
async fn unshared_root(
    pool: &SqlitePool,
    target: &ScopeTarget,
    scopes: &ShareableScopes,
) -> Result<ScopeRoot, CollaborationError> {
    if !scopes.allows(target.kind) {
        return Err(CollaborationError::NotShareable(format!(
            "{} scopes cannot be shared in this build",
            target.kind.as_str()
        )));
    }
    if space_of_scope(pool, target.kind, &target.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?
        .is_some()
    {
        return Err(CollaborationError::Refused(
            "the scope is already shared".to_string(),
        ));
    }
    target.root()
}

/// The shared space a scope's root row lives in, with that space's own scope, read from the
/// sync engine's merge state. `None` when the root lives in the personal space or the engine
/// has not homed it yet.
pub(super) struct SharedParent {
    pub(super) space: SpaceId,
    scope: ScopeTarget,
}

/// Where `root` lives when that is an active shared space this vault holds. A shared space
/// that is closed is [`Refused`].
///
/// [`Refused`]: CollaborationError::Refused
pub(super) async fn shared_parent(
    pool: &SqlitePool,
    root: &ScopeRoot,
) -> Result<Option<SharedParent>, CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let home = Engine::vault()
        .root_home(&mut conn, root)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the scope's home: {error}")))?;
    drop(conn);
    let Some(space) = home else { return Ok(None) };
    let shared: Option<String> =
        sqlx::query_scalar("SELECT state FROM sync_spaces WHERE space_id = ? AND kind = 'shared'")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                CollaborationError::Failed(format!("read the scope's space: {error}"))
            })?;
    match shared.as_deref() {
        None => return Ok(None),
        Some("active") => {}
        Some(_) => {
            return Err(CollaborationError::Refused(
                "the shared space the scope lives in is closed".to_string(),
            ));
        }
    }
    let (kind, root_key) = ganbaru_collaboration::scope_of_space(pool, &space)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?
        .ok_or_else(|| {
            CollaborationError::Failed("the shared space the scope lives in has no root".into())
        })?;
    Ok(Some(SharedParent {
        space,
        scope: ScopeTarget { kind, root_key },
    }))
}

/// Founds `root` as a child space of `parent` with `membership`, once [`founding`] or
/// [`parent_block`] passed it, and returns the child's charter.
#[cfg(desktop)]
pub(super) async fn found_child(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    root: ScopeRoot,
    parent: &SharedParent,
    membership: SpaceMembership,
    child_spaces: ChildSpaces,
) -> Result<SignedCharter, CollaborationError> {
    let founded = runtime.request_child_space(root, parent.space, membership, child_spaces)?;
    let charter = pass_answer(founded, "found the child space").await?;
    publish_context(pool, &charter).await;
    Ok(charter)
}

/// Waits until the bind of a scope just founded applied here, so a command that follows the
/// share, such as its first invitation, finds the scope shared. The pass that founds a space
/// only reserves its root, and a later pass applies the bind. A scope still pending after
/// [`BIND_WAIT`] is left to finish on its own, and its access view says so.
#[cfg(desktop)]
async fn await_bound(pool: &SqlitePool, target: &ScopeTarget) -> Result<(), CollaborationError> {
    let deadline = tokio::time::Instant::now() + BIND_WAIT;
    loop {
        let pending = space_of_scope(pool, target.kind, &target.root_key)
            .await
            .map_err(|error| CollaborationError::Failed(error.to_string()))?
            .is_none_or(|found| found.state == ScopeState::Pending);
        if !pending || tokio::time::Instant::now() >= deadline {
            return Ok(());
        }
        tokio::time::sleep(BIND_POLL).await;
    }
}

/// How long a founding command waits for the bind of its root to apply.
#[cfg(desktop)]
const BIND_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// How often a founding command reads the scope while it waits for the bind.
#[cfg(desktop)]
const BIND_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// Publishes the context of a space just founded. The space exists either way; a context the
/// write misses follows on the next pass.
#[cfg(desktop)]
async fn publish_context(pool: &SqlitePool, charter: &SignedCharter) {
    if let Err(error) =
        super::scope_context::publish_space_context(pool, &charter.charter.space).await
    {
        eprintln!("collaboration: scope context of the shared space: {error}");
    }
}

/// Makes a scope inside a shared space restricted, so only the people its own list names reach
/// it, or back to following the parent's members. A scope that is not yet a child space would
/// be founded as one with the requested membership, which no build does yet: see
/// [`ChildSpaces`]. Returns the scope access afterwards.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_set_restricted<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeRestrictedRequest,
) -> Result<ScopeAccessView, CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, name) = own_person(&app, &pool).await?;
    let changed = set_restricted(
        &pool,
        app.state::<SyncRuntime>().inner(),
        &target,
        request.restricted,
        &own,
        &ShareableScopes::released(),
        ChildSpaces::released(),
    )
    .await;
    emit_changed(&app);
    changed?;
    let now_ms = now_ms();
    let space = space_of_scope(&pool, target.kind, &target.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?
        .map(|found| found.space);
    let people = people_sources(&pool, name.map(|name| (own, name)), space, now_ms).await?;
    let view = access_view(
        &pool,
        &target,
        &own,
        &people,
        &ShareableScopes::released(),
        ChildSpaces::released(),
        now_ms,
    )
    .await?;
    Ok(with_delivery(&app, &pool, space, &people, now_ms, view).await)
}

/// A request to make a scope restricted or have it follow its parent's members.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeRestrictedRequest {
    scope: ScopeRequest,
    restricted: bool,
}

/// The membership change: a scope already a child space in the requested mode is left as it
/// is, a child space in the other mode is [`MembershipFixed`], and a top-level shared space or
/// a scope in no shared space is [`NotChildSpace`]. A scope inside a shared space that is not
/// yet a space of its own is founded as a child with the requested membership when
/// `child_spaces` is open, and is [`ChildSpacesClosed`] otherwise.
///
/// [`MembershipFixed`]: CollaborationError::MembershipFixed
/// [`NotChildSpace`]: CollaborationError::NotChildSpace
/// [`ChildSpacesClosed`]: CollaborationError::ChildSpacesClosed
#[cfg(desktop)]
pub(super) async fn set_restricted(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    target: &ScopeTarget,
    restricted: bool,
    caller: &PersonPublicKey,
    scopes: &ShareableScopes,
    child_spaces: ChildSpaces,
) -> Result<(), CollaborationError> {
    let wanted = if restricted {
        SpaceMembership::Explicit
    } else {
        SpaceMembership::Inherit
    };
    let found = space_of_scope(pool, target.kind, &target.root_key)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    if let Some(found) = found {
        if found.state == ScopeState::Pending {
            return Err(CollaborationError::Refused(
                "the scope is still being shared".to_string(),
            ));
        }
        require_capability(pool, target, caller, Capabilities::MANAGE_SPACE, now_ms()).await?;
        let standing = space_standing(pool, &found.space).await?;
        let Some(membership) = standing.child_membership else {
            return Err(CollaborationError::NotChildSpace(
                "a top-level shared space has no parent to follow".to_string(),
            ));
        };
        if membership == wanted {
            return Ok(());
        }
        // `check_parent` in crates/ganbaru-sync/src/authorization.rs refuses a second parent
        // entry and a second bind of a root is refused as taken, so a child space keeps the
        // membership its founding entry carries.
        return Err(CollaborationError::MembershipFixed(
            "a space inside a shared space keeps the membership it was founded with".to_string(),
        ));
    }
    let root = unshared_root(pool, target, scopes).await?;
    match founding(pool, &root, caller, child_spaces, now_ms()).await? {
        Err(block) => Err(block.refusal()),
        Ok(None) => Err(CollaborationError::NotChildSpace(
            "the scope does not live in a shared space".to_string(),
        )),
        Ok(Some(parent)) => {
            found_child(pool, runtime, root, &parent, wanted, child_spaces).await?;
            await_bound(pool, target).await
        }
    }
}

/// How a held space sits in the space tree, as this device records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SpaceStanding {
    /// The membership of a child space, `None` for a top-level space.
    pub child_membership: Option<SpaceMembership>,
    /// Whether this device anchors the space.
    pub anchored_here: bool,
}

/// The standing of `space` in this vault: whether its parent is itself a shared space, or its
/// own log adopted it into one while it stays open, and whether this device anchors it. A space
/// this device does not record stands as top-level and anchored elsewhere.
pub(super) async fn space_standing(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<SpaceStanding, CollaborationError> {
    let row = sqlx::query(
        "SELECT s.membership,
                parent.kind = 'shared' AS nested,
                s.state = 'active' AS active,
                s.state = 'active' AND s.anchor_device_id IS NOT NULL
                    AND s.anchor_device_id = s.local_device_id AS anchors
         FROM sync_spaces s
         LEFT JOIN sync_spaces parent ON parent.space_id = s.parent_space_id
         WHERE s.space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("read the space standing: {error}")))?;
    let Some(row) = row else {
        return Ok(SpaceStanding {
            child_membership: None,
            anchored_here: false,
        });
    };
    let nested = row.get::<Option<bool>, _>("nested").unwrap_or(false);
    let child_membership = match (nested, row.get::<String, _>("membership").as_str()) {
        (false, _) if row.get::<bool, _>("active") => space_parent_link(pool, *space)
            .await?
            .map(|link| link.membership),
        (false, _) => None,
        (true, "inherit") => Some(SpaceMembership::Inherit),
        (true, "explicit") => Some(SpaceMembership::Explicit),
        (true, other) => {
            return Err(CollaborationError::Failed(format!(
                "a space records an unknown membership {other:?}"
            )));
        }
    };
    Ok(SpaceStanding {
        child_membership,
        anchored_here: row.get("anchors"),
    })
}

/// Waits for the sync pass to answer a request: the pass's own refusal is [`Refused`], and a
/// pass that never answers in [`PASS_ANSWER_TIMEOUT`] fails.
///
/// [`Refused`]: CollaborationError::Refused
async fn pass_answer<T>(
    receiver: tokio::sync::oneshot::Receiver<Result<T, String>>,
    what: &str,
) -> Result<T, CollaborationError> {
    match tokio::time::timeout(PASS_ANSWER_TIMEOUT, receiver).await {
        Ok(answer) => answer_of(answer, what),
        Err(_) => Err(not_answered(what)),
    }
}

/// Asks the pass of `space` to place `proposal` and waits up to `wait` for its answer, like
/// [`pass_answer`]. A command that gives up must leave nothing behind that the pass could still
/// place, since it saves no record of the proposal: past `wait` it cancels the queued request,
/// and while a pass holds the request it keeps waiting for that pass's answer, trying the
/// cancel again every [`PROPOSAL_CANCEL_RETRY`] in case a failed pass returned it to the queue.
#[cfg(desktop)]
pub(super) async fn place_proposal(
    runtime: &SyncRuntime,
    space: SpaceId,
    proposal: SpaceProposal,
    what: &str,
    wait: std::time::Duration,
) -> Result<(), CollaborationError> {
    let receiver = runtime.request_space_proposal(space, proposal.clone())?;
    placement_answer(runtime, space, &proposal, receiver, what, wait).await
}

/// The answer to a proposal already requested of the pass of `space`, as [`place_proposal`]
/// waits for it.
#[cfg(desktop)]
async fn placement_answer(
    runtime: &SyncRuntime,
    space: SpaceId,
    proposal: &SpaceProposal,
    mut receiver: tokio::sync::oneshot::Receiver<Result<(), String>>,
    what: &str,
    wait: std::time::Duration,
) -> Result<(), CollaborationError> {
    let mut limit = wait;
    loop {
        if let Ok(answer) = tokio::time::timeout(limit, &mut receiver).await {
            return answer_of(answer, what);
        }
        if runtime.cancel_space_proposal(space, proposal)? {
            return Err(not_answered(what));
        }
        limit = PROPOSAL_CANCEL_RETRY;
    }
}

/// The result of a pass answer that arrived: the pass's own refusal is [`Refused`].
///
/// [`Refused`]: CollaborationError::Refused
fn answer_of<T>(
    answer: Result<Result<T, String>, tokio::sync::oneshot::error::RecvError>,
    what: &str,
) -> Result<T, CollaborationError> {
    match answer {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(reason)) => Err(CollaborationError::Refused(format!("{what}: {reason}"))),
        Err(_) => Err(CollaborationError::Failed(format!(
            "{what}: the sync service stopped"
        ))),
    }
}

fn not_answered(what: &str) -> CollaborationError {
    CollaborationError::Failed(format!("{what}: the sync service did not answer in time"))
}

/// How long a command waits for the sync pass to found a space or place a proposal. The pass
/// wakes on the request, so this bounds a stalled or offline service, not a normal pass.
pub(super) const PASS_ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// How often a command whose proposal a pass holds past [`PASS_ANSWER_TIMEOUT`] tries the
/// cancel again.
const PROPOSAL_CANCEL_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// A request to invite one person to a scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeInviteRequest {
    scope: ScopeRequest,
    person_key: String,
    /// The scope's name as the invitee sees it before joining.
    title: String,
    capabilities: Vec<String>,
    access_ends_at: Option<String>,
}

/// An issued invitation: whether it reached the invitee's mailbox, and its pasteable text for
/// a code or QR when it did not.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedInvitationView {
    id: String,
    expires_at: Option<String>,
    delivered: bool,
    text: String,
}

/// What the invitation offers, parsed from a request.
#[derive(Debug, Clone)]
pub(super) struct InvitationOffer {
    pub target: ScopeTarget,
    pub invitee: PersonPublicKey,
    pub title: String,
    pub capabilities: Capabilities,
    pub access_end_ms: Option<i64>,
}

/// This device as the inviter: the person key, the sync device key, the certificate the person
/// signed for it, and the endpoints its sync listener answers at.
pub(super) struct InvitingDevice<'a> {
    pub person: &'a ganbaru_contacts::PersonKeyPair,
    pub device: &'a DeviceKeyPair,
    pub certificate: SignedDeviceCertificate,
    pub endpoints: Vec<String>,
}

/// Issues an invitation for the scope, sends it to the invitee's mailbox when their card names
/// one, and returns it either way. Only the desktop that polls the person mailbox and anchors
/// the space issues, since only it answers the acceptance.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_issue_invitation<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeInviteRequest,
) -> Result<IssuedInvitationView, CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let invitee = parse_person_key(&request.person_key)?;
    let capabilities = parse_capabilities(&request.capabilities)?;
    let now_ms = now_ms();
    let access_end_ms = parse_access_end(request.access_ends_at.as_deref(), now_ms)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = crate::contacts::identity::load_identity(&app, &pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))?;
    let person = identity
        .signing_key()
        .map_err(|error| CollaborationError::KeyUnavailable(error.into_message()))?;
    let vault_id = crate::vault::active_vault_id(&app)?;
    let (device, encryption_key) = crate::sync::accepting_device_keys(&app, &vault_id).await?;
    let (device_id, tls) = app
        .state::<crate::sync::lan::pairing::PairingManager>()
        .identity()?;
    let certificate = super::commands::desktop_certificate(
        person,
        device_id,
        &device,
        tls.certificate.as_ref(),
        encryption_key,
        now_ms,
    )?;
    let offer = InvitationOffer {
        target,
        invitee,
        title: request.title,
        capabilities,
        access_end_ms,
    };
    let inviter = InvitingDevice {
        person,
        device: &device,
        certificate,
        endpoints: crate::sync::lan::sync_listener_endpoints(&app)?,
    };
    let invitation = issue_invitation(
        &pool,
        app.state::<SyncRuntime>().inner(),
        &vault_id,
        &offer,
        inviter,
        &ShareableScopes::released(),
        now_ms,
    )
    .await?;
    emit_changed(&app);
    let delivered = deliver_invitation(&pool, person, &invitation, now_ms).await;
    app.state::<super::CollaborationPass>().wake();
    Ok(IssuedInvitationView {
        id: invitation_id_text(&invitation.invitation.id),
        expires_at: time_text(invitation.invitation.expires_at_ms),
        delivered,
        text: invitation.to_text(),
    })
}

/// The issue: no mailbox on this device refuses first, then the caller needs the invite
/// capability, and this device must anchor the space. The ledger checks the grant against the
/// caller's standing; the admission it signs is placed in the space's outbox before the issued
/// record is saved, so a saved invitation always has its admission on the way to the log.
#[cfg(desktop)]
pub(super) async fn issue_invitation(
    pool: &SqlitePool,
    runtime: &SyncRuntime,
    vault_id: &str,
    offer: &InvitationOffer,
    inviter: InvitingDevice<'_>,
    scopes: &ShareableScopes,
    now_ms: i64,
) -> Result<SignedInvitation, CollaborationError> {
    if super::mailbox::load(pool).await?.is_none() {
        return Err(CollaborationError::NoMailbox(
            "invitations are issued on the device that polls the person mailbox".to_string(),
        ));
    }
    let own = inviter.person.public_key();
    let caller =
        require_capability(pool, &offer.target, &own, Capabilities::INVITE, now_ms).await?;
    let (view, charter) = space_authorization(pool, vault_id, caller.space).await?;
    let own_device_id = &inviter.certificate.certificate.device_id;
    if view.anchor_device_id != *own_device_id {
        return Err(CollaborationError::Refused(
            "invitations to this scope are issued on the device that anchors it".to_string(),
        ));
    }
    let anchor = view
        .devices
        .iter()
        .find(|device| device.device_id == view.anchor_device_id)
        .ok_or_else(|| CollaborationError::Failed("the log enrolls no anchor".to_string()))?;
    let anchor = AnchorAddress {
        device_id: anchor.device_id.clone(),
        device_key: anchor.device_key,
        tls_fingerprint: anchor.tls_fingerprint,
        endpoints: inviter
            .endpoints
            .into_iter()
            .take(MAX_ANCHOR_ENDPOINTS)
            .collect(),
    };
    let standing = InviterStanding {
        capabilities: caller.member.capabilities,
        access_end_ms: caller.member.access_end_ms,
    };
    let invitee_standing = match caller.member_of(&offer.invitee).map(|member| member.status) {
        None => InviteeStanding::New,
        Some(MemberStatus::Active) => InviteeStanding::Admitted,
        Some(MemberStatus::Removed | MemberStatus::Expired | MemberStatus::Pending) => {
            InviteeStanding::Removed
        }
    };
    let mut records = records_store::load(pool).await?;
    let issued = records
        .ledger
        .issue(
            InvitationDraft {
                charter,
                title: offer.title.clone(),
                anchor,
                relay: view.server.clone(),
                capabilities: offer.capabilities,
                access_end_ms: offer.access_end_ms,
                invitee: offer.invitee,
                lifetime_ms: MAX_INVITATION_LIFETIME_MS,
            },
            standing,
            invitee_standing,
            InviterDevice {
                device: inviter.device,
                certificate: inviter.certificate,
            },
            scopes,
            now_ms,
        )
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    place_proposal(
        runtime,
        caller.space,
        SpaceProposal::Signed(issued.admit),
        "queue the admission",
        PASS_ANSWER_TIMEOUT,
    )
    .await?;
    records_store::save(pool, &records).await?;
    Ok(issued.invitation)
}

/// The selected authorization view and charter of the shared space `space` in this vault.
pub(super) async fn space_authorization(
    pool: &SqlitePool,
    vault_id: &str,
    space: SpaceId,
) -> Result<(AuthorizationView, SignedCharter), CollaborationError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CollaborationError::Failed(format!("acquire a connection: {error}")))?;
    let ctx = ganbaru_sync::local::space_contexts(&mut conn, vault_id)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the sync spaces: {error}")))?
        .into_iter()
        .find(|ctx| ctx.space == space)
        .ok_or_else(|| CollaborationError::NotShared("the space is not held here".to_string()))?;
    let engine = Engine::vault();
    let view = engine
        .authorization(&mut conn, &ctx)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the space log: {error}")))?
        .ok_or_else(|| CollaborationError::NotShared("the space has no log yet".to_string()))?;
    let charter = engine
        .charter(&mut conn, &ctx)
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the space charter: {error}")))?
        .ok_or_else(|| CollaborationError::NotShared("the space has no charter".to_string()))?;
    Ok((view, charter))
}

/// Sends `invitation` to its invitee's mailbox and returns whether it arrived. An invitee
/// without a reachable mailbox gets the invitation as a code or QR instead, so a failed
/// delivery is not an error.
#[cfg(desktop)]
pub(super) async fn deliver_invitation(
    pool: &SqlitePool,
    person: &ganbaru_contacts::PersonKeyPair,
    invitation: &SignedInvitation,
    now_ms: i64,
) -> bool {
    let message = match invitation_message(invitation, now_ms) {
        Ok(message) => message,
        Err(error) => {
            eprintln!("collaboration: wrap the invitation: {error}");
            return false;
        }
    };
    match super::pass::deposit_for_contact(pool, person, &invitation.invitation.invitee, &message)
        .await
    {
        Ok(()) => true,
        Err(error) => {
            eprintln!("collaboration: deliver the invitation: {error}");
            false
        }
    }
}

/// Stops sharing the scope: the owner asks the anchoring device's sync pass to close the
/// space.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_stop_sharing<R: Runtime>(
    app: AppHandle<R>,
    scope: ScopeRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&scope)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = own_person(&app, &pool).await?;
    let space = stop_sharing_space(&pool, &target, &own, now_ms()).await?;
    app.state::<SyncRuntime>().request_stop_sharing(space)?;
    emit_changed(&app);
    Ok(())
}

/// The space to close: the caller owns it and this device anchors it.
pub(super) async fn stop_sharing_space(
    pool: &SqlitePool,
    target: &ScopeTarget,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<SpaceId, CollaborationError> {
    let caller = require_capability(pool, target, own, Capabilities::MANAGE_SPACE, now_ms).await?;
    if !caller.is_owner() {
        return Err(CollaborationError::NotPermitted(
            "only the owner stops sharing".to_string(),
        ));
    }
    if !anchors_space(pool, &caller.space).await? {
        return Err(CollaborationError::Refused(
            "another device anchors the space".to_string(),
        ));
    }
    // Closing a parent would leave its child spaces under a closed log.
    if has_child_spaces(pool, &caller.space).await? {
        return Err(CollaborationError::HasChildSpaces(
            "stop sharing the spaces inside this one first".to_string(),
        ));
    }
    Ok(caller.space)
}

/// The transfer decision: only the owner transfers, from the desktop that anchors the space
/// and so signs the admin grant, to an active member other than themselves, and never a space
/// other shared spaces hang from. Returns the space to offer.
pub(super) async fn transfer_ownership(
    pool: &SqlitePool,
    target: &ScopeTarget,
    own: &PersonPublicKey,
    candidate: &PersonPublicKey,
    now_ms: i64,
) -> Result<SpaceId, CollaborationError> {
    let caller = require_capability(pool, target, own, Capabilities::MANAGE_SPACE, now_ms).await?;
    if !caller.is_owner() {
        return Err(CollaborationError::NotPermitted(
            "only the owner transfers ownership".to_string(),
        ));
    }
    if candidate == own
        || !caller
            .member_of(candidate)
            .is_some_and(|member| member.status == MemberStatus::Active)
    {
        return Err(CollaborationError::Refused(
            "ownership goes to another active member".to_string(),
        ));
    }
    if has_child_spaces(pool, &caller.space).await? {
        return Err(CollaborationError::HasChildSpaces(
            "a space other shared spaces hang from keeps its owner".to_string(),
        ));
    }
    if !anchors_space(pool, &caller.space).await? {
        return Err(CollaborationError::Refused(
            "another device anchors the space".to_string(),
        ));
    }
    Ok(caller.space)
}

pub(crate) mod delivery;
#[cfg(test)]
mod tests;
