//! Reads of a vault's shared spaces: which space a scope root belongs to, who is in a space and
//! at what level, and which invitations concern a space.
//!
//! The readers only select from the sync authorization tables the sync engine owns and never
//! write them. A scope or space the vault does not hold reads as absent, never as an error.

use crate::inbox::{InvitationInbox, ReceivedInvitation};
use crate::join::JoinRecord;
use crate::ledger::{InvitationLedger, IssuedInvitation};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{AccessLevel, Capabilities, ScopeKind, SpaceId};
use sqlx::{Row, SqliteConnection, SqlitePool};

/// Why a space read failed.
#[derive(Debug)]
pub enum SpaceReadError {
    /// The database refused the query.
    Database(sqlx::Error),
    /// A stored row does not hold the shape the schema promises.
    Malformed,
    /// More rows match than the read lists, so a partial list would mislead.
    TooMany {
        /// Most rows the read lists.
        limit: usize,
    },
}

impl std::fmt::Display for SpaceReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(formatter, "space read failed: {error}"),
            Self::Malformed => formatter.write_str("space read found a malformed row"),
            Self::TooMany { limit } => {
                write!(formatter, "space read found more than {limit} rows")
            }
        }
    }
}

impl std::error::Error for SpaceReadError {}

impl From<sqlx::Error> for SpaceReadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Whether a scope root's space already governs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeState {
    /// The root is reserved for the space and not yet bound.
    Pending,
    /// The root is bound and its rows move to the space.
    Active,
}

/// The space a scope root belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeSpace {
    /// The space.
    pub space: SpaceId,
    /// Whether the binding is active.
    pub state: ScopeState,
}

fn space_from(bytes: &[u8]) -> Result<SpaceId, SpaceReadError> {
    SpaceId::from_slice(bytes).ok_or(SpaceReadError::Malformed)
}

/// The space the scope root `root_key` of `kind` belongs to, or `None` when no space claims it.
pub async fn space_of_scope(
    pool: &SqlitePool,
    kind: ScopeKind,
    root_key: &str,
) -> Result<Option<ScopeSpace>, SpaceReadError> {
    let row = sqlx::query(
        "SELECT space_id, state FROM sync_scopes WHERE scope_kind = ? AND root_key = ?",
    )
    .bind(kind.as_str())
    .bind(root_key)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let state = match row.get::<String, _>("state").as_str() {
        "pending" => ScopeState::Pending,
        "active" => ScopeState::Active,
        _ => return Err(SpaceReadError::Malformed),
    };
    Ok(Some(ScopeSpace {
        space: space_from(&row.get::<Vec<u8>, _>("space_id"))?,
        state,
    }))
}

