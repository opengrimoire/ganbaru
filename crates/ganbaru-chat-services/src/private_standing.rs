//! How the private conversations of shared projects stand for the local person: whether their
//! space is founded, who it lists, and whether a direct conversation is still open to writing.
//! Every answer is read from the vault, so each host that writes Chat rows applies the same rule.

use ganbaru_collaboration::{MemberStatus, ScopeState, members_of_space, space_of_scope};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_people::store::blocked_keys;
use ganbaru_sync::{Engine, SpaceContext};
use ganbaru_sync_contracts::{RowKey, ScopeKind, ScopeRoot, SpaceId, SpaceMembership, SpaceParent};
use serde::Serialize;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::{BTreeSet, HashSet};

/// Why a standing could not be read.
#[derive(Debug, PartialEq, Eq)]
pub enum StandingError {
    /// The request names a malformed root or person.
    InvalidRequest(String),
    /// The shared space the scope lives in is closed.
    Refused(String),
    /// The vault could not be read.
    Failed(String),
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

/// How a private conversation stands for the reader.
pub struct Standing {
    pub state: PrivateStateView,
    /// Each person besides the reader, with whether they are admitted: the child's active
    /// members, then the people still waiting to be admitted.
    pub people: Vec<(PersonPublicKey, bool)>,
    /// The people a direct conversation's child removed, so a conversation whose other person
    /// left the project still names them.
    former: Vec<PersonPublicKey>,
}

impl Standing {
    /// Whether nothing of the setup is left: founded, with nobody waiting.
    pub fn complete(&self) -> bool {
        self.state == PrivateStateView::Active && self.people.iter().all(|(_, admitted)| *admitted)
    }

    /// Whether nobody it lists, admitted or waiting, is still an active member of the project,
    /// whose `members` are given: a direct conversation in that standing is read only, as its
    /// other person left the project and nothing written there reaches them.
    pub fn partner_left(&self, members: &HashSet<PersonPublicKey>) -> bool {
        !self
            .people
            .iter()
            .any(|(person, _)| members.contains(person))
    }

    /// The people a view names: the people it lists, or the people a direct conversation's
    /// child removed when it lists nobody.
    pub fn named(&self) -> Vec<(PersonPublicKey, bool)> {
        if self.people.is_empty() {
            self.former.iter().map(|person| (*person, true)).collect()
        } else {
            self.people.clone()
        }
    }

