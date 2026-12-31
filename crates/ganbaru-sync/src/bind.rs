//! Scope binds: a child space or scope bind entry of a space's authorization log moves the rows
//! under a scope root into another space.
//!
//! The anchor sequences a bind with the applied sequence of every writer of the log's space as
//! its cutoffs, and refuses one whose root does not live in the log's space or whose child space
//! charter does not match, see [`refusal`]. Every replica records the bind when it selects the
//! entry, and the root's pending scope once the bound space is known; when several pending binds
//! name one root or one bound space, the one with the lowest space id and revision holds the
//! pending scope. A bind settles once the replica applied the log's operations through its
//! cutoffs, see [`settle`]: the applied row changes past the cutoffs are rolled back first, so
//! the bind is judged and the rows are resolved on the state at the cutoffs. A bind whose root
//! did not live in the log's space then, or whose child space charter does not match, is void.
//! Otherwise the scope becomes active at the bind's revision, each row that resolves through
//! the root is re-homed into the bound space, and the rolled back operations apply again
//! against the settled homes in the same transaction. Every replica settles from the same
//! state, whatever order it met the bind and the later operations in, so the re-homed rows
//! converge.
//!
//! At apply, a change of the log's space to a row a bind moves (see [`classify`]) is admitted
//! as a base change through its writer's cutoff, and skipped past it. A local writer's skipped
//! change is captured again, so its next seal into the bound space publishes it there once the
//! bound space's baseline restates the row, see [`crate::seal::baseline`]. An
//! operation that changes a moved row although its writer had settled the bind when it sealed,
//! which its revision and context prove, is held as invalid. Row changes past a cutoff of a
//! pending bind wait until the bind settles, see [`Gate`], and operations of a bound space wait
//! until a bind into it has applied, see [`waits`].
//!
//! The re-homed rows reach later members of the bound space in one of two ways. The space's
//! baseline restates them in its own log, or, for a channel made private, each member keeps them
//! from the log they left, which every device of the bound space holds, see [`kept_base`].

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Digest32, Entry, Envelope, GroupMask, OperationKind,
    ProposalRejection, RowKey, ScopeKind, ScopeRoot, Seq, SpaceId, SpaceKind, SpaceMembership,
    TableId, VersionVector, WriterId, key_commits_to, key_creator_tag,
};
use sqlx::SqliteConnection;

mod base;

pub(crate) use base::{
    Restored, has_pending_bind, keeping_parent, kept_base, mark_dropped, restore_dropped,
    uncharted_kept,
};

use crate::authorization::{AuthState, BindFounder, BindState, load_charter, select};
use crate::error::{SyncError, SyncResult, corrupt};
use crate::log::{self, seq_i64, stored_u64};
use crate::manifest::scopes::ScopeRule;
use crate::merge::{self, Batch, table_param};
use crate::merge_base;
use crate::op_state::{self, OpMove, OpState};
use crate::scope::{Home, Overlay, Resolver, Unresolved};
use crate::{Engine, SpaceContext, apply, enforce, exclusion, materialize, reseal, seal, sql};

/// Most spaces on the walk from a space to the personal space, the personal space excluded.
/// A log whose space is this deep binds nothing more.
pub(crate) const MAX_SPACE_DEPTH: usize = 4;