/// The scope root a space hangs from, or `None` for a space with no binding.
pub async fn scope_of_space(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Option<(ScopeKind, String)>, SpaceReadError> {
    let row = sqlx::query("SELECT scope_kind, root_key FROM sync_scopes WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_optional(pool)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let kind = ScopeKind::from_name(&row.get::<String, _>("scope_kind"))
        .ok_or(SpaceReadError::Malformed)?;
    Ok(Some((kind, row.get("root_key"))))
}

/// The title of the scope `space` shares as this vault holds it: a project's or channel's
/// name, a folder's name, or a page's title. `None` when this vault holds no root row for the
/// space, its title is empty, or the scope is a conversation, which has no title.
pub async fn space_title(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Option<String>, SpaceReadError> {
    let Some((kind, root_key)) = scope_of_space(pool, space).await? else {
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
        .await?;
    Ok(title.filter(|title| !title.trim().is_empty()))
}

/// Where a member's effective access comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantSource {
    /// The space's owner, who holds everything.
    Owner,
    /// A grant made in this space.
    Direct,
    /// A grant inherited from the parent space.
    Inherited {
        /// The parent space the grant comes from.
        parent: SpaceId,
    },
}

/// Where a member stands at a given instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberStatus {
    /// Holds access now.
    Active,
    /// Held a grant that has run out and holds none now.
    Expired,
    /// Was removed from the space.
    Removed,
    /// Is recorded without any grant yet.
    Pending,
}

/// One person in a space with the access they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    /// The person's key.
    pub person: PersonPublicKey,
    /// Where the person stands.
    pub status: MemberStatus,
    /// Where the effective access comes from.
    pub source: GrantSource,
    /// Whether the space's own log records a grant to the person, live or not, whatever they
    /// also inherit. The owner holds none.
    pub direct: bool,
    /// The capabilities held now, none unless the status is active.
    pub capabilities: Capabilities,
    /// The preset level of the capabilities, `None` for a custom mask or an inactive member.
    pub level: Option<AccessLevel>,
    /// When the access that applies ends, in Unix milliseconds, `None` when it does not end.
    pub access_end_ms: Option<i64>,
}

#[derive(Clone, Copy)]
struct Grant {
    capabilities: Capabilities,
    expires_at_ms: Option<i64>,
}

impl Grant {
    fn live(self, now_ms: i64) -> bool {
        self.expires_at_ms.is_none_or(|end| end > now_ms)
    }
}

fn grant(capabilities: Option<i64>, expires: Option<i64>) -> Result<Option<Grant>, SpaceReadError> {
    let Some(bits) = capabilities else {
        return Ok(None);
    };
    let bits = u32::try_from(bits).map_err(|_| SpaceReadError::Malformed)?;
    Ok(Some(Grant {
        capabilities: Capabilities::from_bits(bits),
        expires_at_ms: expires,
    }))
}

/// What a person holds at one instant.
struct Standing {
    status: MemberStatus,
    source: GrantSource,
    capabilities: Capabilities,
    access_end_ms: Option<i64>,
}

/// Resolves the access a person holds at `now_ms`. The capabilities are the union of the live
/// grants; the broadest live grant names the source and the end date, and a tie goes to the
/// direct grant.
fn resolve(
    is_owner: bool,
    removed: bool,
    direct: Option<Grant>,
    inherited: Option<Grant>,
    parent: Option<SpaceId>,
    now_ms: i64,
) -> Standing {
    let inherited_source = parent.map_or(GrantSource::Direct, |parent| GrantSource::Inherited {
        parent,
    });
    let idle = |status, source| Standing {
        status,
        source,
        capabilities: Capabilities::NONE,
        access_end_ms: None,
    };
    if is_owner {
        return Standing {
            status: MemberStatus::Active,
            source: GrantSource::Owner,
            capabilities: Capabilities::ALL,
            access_end_ms: None,
        };
    }
    if removed {
        return idle(MemberStatus::Removed, GrantSource::Direct);
    }
    let live_direct = direct.filter(|grant| grant.live(now_ms));
    let live_inherited = inherited.filter(|grant| grant.live(now_ms));
    let active = |source, grant: Grant, capabilities| Standing {
        status: MemberStatus::Active,
        source,
        capabilities,
        access_end_ms: grant.expires_at_ms,
    };
    match (live_direct, live_inherited) {
        (None, None) if direct.is_some() => idle(MemberStatus::Expired, GrantSource::Direct),
        (None, None) if inherited.is_some() => idle(MemberStatus::Expired, inherited_source),
        (None, None) => idle(MemberStatus::Pending, GrantSource::Direct),
        (Some(grant), None) => active(GrantSource::Direct, grant, grant.capabilities.known()),
        (None, Some(grant)) => active(inherited_source, grant, grant.capabilities.known()),
        (Some(direct), Some(inherited)) => {
            let union = direct.capabilities.union(inherited.capabilities).known();
            let width = |grant: Grant| grant.capabilities.known().bits().count_ones();
            if width(inherited) > width(direct) {
                active(inherited_source, inherited, union)
            } else {
                active(GrantSource::Direct, direct, union)
            }
        }
    }
}

/// The person who owns `space` as its log records it, or `None` for a space this vault holds no
/// people of.
pub async fn owner_of_space(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Option<PersonPublicKey>, SpaceReadError> {
    let key: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT person_key FROM sync_people WHERE space_id = ? AND is_owner = 1",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(pool)
    .await?;
    key.map(|key| PersonPublicKey::from_slice(&key).map_err(|_| SpaceReadError::Malformed))
        .transpose()
}

/// Every person recorded in `space` with their access at `now_ms`, owner first and then by key.
pub async fn members_of_space(
    pool: &SqlitePool,
    space: &SpaceId,
    now_ms: i64,
) -> Result<Vec<Member>, SpaceReadError> {
    let mut connection = pool.acquire().await?;
    members_of_space_on(&mut connection, space, now_ms).await
}

/// [`members_of_space`] read on `connection`, so a caller inside a transaction reads the
/// membership its own snapshot holds.
pub async fn members_of_space_on(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    now_ms: i64,
) -> Result<Vec<Member>, SpaceReadError> {
    let parent: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT parent_space_id FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *connection)
            .await?
            .flatten();
    let parent = parent.as_deref().map(space_from).transpose()?;
    let rows = sqlx::query(
        "SELECT person_key, is_owner, direct_capabilities, direct_expires_at_ms,
                inherited_capabilities, inherited_expires_at_ms, removed_revision
         FROM sync_people WHERE space_id = ? ORDER BY is_owner DESC, person_key",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *connection)
    .await?;
    let mut members = Vec::with_capacity(rows.len());
    for row in rows {
        let person = PersonPublicKey::from_slice(&row.get::<Vec<u8>, _>("person_key"))
            .map_err(|_| SpaceReadError::Malformed)?;
        let direct = grant(
            row.get("direct_capabilities"),
            row.get("direct_expires_at_ms"),
        )?;
        let inherited = grant(
            row.get("inherited_capabilities"),
            row.get("inherited_expires_at_ms"),
        )?;
        let standing = resolve(
            row.get::<i64, _>("is_owner") == 1,
            row.get::<Option<i64>, _>("removed_revision").is_some(),
            direct,
            inherited,
            parent,
            now_ms,
        );
        let level = match (standing.status, standing.source) {
            (MemberStatus::Active, GrantSource::Owner) => Some(AccessLevel::Owner),
            (MemberStatus::Active, _) => AccessLevel::preset(standing.capabilities),
            _ => None,
        };
        members.push(Member {
            person,
            status: standing.status,
            source: standing.source,
            direct: direct.is_some(),
            capabilities: standing.capabilities,
            level,
            access_end_ms: standing.access_end_ms,
        });
    }
    Ok(members)
}

/// The invitations that concern one space, from the three stores a device keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpaceInvitations {
    /// Invitations this device issued for the space, in any state.
    pub issued: Vec<IssuedInvitation>,
    /// Invitations this device received for the space.
    pub received: Vec<ReceivedInvitation>,
    /// Joins of the space this device started.
    pub joins: Vec<JoinRecord>,
}

/// The invitations of `space` among `ledger`, `inbox`, and `joins`.
pub fn invitations_of_space<'a>(
    space: &SpaceId,
    ledger: &InvitationLedger,
    inbox: &InvitationInbox,
    joins: impl IntoIterator<Item = &'a JoinRecord>,
) -> SpaceInvitations {
    SpaceInvitations {
        issued: ledger
            .records()
            .filter(|record| record.invitation.invitation.space() == *space)
            .cloned()
            .collect(),
        received: inbox
            .entries()
            .filter(|entry| entry.invitation.invitation.space() == *space)
            .cloned()
            .collect(),
        joins: joins
            .into_iter()
            .filter(|join| join.space == *space)
            .cloned()
            .collect(),
    }
}