    /// Whether it lists anyone in `blocked`, admitted or waiting.
    pub fn with_blocked(&self, blocked: &HashSet<String>) -> bool {
        self.people
            .iter()
            .any(|(person, _)| blocked.contains(&person.to_text()))
    }
}

/// Whether this vault blocks someone the direct conversation `conversation_id` lists besides
/// the local person, admitted or waiting. A conversation that is not private to its people, or
/// a vault with no person identity, lists nobody to block.
pub(crate) async fn direct_partner_blocked(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<bool, StandingError> {
    let own: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(pool)
            .await
            .map_err(|error| failed("read the person identity", error))?;
    let Some(own) = own.and_then(|key| PersonPublicKey::from_text(&key).ok()) else {
        return Ok(false);
    };
    let blocked = blocked_keys(pool).await.map_err(StandingError::Failed)?;
    if blocked.is_empty() {
        return Ok(false);
    }
    let root = scope_root(ScopeKind::ChatConversation, conversation_id)?;
    let standing =
        conversation_standing(pool, &root, conversation_id, &own, &no_founding, now_ms()).await?;
    Ok(standing.is_some_and(|standing| standing.with_blocked(&blocked)))
}

/// Whether the direct conversation `conversation_id` of a shared project lists nobody besides
/// the local person, admitted or waiting, who is still an active member of the project: its
/// other person left the project or was removed from it, so it is read only for whoever still
/// holds it. A conversation that is not private to its people, outside a shared project, or a
/// vault with no person identity answers `false`.
pub async fn direct_partner_left(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<bool, StandingError> {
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
    let Some(home) = shared_home(pool, &scope_root(ScopeKind::Project, &project_id)?).await? else {
        return Ok(false);
    };
    let now_ms = now_ms();
    let root = scope_root(ScopeKind::ChatConversation, conversation_id)?;
    let standing =
        conversation_standing(pool, &root, conversation_id, &own, &no_founding, now_ms).await?;
    let Some(standing) = standing else {
        return Ok(false);
    };
    let members = active_members(pool, &home.space, now_ms).await?;
    Ok(standing.partner_left(&members))
}

/// The people active in `space` at `now_ms`, its owner included.
pub async fn active_members(
    pool: &SqlitePool,
    space: &SpaceId,
    now_ms: i64,
) -> Result<HashSet<PersonPublicKey>, StandingError> {
    let members = members_of_space(pool, space, now_ms)
        .await
        .map_err(|error| StandingError::Failed(error.to_string()))?;
    Ok(members
        .into_iter()
        .filter(|member| member.status == MemberStatus::Active)
        .map(|member| member.person)
        .collect())
}

/// How the private conversation `conversation_id` rooted at `root` stands for `own`: held rows
/// of their own, or a restricted child space, with its people and the people still waiting to
/// be admitted. A waiting person the child already lists as a member stops waiting. `None` for
/// anything else, such as a channel every project member reads. `founding_waits` answers
/// whether a founding of the root this device placed still waits for its bind.
pub async fn conversation_standing(
    pool: &SqlitePool,
    root: &ScopeRoot,
    conversation_id: &str,
    own: &PersonPublicKey,
    founding_waits: &(dyn Fn(&ScopeRoot) -> Result<bool, StandingError> + Sync),
    now_ms: i64,
) -> Result<Option<Standing>, StandingError> {
    let found = space_of_scope(pool, root.kind, root.key.as_str())
        .await
        .map_err(|error| StandingError::Failed(error.to_string()))?;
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
            if founding_waits(root)? {
                PrivateStateView::Pending
            } else {
                PrivateStateView::Held
            }
        }
        Some(found) => {
            let standing = space_standing(pool, &found.space).await?;
            if standing.child_membership != Some(SpaceMembership::Explicit) {
                return Ok(None);
            }
            let members = members_of_space(pool, &found.space, now_ms)
                .await
                .map_err(|error| StandingError::Failed(error.to_string()))?;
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

/// The people waiting to be admitted to `conversation_id`, oldest first.
pub async fn waiting_people(
    pool: &SqlitePool,
    conversation_id: &str,
) -> Result<Vec<PersonPublicKey>, StandingError> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT person_key FROM collaboration_private_admissions
         WHERE conversation_id = ? ORDER BY created_at_ms, person_key",
    )
    .bind(conversation_id)
    .fetch_all(pool)
    .await
    .map_err(|error| failed("read the people to admit", error))?;
    keys.iter()
        .map(|key| {
            PersonPublicKey::from_text(key).map_err(|_| {
                StandingError::InvalidRequest("the person key is malformed".to_string())
            })
        })
        .collect()
}

/// Stops waiting to admit `person` to `conversation_id`.
pub async fn stop_waiting(
    pool: &SqlitePool,
    conversation_id: &str,
    person: &PersonPublicKey,
) -> Result<(), StandingError> {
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
pub async fn root_held(
    conn: &mut SqliteConnection,
    root: &ScopeRoot,
) -> Result<bool, StandingError> {
    Engine::vault()
        .root_held(conn, root)
        .await
        .map_err(|error| StandingError::Failed(format!("read the held roots: {error}")))
}

/// The scope root of `kind` at `key`.
pub fn scope_root(kind: ScopeKind, key: &str) -> Result<ScopeRoot, StandingError> {
    Ok(ScopeRoot {
        kind,
        key: RowKey::new(key.to_string())
            .map_err(|error| StandingError::InvalidRequest(error.to_string()))?,
    })
}

/// The active shared space a scope root lives in, with the scope that space shares.
pub struct SharedHome {
    pub space: SpaceId,
    pub kind: ScopeKind,
    pub root_key: String,
}

/// Where `root` lives when that is an active shared space this vault holds. A shared space
/// that is closed is [`Refused`].
///
/// [`Refused`]: StandingError::Refused
pub async fn shared_home(
    pool: &SqlitePool,
    root: &ScopeRoot,
) -> Result<Option<SharedHome>, StandingError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| StandingError::Failed(format!("acquire a connection: {error}")))?;
    let home = Engine::vault()
        .root_home(&mut conn, root)
        .await
        .map_err(|error| StandingError::Failed(format!("read the scope's home: {error}")))?;
    drop(conn);
    let Some(space) = home else { return Ok(None) };
    let shared: Option<String> =
        sqlx::query_scalar("SELECT state FROM sync_spaces WHERE space_id = ? AND kind = 'shared'")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(pool)
            .await
            .map_err(|error| StandingError::Failed(format!("read the scope's space: {error}")))?;
    match shared.as_deref() {
        None => return Ok(None),
        Some("active") => {}
        Some(_) => {
            return Err(StandingError::Refused(
                "the shared space the scope lives in is closed".to_string(),
            ));
        }
    }
    let (kind, root_key) = ganbaru_collaboration::scope_of_space(pool, &space)
        .await
        .map_err(|error| StandingError::Failed(error.to_string()))?
        .ok_or_else(|| {
            StandingError::Failed("the shared space the scope lives in has no root".into())
        })?;
    Ok(Some(SharedHome {
        space,
        kind,
        root_key,
    }))
}

/// How a held space sits in the space tree, as this device records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpaceStanding {
    /// The membership of a child space, `None` for a top-level space.
    pub child_membership: Option<SpaceMembership>,
    /// Whether the space was founded as a private channel and its log now opens it to the
    /// members of its parent.
    pub opened: bool,
    /// Whether this device anchors the space.
    pub anchored_here: bool,
}