/// How many spaces lie between `space` and the personal space, `space` included: zero for the
/// personal space. A walk past [`MAX_SPACE_DEPTH`] stops there. The walk follows the parents
/// this replica recorded.
pub(crate) async fn space_depth(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<usize> {
    let mut depth = 0;
    let mut at = space;
    while depth <= MAX_SPACE_DEPTH {
        let parent: Option<Option<Vec<u8>>> =
            sqlx::query_scalar("SELECT parent_space_id FROM sync_spaces WHERE space_id = ?")
                .bind(at.as_bytes().as_slice())
                .fetch_optional(&mut *conn)
                .await?;
        let Some(Some(parent)) = parent else {
            return Ok(depth);
        };
        at = SpaceId::from_slice(&parent).ok_or_else(|| corrupt("stored parent space id"))?;
        depth += 1;
    }
    Ok(depth)
}

/// Why the anchor of `space` refuses to sequence a bind `entry`, if it does: its space is at
/// [`MAX_SPACE_DEPTH`], its root neither lives in `space` nor is a fresh root the anchor holds
/// no sync state of (see [`commits_to_owner`]), or the child space charter the anchor stores
/// does not hash to the entry's digest or names another parent or root. A member child space,
/// which a device of `founder` signed, binds only a fresh root whose key commits to `founder`,
/// so a member never takes a channel or conversation that lives in the space or that another
/// person made.
pub(crate) async fn refusal(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    entry: &Entry,
    founder: Option<&PersonPublicKey>,
) -> SyncResult<Option<ProposalRejection>> {
    if space_depth(conn, space).await? >= MAX_SPACE_DEPTH {
        return Ok(Some(ProposalRejection::ScopeTaken));
    }
    let Some((child, root)) = entry.binding() else {
        return Ok(Some(ProposalRejection::Malformed));
    };
    let placed = match (entry, founder) {
        (Entry::MemberChild(_), Some(founder)) => {
            unsealed(engine, conn, root).await? && commits_to(engine, root, founder)
        }
        (Entry::MemberChild(_), None) => false,
        _ => {
            lives_in(engine, conn, root, space).await?
                || (matches!(entry, Entry::ChildSpace(_))
                    && unsealed(engine, conn, root).await?
                    && commits_to_owner(engine, conn, space, root, u64::MAX).await?)
        }
    };
    if !placed {
        return Ok(Some(ProposalRejection::WrongSpace));
    }
    if let Entry::ChildSpace(entry) | Entry::MemberChild(entry) = entry
        && !charter_matches(conn, child, &entry.charter_digest, space, root).await?
    {
        return Ok(Some(ProposalRejection::Malformed));
    }
    Ok(None)
}

/// The table whose rows root scopes of `kind`.
pub(crate) fn root_table(engine: &Engine, kind: ScopeKind) -> Option<TableId> {
    engine
        .manifest()
        .scopes
        .iter()
        .find_map(|scope| match scope.rule {
            ScopeRule::Root { kind: root, .. } if root == kind => Some(scope.table),
            _ => None,
        })
}

impl Engine {
    /// The space the merge state records `root` as a row of, or `None` for a root this replica
    /// holds no row of or whose kind no table roots. A share of a root that lives in a shared
    /// space founds a child space, which that space's log binds.
    pub async fn root_home(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
    ) -> SyncResult<Option<SpaceId>> {
        let Some(table) = root_table(self, root.kind) else {
            return Ok(None);
        };
        merge::row_home(conn, table, root.key.as_str()).await
    }
}

/// Whether the merge state records `root` as a row of `space`.
async fn lives_in(
    engine: &Engine,
    conn: &mut SqliteConnection,
    root: &ScopeRoot,
    space: SpaceId,
) -> SyncResult<bool> {
    let Some(table) = root_table(engine, root.kind) else {
        return Ok(false);
    };
    Ok(merge::row_home(conn, table, root.key.as_str()).await? == Some(space))
}

/// Whether the merge state records no row of `root` in any space, as for a fresh root its
/// device holds back. Only the anchor reads this: a replica that holds no row of the root
/// cannot tell a fresh root from one sealed into a space it does not hold.
async fn unsealed(
    engine: &Engine,
    conn: &mut SqliteConnection,
    root: &ScopeRoot,
) -> SyncResult<bool> {
    let Some(table) = root_table(engine, root.kind) else {
        return Ok(false);
    };
    Ok(merge::row_home(conn, table, root.key.as_str())
        .await?
        .is_none())
}

/// Whether the key of `root` commits to the person who owned `space` at `revision` by the
/// selected chain, see [`ganbaru_sync_contracts::key_commits_to`]. Only the owner's devices
/// hold the log's admin keys, so that person signed a bind of the log at that revision, and a
/// child space bind of a root that did not live in `space` at its cutoffs binds a fresh root
/// exactly when this holds. The owner can bind only a root of their own: a member's channel
/// whose creation has not reached the anchor yet commits to the member and stays theirs. The
/// answer reads only the selected chain and the entry, so every replica reads the same.
async fn commits_to_owner(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    root: &ScopeRoot,
    revision: u64,
) -> SyncResult<bool> {
    if root_table(engine, root.kind).is_none() {
        return Ok(false);
    }
    let Some(owner) = enforce::owner_at(conn, space, revision).await? else {
        return Ok(false);
    };
    Ok(key_commits_to(root.key.as_str(), &owner.contact_id()))
}

/// Whether the key of `root`, of a kind some table roots, commits to `person`: the founder of a
/// member child space binds only a root they created.
fn commits_to(engine: &Engine, root: &ScopeRoot, person: &PersonPublicKey) -> bool {
    root_table(engine, root.kind).is_some()
        && key_commits_to(root.key.as_str(), &person.contact_id())
}

/// Whether `change` creates a row of a table that roots scopes under a key of the creator-bound
/// form that does not commit to `person_id`. A fresh root is created only by the person its key
/// commits to, in its own space, so nobody else creates it in any space: a Create of it in a
/// sibling space would otherwise claim the key before its bind reaches a replica, and replicas
/// would place it by arrival order. A root that lived in a parent arrives through the founder's
/// restatement, which a key minted by another person never takes. The check reads only the
/// change, so every replica judges it alike whatever logs it holds.
pub(crate) fn creates_root_of_another(engine: &Engine, change: &Change, person_id: &str) -> bool {
    change.action == ChangeAction::Create
        && key_creator_tag(change.row.as_str()).is_some()
        && !key_commits_to(change.row.as_str(), person_id)
        && matches!(
            engine
                .manifest()
                .scope(change.table)
                .map(|scope| scope.rule),
            Some(ScopeRule::Root { .. })
        )
}

impl Engine {
    /// Holds `root` back from every seal until a bind applies it or [`Self::release_root`]
    /// lets it go: a channel or conversation this device creates to share with chosen people,
    /// whose rows must never seal into the space it is created in. Call it in the transaction
    /// that inserts the root's rows, before any seal can read their captures. Each row under
    /// the root waits with it. The hold never replicates, but a snapshot copy carries it and
    /// Reset sync state keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`SyncError::InvalidRequest`] when no table roots scopes of the root's kind or
    /// the root already sealed into a space.
    pub async fn hold_root(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
        now_ms: u64,
    ) -> SyncResult<()> {
        let Some(table) = root_table(self, root.kind) else {
            return Err(SyncError::InvalidRequest("no table roots this scope kind"));
        };
        if merge::row_home(conn, table, root.key.as_str())
            .await?
            .is_some()
        {
            return Err(SyncError::InvalidRequest("the root already sealed"));
        }
        sqlx::query(
            "INSERT INTO sync_held_roots (scope_kind, root_key, held_at_ms) VALUES (?, ?, ?)
             ON CONFLICT DO NOTHING",
        )
        .bind(root.kind.as_str())
        .bind(root.key.as_str())
        .bind(i64::try_from(now_ms).unwrap_or(i64::MAX))
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Releases a held `root`, so its rows seal into the space they resolve to, as when its
    /// person shares it with everyone there after its bind was refused. Returns whether it was
    /// held.
    pub async fn release_root(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
    ) -> SyncResult<bool> {
        let released =
            sqlx::query("DELETE FROM sync_held_roots WHERE scope_kind = ? AND root_key = ?")
                .bind(root.kind.as_str())
                .bind(root.key.as_str())
                .execute(&mut *conn)
                .await?
                .rows_affected();
        Ok(released > 0)
    }

    /// Whether this device holds `root` back, see [`Self::hold_root`].
    pub async fn root_held(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
    ) -> SyncResult<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sync_held_roots WHERE scope_kind = ? AND root_key = ?)",
        )
        .bind(root.kind.as_str())
        .bind(root.key.as_str())
        .fetch_one(&mut *conn)
        .await?)
    }
}

/// The rows of root tables this device holds back, see [`Engine::hold_root`].
pub(crate) async fn held_rows(
    engine: &Engine,
    conn: &mut SqliteConnection,
) -> SyncResult<BTreeSet<(TableId, String)>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT scope_kind, root_key FROM sync_held_roots")
            .fetch_all(&mut *conn)
            .await?;
    let mut held = BTreeSet::new();
    for (kind, key) in rows {
        let kind = ScopeKind::from_name(&kind).ok_or_else(|| corrupt("stored held root kind"))?;
        if let Some(table) = root_table(engine, kind) {
            held.insert((table, key));
        }
    }
    Ok(held)
}

/// Whether the charter stored for `child`, if any, hashes to `digest` and founds a shared space
/// under `parent` that hangs from `root`. A replica that stores no charter for the child space
/// takes the anchor's check.
async fn charter_matches(
    conn: &mut SqliteConnection,
    child: SpaceId,
    digest: &Digest32,
    parent: SpaceId,
    root: &ScopeRoot,
) -> SyncResult<bool> {
    let Some(charter) = load_charter(conn, child).await? else {
        return Ok(true);
    };
    let founds = matches!(
        &charter.charter.kind,
        SpaceKind::Shared { parent: named, root: hung } if *named == parent && hung == root
    );
    Ok(charter.hash() == *digest && founds)
}

/// Why a row restore or late change decision in a space [`suspended`] closes is refused.
pub(crate) const SUSPENDED: &str =
    "the space is closed by its log or by an applied bind its chain dropped";

/// Records that a chain selection of `space` dropped `bound` after it applied. The rows it moved
/// stay in the bound space, which [`suspended`] then closes.
async fn supersede(conn: &mut SqliteConnection, space: SpaceId, bound: &Bound) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_superseded_binds
            (space_id, revision, child_space_id, scope_kind, root_key)
         VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(space.as_bytes().as_slice())
    .bind(seq_i64(bound.revision)?)
    .bind(bound.child.as_bytes().as_slice())
    .bind(bound.root.kind.as_str())
    .bind(bound.root.key.as_str())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Whether `space` is closed: its selected log closed it, or it or a space on its walk to the
/// personal space is the bound space of an applied bind a later chain selection dropped. Such a
/// space neither seals nor serves. A closure keeps the rows where they are, with the owner as
/// the only person; after a dropped bind the rows it moved stay there although no selected entry
/// orders the move, so the replica fails closed until the binds are resolved.
pub(crate) async fn suspended(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<bool> {
    let closed: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_space_closures WHERE space_id = ?)")
            .bind(space.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?;
    if closed {
        return Ok(true);
    }
    let mut at = Some(space);
    let mut depth = 0;
    while let Some(current) = at {
        let dropped: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sync_superseded_binds WHERE child_space_id = ?)",
        )
        .bind(current.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        if dropped {
            return Ok(true);
        }
        if depth > MAX_SPACE_DEPTH {
            break;
        }
        depth += 1;
        let parent: Option<Option<Vec<u8>>> =
            sqlx::query_scalar("SELECT parent_space_id FROM sync_spaces WHERE space_id = ?")
                .bind(current.as_bytes().as_slice())
                .fetch_optional(&mut *conn)
                .await?;
        at = match parent.flatten() {
            Some(bytes) => {
                Some(SpaceId::from_slice(&bytes).ok_or_else(|| corrupt("parent space id length"))?)
            }
            None => None,
        };
    }
    Ok(false)
}