impl SpaceStanding {
    /// Whether the space keeps admins of its own: a child founded with its own member list,
    /// open to its parent now or not.
    pub fn keeps_admins(&self) -> bool {
        self.opened || self.child_membership == Some(SpaceMembership::Explicit)
    }
}

/// The standing of `space` in this vault: whether its parent is itself a shared space, or its
/// own log adopted it into one while it stays open, and whether this device anchors it. A space
/// this device does not record stands as top-level and anchored elsewhere.
pub async fn space_standing(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<SpaceStanding, StandingError> {
    let row = sqlx::query(
        "SELECT s.membership,
                s.membership = 'inherit' AND s.membership_revision IS NOT NULL AS opened,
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
    .map_err(|error| StandingError::Failed(format!("read the space standing: {error}")))?;
    let Some(row) = row else {
        return Ok(SpaceStanding {
            child_membership: None,
            opened: false,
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
            return Err(StandingError::Failed(format!(
                "a space records an unknown membership {other:?}"
            )));
        }
    };
    Ok(SpaceStanding {
        child_membership,
        opened: nested && row.get::<bool, _>("opened"),
        anchored_here: row.get("anchors"),
    })
}

/// The space parent link the selected chain of `space` sequenced, or `None` for a space this
/// vault holds no charter for or whose log links it to no parent.
pub async fn space_parent_link(
    pool: &SqlitePool,
    space: SpaceId,
) -> Result<Option<SpaceParent>, StandingError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| StandingError::Failed(format!("acquire a connection: {error}")))?;
    let Some(charter) = ganbaru_sync::local::installed_charter(&mut conn, space)
        .await
        .map_err(|error| StandingError::Failed(format!("read the space charter: {error}")))?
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
        .map_err(|error| StandingError::Failed(format!("read the space log: {error}")))
}

fn now_ms() -> i64 {
    ganbaru_vault::now_utc().timestamp_millis()
}

/// The answer for a reader that keeps no foundings: one that waits reads as held.
fn no_founding(_root: &ScopeRoot) -> Result<bool, StandingError> {
    Ok(false)
}

fn failed(what: &str, error: sqlx::Error) -> StandingError {
    StandingError::Failed(format!("{what}: {error}"))
}