/// Records the child space `bind` founds under `space`, unless this vault already records it. A
/// scope bind records none.
async fn record_child(
    conn: &mut SqliteConnection,
    space: SpaceId,
    bind: &BindState,
) -> SyncResult<()> {
    if bind.charter_digest.is_none() {
        return Ok(());
    }
    let membership = bind.membership.unwrap_or(SpaceMembership::Explicit);
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
         SELECT ?, vault_id, 'shared', space_id, ?, ? FROM sync_spaces WHERE space_id = ?",
    )
    .bind(bind.space.as_bytes().as_slice())
    .bind(membership.as_str())
    .bind(bind.created_at_ms.max(0))
    .bind(space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

impl Engine {
    /// Records the child space `child` of `parent` again after a purge took it off this vault, as
    /// the bind in the parent's selected log recorded it first. A person a private channel let go
    /// stays in the parent, so their device keeps knowing the channel and can ask for it once it
    /// lists the person again or opens. Records nothing while the parent binds no such child.
    pub async fn record_bound_child(
        &self,
        conn: &mut SqliteConnection,
        parent: SpaceId,
        child: SpaceId,
    ) -> SyncResult<()> {
        let Some(selection) = select(conn, parent).await? else {
            return Ok(());
        };
        let bind = selection
            .state
            .binds()
            .values()
            .find(|bind| bind.space == child && bind.charter_digest.is_some());
        match bind {
            Some(bind) => record_child(conn, parent, bind).await,
            None => Ok(()),
        }
    }
}

/// Rewrites `sync_binds` and `sync_bind_cutoffs` of `space` from the binds of `state`, and the
/// pending scopes, see [`refresh_scopes`]. A bind the rewrite leaves unchanged keeps its outcome;
/// a bind of a superseded chain disappears with its pending scope, and one that had applied is
/// recorded in `sync_superseded_binds`. A space at
/// [`MAX_SPACE_DEPTH`] records no bind. A child space entry records its space under `space`; a
/// scope bind names a space that has its own parent.
pub(crate) async fn write_binds(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
) -> SyncResult<()> {
    let wanted = if space_depth(conn, space).await? >= MAX_SPACE_DEPTH {
        BTreeMap::new()
    } else {
        state.binds().clone()
    };
    for bound in binds(conn, space).await? {
        let same = wanted.get(&bound.revision).is_some_and(|bind| {
            bind.space == bound.child
                && bind.root == bound.root
                && bind.charter_digest == bound.charter_digest
                && bind.cutoffs == bound.cutoffs
                && bind.founder == bound.founder
        });
        if !same {
            if matches!(bound.outcome, Outcome::Applied) {
                supersede(conn, space, &bound).await?;
            }
            sqlx::query("DELETE FROM sync_binds WHERE space_id = ? AND revision = ?")
                .bind(space.as_bytes().as_slice())
                .bind(seq_i64(bound.revision)?)
                .execute(&mut *conn)
                .await?;
        }
    }
    for (revision, bind) in &wanted {
        record_child(conn, space, bind).await?;
        let inserted = sqlx::query(
            "INSERT OR IGNORE INTO sync_binds
                (space_id, revision, child_space_id, scope_kind, root_key, charter_digest,
                 founder_person_key, founder_device_id, base)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, CASE WHEN ?9 AND EXISTS (
                    SELECT 1 FROM sync_spaces s WHERE s.space_id = ?1 AND s.kind = 'shared'
                ) THEN 'kept' ELSE 'restated' END",
        )
        .bind(space.as_bytes().as_slice())
        .bind(seq_i64(*revision)?)
        .bind(bind.space.as_bytes().as_slice())
        .bind(bind.root.kind.as_str())
        .bind(bind.root.key.as_str())
        .bind(bind.charter_digest.as_ref().map(|digest| digest.as_slice()))
        .bind(
            bind.founder
                .as_ref()
                .map(|founder| founder.person.as_bytes().as_slice()),
        )
        .bind(
            bind.founder
                .as_ref()
                .map(|founder| founder.device_id.as_str()),
        )
        .bind(base::keeps_base(bind))
        .execute(&mut *conn)
        .await?
        .rows_affected();
        // The child anchor a later entry points the bind at changes in place, keeping the
        // bind's outcome.
        sqlx::query(
            "UPDATE sync_binds SET anchor_device_id = ?
             WHERE space_id = ? AND revision = ? AND anchor_device_id IS NOT ?",
        )
        .bind(bind.anchor.as_ref().map(|anchor| anchor.device_id.as_str()))
        .bind(space.as_bytes().as_slice())
        .bind(seq_i64(*revision)?)
        .bind(bind.anchor.as_ref().map(|anchor| anchor.device_id.as_str()))
        .execute(&mut *conn)
        .await?;
        if inserted == 0 {
            continue;
        }
        for (writer, seq) in &bind.cutoffs {
            sqlx::query(
                "INSERT INTO sync_bind_cutoffs (space_id, revision, writer_id, seq)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(space.as_bytes().as_slice())
            .bind(seq_i64(*revision)?)
            .bind(writer.as_bytes().as_slice())
            .bind(seq_i64(*seq)?)
            .execute(&mut *conn)
            .await?;
        }
    }
    refresh_scopes(conn).await
}

/// Records the pending scopes again from the pending binds of every log: each root and each
/// bound space goes to the pending bind with the lowest space id and revision whose bound space
/// is known and that no active scope conflicts with. A bind of a superseded chain or a void
/// bind holds none.
pub(crate) async fn refresh_scopes(conn: &mut SqliteConnection) -> SyncResult<()> {
    sqlx::query("DELETE FROM sync_scopes WHERE state = 'pending'")
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO sync_scopes (scope_kind, root_key, space_id, state)
         SELECT b.scope_kind, b.root_key, b.child_space_id, 'pending' FROM sync_binds b
         WHERE b.outcome = 'pending'
            AND EXISTS (SELECT 1 FROM sync_spaces s WHERE s.space_id = b.child_space_id)
         ORDER BY b.space_id, b.revision",
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Whether operations of `space` wait for a bind: a shared space waits until a root is bound
/// to it, since its rows resolve into it only then.
pub(crate) async fn waits(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<bool> {
    let waits: Option<bool> = sqlx::query_scalar(
        "SELECT s.kind = 'shared' AND NOT EXISTS (
            SELECT 1 FROM sync_scopes c WHERE c.space_id = s.space_id AND c.state = 'active'
         )
         FROM sync_spaces s WHERE s.space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(waits.unwrap_or(false))
}

/// Bind revision the root scope of a space joined without its parent's log records. The bind
/// lives in that log, which this replica does not hold; the column only needs a revision for an
/// active scope.
pub(crate) const JOINED_ROOT_BIND_REVISION: i64 = 1;

/// Why the root of a joined space was not recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JoinedRootRefusal {
    /// No table roots scopes of the root's kind.
    Unrooted,
    /// The root row already lives here, with sync state or as a domain row of `table`.
    Held {
        /// Table of the root row.
        table: TableId,
    },
    /// Another space holds a scope at the root.
    Taken,
}

/// Records `root` as the active scope root of `space`, a shared space this replica joins
/// without holding its parent's log, so no bind settled here vouches for the root.
///
/// A root row this replica already holds is refused: its founder chose the root, and recording
/// it would make the replica's own rows under it resolve into that space and seal there. The
/// root the joined log creates arrives through it instead. A root another space holds is
/// refused as well.
pub(crate) async fn record_joined_root(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    root: &ScopeRoot,
) -> SyncResult<Result<(), JoinedRootRefusal>> {
    let Some(table) = root_table(engine, root.kind) else {
        return Ok(Err(JoinedRootRefusal::Unrooted));
    };
    let key = root.key.as_str();
    let held = match merge::row_home(conn, table, key).await? {
        Some(_) => true,
        None => match engine.manifest().table(table) {
            Some(spec) => materialize::domain_exists(conn, spec, key).await?,
            None => false,
        },
    };
    if held {
        return Ok(Err(JoinedRootRefusal::Held { table }));
    }
    let inserted = sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', ?) ON CONFLICT DO NOTHING",
    )
    .bind(root.kind.as_str())
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .bind(JOINED_ROOT_BIND_REVISION)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(Err(JoinedRootRefusal::Taken));
    }
    Ok(Ok(()))
}

/// Where a recorded bind stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Not settled yet.
    Pending,
    /// Settled: its scope is active and its rows re-homed.
    Applied,
    /// Settled as void: it moves nothing.
    Void,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Void => "void",
        }
    }

    fn parse(value: &str) -> SyncResult<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "applied" => Ok(Self::Applied),
            "void" => Ok(Self::Void),
            _ => Err(corrupt("stored bind outcome")),
        }
    }
}

/// A bind the log of a space records.
#[derive(Debug, Clone)]
pub(crate) struct Bound {
    /// Revision of the entry that binds the root.
    pub(crate) revision: u64,
    /// The space the root moves into.
    pub(crate) child: SpaceId,
    /// The root row.
    pub(crate) root: ScopeRoot,
    /// Charter hash a child space entry names.
    pub(crate) charter_digest: Option<Digest32>,
    /// The cutoffs, by writer of the log's space.
    pub(crate) cutoffs: BTreeMap<WriterId, Seq>,
    /// Where it stands.
    pub(crate) outcome: Outcome,
    /// Whether it applied as the bind of a fresh root, which did not live in the log's space at
    /// its cutoffs.
    pub(crate) fresh: bool,
    /// Whether it applied and this device removed the rows it moved, see [`mark_dropped`].
    pub(crate) dropped: bool,
    /// Whether it holds the root's pending scope.
    pub(crate) holds_scope: bool,
    /// The member who founded a member child space, with the device that anchors it.
    pub(crate) founder: Option<BindFounder>,
}

impl Bound {
    /// The cutoff of `writer`: zero for a writer the anchor had applied nothing of.
    fn cutoff(&self, writer: WriterId) -> Seq {
        self.cutoffs.get(&writer).copied().unwrap_or(0)
    }

    /// Whether an operation of `writer` sealed against `context` had applied every operation
    /// through the cutoffs. Its own writer's cutoff counts as applied.
    fn covered_by(&self, writer: WriterId, context: &VersionVector) -> bool {
        self.cutoffs
            .iter()
            .all(|(other, seq)| *other == writer || context.covers(other, *seq))
    }
}

/// The binds the log of `space` records, by revision.
pub(crate) async fn binds(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<Vec<Bound>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        i64,
        Vec<u8>,
        String,
        String,
        Option<Vec<u8>>,
        String,
        bool,
        bool,
        bool,
        Option<Vec<u8>>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT b.revision, b.child_space_id, b.scope_kind, b.root_key, b.charter_digest,
                b.outcome, b.fresh = 1, b.base = 'dropped', EXISTS (
                    SELECT 1 FROM sync_scopes c
                    WHERE c.scope_kind = b.scope_kind AND c.root_key = b.root_key
                        AND c.space_id = b.child_space_id AND c.state = 'pending'
                ), b.founder_person_key, b.founder_device_id
             FROM sync_binds b WHERE b.space_id = ? ORDER BY b.revision",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    let mut binds = Vec::with_capacity(rows.len());
    for (
        revision,
        child,
        kind,
        key,
        digest,
        outcome,
        fresh,
        dropped,
        holds_scope,
        person,
        device,
    ) in rows
    {
        let cutoffs: Vec<(Vec<u8>, i64)> = sqlx::query_as(
            "SELECT writer_id, seq FROM sync_bind_cutoffs WHERE space_id = ? AND revision = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(revision)
        .fetch_all(&mut *conn)
        .await?;
        let cutoffs = cutoffs
            .iter()
            .map(|(writer, seq)| Ok((log::writer_id(writer)?, stored_u64(*seq, "bind cutoff")?)))
            .collect::<SyncResult<_>>()?;
        let root = ScopeRoot {
            kind: ScopeKind::from_name(&kind).ok_or_else(|| corrupt("stored bind scope kind"))?,
            key: RowKey::new(key).map_err(|_| corrupt("stored bind root key"))?,
        };
        let charter_digest = digest
            .map(|digest| Digest32::try_from(digest.as_slice()))
            .transpose()
            .map_err(|_| corrupt("stored bind charter digest"))?;
        binds.push(Bound {
            revision: stored_u64(revision, "bind revision")?,
            child: SpaceId::from_slice(&child).ok_or_else(|| corrupt("stored bound space id"))?,
            root,
            charter_digest,
            cutoffs,
            outcome: Outcome::parse(&outcome)?,
            fresh,
            dropped,
            holds_scope,
            founder: stored_founder(person, device)?,
        });
    }
    Ok(binds)
}

/// The founder a bind row stores: both columns or neither.
fn stored_founder(
    person: Option<Vec<u8>>,
    device: Option<String>,
) -> SyncResult<Option<BindFounder>> {
    match (person, device) {
        (None, None) => Ok(None),
        (Some(person), Some(device_id)) => Ok(Some(BindFounder {
            person: PersonPublicKey::from_slice(&person)
                .map_err(|_| corrupt("stored bind founder"))?,
            device_id,
        })),
        _ => Err(corrupt("stored bind founder")),
    }
}

/// The pending binds of a space that hold their scope, which keep the row changes past their
/// cutoffs waiting until they settle: those apply against the settled homes, so no replica
/// judges them on a state another replica never had.
#[derive(Debug, Default)]
pub(crate) struct Gate(Vec<Bound>);

impl Gate {
    pub(crate) async fn load(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<Self> {
        let binds = binds(conn, space).await?;
        Ok(Self(
            binds
                .into_iter()
                .filter(|bound| bound.outcome == Outcome::Pending && bound.holds_scope)
                .collect(),
        ))
    }

    /// Whether the operation `seq` of `writer` waits: it carries row changes and lies past the
    /// writer's cutoff of a pending bind.
    pub(crate) fn holds(&self, writer: WriterId, seq: Seq, changes: bool) -> bool {
        changes && self.0.iter().any(|bound| seq > bound.cutoff(writer))
    }
}

/// The operation of a space whose changes [`classify`] sorts.
pub(crate) struct Operation<'a> {
    /// The space it was sealed into.
    pub(crate) space: SpaceId,
    /// Its writer.
    pub(crate) writer: WriterId,
    /// Its sequence.
    pub(crate) seq: Seq,
    /// The authorization revision its writer knew when it sealed.
    pub(crate) revision: u64,
    /// The operations its writer had applied when it sealed.
    pub(crate) context: &'a VersionVector,
    /// Its changes.
    pub(crate) changes: &'a [Change],
}

/// How a bind sorts the changes of an operation of the log's space.
#[derive(Debug, Default)]
pub(crate) struct Classes<'a> {
    /// Changes past their writer's cutoff to rows a bind moves, which never apply.
    pub(crate) skipped: BTreeSet<(TableId, &'a str)>,
    /// Changes through their writer's cutoff to rows a bind moves, which apply as base changes
    /// and need not resolve into the operation's space.
    pub(crate) based: BTreeSet<(TableId, &'a str)>,
}

/// Sorts the changes of `op` that touch rows a bind of its space moves: rows whose recorded home
/// is a bound space, and rows whose planned home resolves to one. A change through the operation
/// writer's cutoff of that bind is based, any other is skipped. A change past a cutoff to a row
/// without merge state, or whose walk meets a row without one, is skipped too: such a row was
/// created by an operation a bind skipped. Returns `None` when the operation changes a row of a
/// settled bind although its writer had settled that bind too: it knew the bind's revision and
/// had applied every operation through the cutoffs, so its own seal would have written the row
/// into the bound space. That holds the operation as invalid, on every replica alike, since the
/// verdict reads only the operation. A key collision past the cutoff (a create of a key another
/// space holds, or a change of it whose writer saw that collision) is left to containment,
/// which records and skips it.
pub(crate) async fn classify<'a>(
    engine: &Engine,
    conn: &mut SqliteConnection,
    op: &Operation<'a>,
    reach_dropped: bool,
) -> SyncResult<Option<Classes<'a>>> {
    let mut classes = Classes::default();
    let binds: BTreeMap<SpaceId, Bound> = binds(conn, op.space)
        .await?
        .into_iter()
        .filter(|bound| bound.outcome != Outcome::Void)
        .map(|bound| (bound.child, bound))
        .collect();
    if binds.is_empty() {
        return Ok(Some(classes));
    }
    let overlay = Overlay::from_changes(op.changes);
    let mut resolver = Resolver::new();
    let mut created: BTreeSet<(TableId, &str)> = BTreeSet::new();
    let mut collided: BTreeSet<(TableId, &str)> = BTreeSet::new();
    for change in op.changes {
        let key = (change.table, change.row.as_str());
        let recorded = merge::row_home(conn, change.table, key.1).await?;
        let mut bound = recorded.and_then(|home| binds.get(&home));
        let mut unknown = false;
        if bound.is_none() && recorded.is_none_or(|home| home == op.space) {
            match resolver
                .resolve_planned(engine, conn, &overlay, change.table, key.1)
                .await?
            {
                Home::Space(space) | Home::Pending(space) => bound = binds.get(&space),
                Home::Unresolved(Unresolved::Missing) => unknown = true,
                Home::Personal | Home::Unresolved(_) => {}
            }
        }
        if change.action == ChangeAction::Create {
            created.insert(key);
        } else if recorded.is_none() && !created.contains(&key) && !reach_dropped {
            unknown |= merge::row_state(conn, change.table, key.1).await?.is_none()
                && !exclusion::created_late(conn, op.space, change.table, key.1).await?;
        }
        match bound {
            // This device removed the rows the bind moved, so an operation it applies again
            // brings none of them back into the log's space.
            Some(bound)
                if bound.dropped && recorded.is_none() && op.seq <= bound.cutoff(op.writer) =>
            {
                classes.skipped.insert(key);
            }
            Some(bound) if op.seq <= bound.cutoff(op.writer) => {
                classes.based.insert(key);
            }
            Some(bound)
                if bound.outcome == Outcome::Applied
                    && op.revision >= bound.revision
                    && bound.covered_by(op.writer, op.context) =>
            {
                // A writer that saw the bind and creates a key the bound space holds makes a
                // key collision, as does its later change of that key once it saw the
                // collision. Containment records and skips them, so a creation can never stop
                // a writer of the operation's space. A fresh root never lived in the log's
                // space, and a replica outside the bound space holds no row of it, so a writer
                // that saw its bind and changes it is held on every replica alike.
                let fresh_root = bound.fresh
                    && bound.root.key.as_str() == key.1
                    && root_table(engine, bound.root.kind) == Some(key.0);
                let collides = !fresh_root
                    && recorded.is_some_and(|home| home != op.space)
                    && (change.action == ChangeAction::Create
                        || collided.contains(&key)
                        || apply::saw_collision(
                            conn, op.space, op.writer, op.context, key.0, key.1,
                        )
                        .await?);
                if !collides {
                    return Ok(None);
                }
                collided.insert(key);
            }
            Some(_) => {
                classes.skipped.insert(key);
            }
            None if unknown
                && binds
                    .values()
                    .any(|bound| bound.dropped || op.seq > bound.cutoff(op.writer)) =>
            {
                classes.skipped.insert(key);
            }
            None => {}
        }
    }
    Ok(Some(classes))
}

/// Settles every pending bind of `ctx.space` that holds its scope and whose cutoffs the replica
/// applied through, see the module documentation, and voids each pending bind whose root or
/// bound space another bind already bound. Returns whether a bind settled or turned void.
pub(crate) async fn settle(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    now_ms: u64,
) -> SyncResult<bool> {
    let taken = sqlx::query(
        "UPDATE sync_binds SET outcome = 'void'
         WHERE space_id = ? AND outcome = 'pending' AND EXISTS (
            SELECT 1 FROM sync_scopes c WHERE c.state = 'active'
                AND ((c.scope_kind = sync_binds.scope_kind AND c.root_key = sync_binds.root_key)
                    OR c.space_id = sync_binds.child_space_id)
         )",
    )
    .bind(ctx.space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let mut settled = taken > 0;
    if settled {
        refresh_scopes(conn).await?;
    }
    loop {
        let mut ready = None;
        for bound in binds(conn, ctx.space).await? {
            if bound.outcome == Outcome::Pending
                && bound.holds_scope
                && applied_through(conn, ctx.space, &bound).await?
            {
                ready = Some(bound);
                break;
            }
        }
        let Some(bound) = ready else {
            return Ok(settled);
        };
        settle_one(engine, conn, ctx, batch, &bound, now_ms).await?;
        settled = true;
    }
}

/// Whether every operation of `space` through the cutoffs of `bound` is stored and done: none
/// waits, and none is held for a newer format or manifest, which may still apply. A writer
/// whose removal cutoff lies below its bind cutoff needs only that removal cutoff, since
/// replicas drop what it stored past it.
async fn applied_through(
    conn: &mut SqliteConnection,
    space: SpaceId,
    bound: &Bound,
) -> SyncResult<bool> {
    for (writer, cutoff) in &bound.cutoffs {
        let Some(row) = log::writer(conn, space, *writer).await? else {
            return Ok(false);
        };
        let needed = row
            .removal_cutoff
            .map_or(*cutoff, |removal| removal.min(*cutoff));
        if row.stored < needed {
            return Ok(false);
        }
        let open: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sync_ops
             WHERE space_id = ? AND writer_id = ? AND seq <= ?
                AND (state = 'waiting' OR (state = 'held' AND hold_reason <> 'invalid')))",
        )
        .bind(space.as_bytes().as_slice())
        .bind(writer.as_bytes().as_slice())
        .bind(seq_i64(needed)?)
        .fetch_one(&mut *conn)
        .await?;
        if open {
            return Ok(false);
        }
    }
    Ok(true)
}

/// An applied row change operation past its writer's cutoff, which a bind rolls back.
struct RolledBack {
    writer: WriterId,
    seq: Seq,
}

/// Settles one bind: rolls the applied row changes past its cutoffs back, judges and re-homes
/// on the state at the cutoffs, and applies the rolled back operations again.
async fn settle_one(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    bound: &Bound,
    now_ms: u64,
) -> SyncResult<()> {
    let rolled_back = roll_back(engine, conn, ctx, batch, bound).await?;
    let lives = lives_in(engine, conn, &bound.root, ctx.space).await?;
    // A member child space binds only a fresh root of its founder, see [`refusal`].
    let fresh = !lives
        && bound.charter_digest.is_some()
        && match &bound.founder {
            Some(founder) => commits_to(engine, &bound.root, &founder.person),
            None => commits_to_owner(engine, conn, ctx.space, &bound.root, bound.revision).await?,
        };
    let valid = (fresh || (lives && bound.founder.is_none()))
        && match &bound.charter_digest {
            Some(digest) => {
                charter_matches(conn, bound.child, digest, ctx.space, &bound.root).await?
            }
            None => true,
        };
    let outcome = if valid {
        Outcome::Applied
    } else {
        Outcome::Void
    };
    // A fresh root moved nothing out of the log's space, so nothing of its rows is kept there.
    sqlx::query(
        "UPDATE sync_binds SET outcome = ?1, fresh = ?2,
            base = CASE WHEN ?3 THEN base ELSE 'restated' END
         WHERE space_id = ?4 AND revision = ?5",
    )
    .bind(outcome.as_str())
    .bind(valid && fresh)
    .bind(valid && !fresh)
    .bind(ctx.space.as_bytes().as_slice())
    .bind(seq_i64(bound.revision)?)
    .execute(&mut *conn)
    .await?;
    if valid {
        rehome(engine, conn, ctx, batch, bound).await?;
        // The scope is active now, so the rows the device held back resolve into the bound
        // space and seal there.
        sqlx::query("DELETE FROM sync_held_roots WHERE scope_kind = ? AND root_key = ?")
            .bind(bound.root.kind.as_str())
            .bind(bound.root.key.as_str())
            .execute(&mut *conn)
            .await?;
    }
    refresh_scopes(conn).await?;
    replay(engine, conn, ctx, batch, &rolled_back, now_ms).await
}

/// Moves every applied row change operation of `ctx.space` past its writer's cutoff of `bound`
/// back to waiting and removes its effects, restoring what it displaced. Returns them in the
/// order they apply again.
async fn roll_back(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    bound: &Bound,
) -> SyncResult<Vec<RolledBack>> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_ops
         WHERE space_id = ? AND state = 'applied' AND kind = ?
         ORDER BY clock, writer_id, seq",
    )
    .bind(ctx.space.as_bytes().as_slice())
    .bind(i64::from(OperationKind::Changes.as_u8()))
    .fetch_all(&mut *conn)
    .await?;
    let mut rolled_back = Vec::new();
    let mut writers = BTreeSet::new();
    for (writer, seq) in rows {
        let writer = log::writer_id(&writer)?;
        let seq = stored_u64(seq, "operation sequence")?;
        if seq <= bound.cutoff(writer) {
            continue;
        }
        let (state, _) = op_state::target(OpState::Applied, OpMove::Unapply)?.columns();
        let affected = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE sync_ops SET state = ? WHERE space_id = ? AND writer_id = ? AND seq = ? AND {}",
            OpMove::Unapply.source()
        )))
        .bind(state)
        .bind(ctx.space.as_bytes().as_slice())
        .bind(writer.as_bytes().as_slice())
        .bind(seq_i64(seq)?)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        op_state::expect_one(affected, OpMove::Unapply)?;
        writers.insert(writer);
        rolled_back.push(RolledBack { writer, seq });
    }
    for writer in &writers {
        reseal::remove_effects(conn, batch, *writer, bound.cutoff(*writer)).await?;
    }
    for writer in &writers {
        exclusion::restore_displaced(engine, conn, batch, *writer, bound.cutoff(*writer)).await?;
    }
    if !writers.is_empty() {
        merge::settle_kept(engine, conn, batch).await?;
        exclusion::drop_orphan_rows(conn, batch).await?;
    }
    Ok(rolled_back)
}

/// Activates the scope of `bound` and moves the rows of `ctx.space` that resolve through its
/// root into the bound space.
async fn rehome(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    bound: &Bound,
) -> SyncResult<()> {
    let activated = sqlx::query(
        "UPDATE sync_scopes SET state = 'active', bound_revision = ?
         WHERE scope_kind = ? AND root_key = ? AND space_id = ? AND state = 'pending'",
    )
    .bind(seq_i64(bound.revision)?)
    .bind(bound.root.kind.as_str())
    .bind(bound.root.key.as_str())
    .bind(bound.child.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if activated != 1 {
        return Err(corrupt("a settling bind does not hold its pending scope"));
    }
    let homed: Vec<(i64, String)> =
        sqlx::query_as("SELECT table_id, row_key FROM sync_rows WHERE space_id = ?")
            .bind(ctx.space.as_bytes().as_slice())
            .fetch_all(&mut *conn)
            .await?;
    let mut resolver = Resolver::new();
    for (table, key) in homed {
        let table = table_id(table)?;
        if resolver.resolve(engine, conn, table, &key).await? != Home::Space(bound.child) {
            continue;
        }
        sqlx::query("UPDATE sync_rows SET space_id = ? WHERE table_id = ? AND row_key = ?")
            .bind(bound.child.as_bytes().as_slice())
            .bind(table_param(table))
            .bind(&key)
            .execute(&mut *conn)
            .await?;
        merge_base::clear_row(conn, table, &key).await?;
        batch.dirty.insert((table, key));
    }
    merge_base::lose_history(conn, ctx.space).await?;
    merge_base::lose_history(conn, bound.child).await
}

/// Applies the rolled back operations again, in order, against the settled homes. A local
/// writer's skipped changes are captured again. An operation [`classify`] holds is held as
/// invalid, and its writer's later rolled back operations wait behind it.
async fn replay(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    rolled_back: &[RolledBack],
    now_ms: u64,
) -> SyncResult<()> {
    if rolled_back.is_empty() {
        return Ok(());
    }
    let retention = exclusion::Retention::load(conn, ctx.space).await?;
    let local = local_writers(conn, ctx.space).await?;
    let mut stopped: BTreeSet<WriterId> = BTreeSet::new();
    let mut recaptures: BTreeMap<(TableId, String), GroupMask> = BTreeMap::new();
    for op in rolled_back {
        if stopped.contains(&op.writer) {
            continue;
        }
        let (bytes, context): (Vec<u8>, Vec<u8>) = sqlx::query_as(
            "SELECT envelope, context FROM sync_ops
             WHERE space_id = ? AND writer_id = ? AND seq = ?",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(op.writer.as_bytes().as_slice())
        .bind(seq_i64(op.seq)?)
        .fetch_one(&mut *conn)
        .await?;
        let envelope = Envelope::decode(&bytes)
            .map_err(|_| corrupt("an applied operation does not decode"))?;
        let operation = engine
            .open(&envelope)
            .ok_or_else(|| corrupt("an applied operation does not decode"))?;
        let Content::Changes(changes) = &operation.content else {
            return Err(corrupt("a rolled back operation carries no row changes"));
        };
        let context = log::decode_context(&context)?.unwrap_or_default();
        let sorted = Operation {
            space: ctx.space,
            writer: op.writer,
            seq: op.seq,
            revision: operation.header.authorization_revision,
            context: &context,
            changes,
        };
        let Some(classes) = classify(engine, conn, &sorted, false).await? else {
            hold_invalid(conn, ctx, batch, op).await?;
            stopped.insert(op.writer);
            continue;
        };
        for change in changes {
            let key = (change.table, change.row.as_str());
            if classes.skipped.contains(&key) {
                if local.contains(&op.writer) {
                    let mask = recaptures
                        .entry((change.table, change.row.as_str().to_string()))
                        .or_insert(GroupMask(0));
                    *mask = GroupMask(mask.0 | change.mask().0);
                }
                continue;
            }
            let table = engine
                .manifest()
                .table(change.table)
                .ok_or_else(|| corrupt("change of an unknown table reached a bind"))?;
            merge::apply_change(
                engine,
                conn,
                batch,
                op.writer,
                op.seq,
                operation.header.clock,
                &context,
                table,
                change,
                retention.retains(op.writer, op.seq),
            )
            .await?;
        }
        let (state, _) = op_state::target(OpState::Waiting, OpMove::Apply)?.columns();
        let affected = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE sync_ops SET state = ? WHERE space_id = ? AND writer_id = ? AND seq = ? AND {}",
            OpMove::Apply.source()
        )))
        .bind(state)
        .bind(ctx.space.as_bytes().as_slice())
        .bind(op.writer.as_bytes().as_slice())
        .bind(seq_i64(op.seq)?)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        op_state::expect_one(affected, OpMove::Apply)?;
        batch.contexts.insert(op.writer, op.seq, context);
    }
    for ((table, key), mask) in recaptures {
        if recapture(engine, conn, table, &key, mask, now_ms).await? {
            batch.held_local.insert((table, key));
        }
    }
    Ok(())
}

/// Holds a rolled back operation as invalid and lowers its writer's applied sequence below it,
/// so its writer's later operations wait behind it as they would on a replica that met it after
/// the bind.
async fn hold_invalid(
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    op: &RolledBack,
) -> SyncResult<()> {
    let (state, hold_reason) = op_state::target(OpState::Waiting, OpMove::HoldInvalid)?.columns();
    let affected = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE sync_ops SET state = ?, hold_reason = ?
         WHERE space_id = ? AND writer_id = ? AND seq = ? AND {}",
        OpMove::HoldInvalid.source()
    )))
    .bind(state)
    .bind(hold_reason)
    .bind(ctx.space.as_bytes().as_slice())
    .bind(op.writer.as_bytes().as_slice())
    .bind(seq_i64(op.seq)?)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    op_state::expect_one(affected, OpMove::HoldInvalid)?;
    let below = op.seq - 1;
    batch.applied.set(op.writer, below);
    sqlx::query(
        "UPDATE sync_writers SET applied_seq = min(applied_seq, ?)
         WHERE space_id = ? AND writer_id = ?",
    )
    .bind(seq_i64(below)?)
    .bind(ctx.space.as_bytes().as_slice())
    .bind(op.writer.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The writers of `space` on the local device.
async fn local_writers(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<BTreeSet<WriterId>> {
    let Some(device) = exclusion::local_device(conn, space).await? else {
        return Ok(BTreeSet::new());
    };
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT writer_id FROM sync_writers WHERE space_id = ? AND device_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(|writer| log::writer_id(writer)).collect()
}

/// Captures again what a local writer wrote to a moved row past its cutoff, so the next seal
/// into the bound space publishes the domain row's current values: the groups `mask` names when
/// the domain row is present, or its delete when it is gone. Returns whether it captured
/// anything, in which case the domain row must keep its values until that capture seals.
async fn recapture(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    mask: GroupMask,
    now_ms: u64,
) -> SyncResult<bool> {
    let Some(spec) = engine.manifest().table(table) else {
        return Err(corrupt("a re-homed row of an unknown table"));
    };
    let present = sql::read_columns(conn, spec.name, spec.key_column, key, &[])
        .await?
        .is_some();
    if !present {
        seal::delete_capture(conn, table, key, now_ms).await?;
        return Ok(true);
    }
    if mask.is_empty() {
        return Ok(false);
    }
    seal::force_capture(conn, table, key, mask, now_ms).await?;
    Ok(true)
}

fn table_id(value: i64) -> SyncResult<TableId> {
    u16::try_from(value)
        .map(TableId)
        .map_err(|_| corrupt("merge state of a table id out of range"))
}
