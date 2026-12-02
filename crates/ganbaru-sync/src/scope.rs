//! Home space resolution: which space a replicated row lives in, from the scope rules of the
//! manifest (see [`crate::manifest::scopes`]) and the merge state of the rows on its parent walk.
//!
//! A walk reads winning values from retained versions, so a tombstoned row resolves as it did
//! while it was live. It stops at the first scope root recorded in `sync_scopes`, at a row whose
//! parents are all unset, or at a malformed chain: a loop, a walk longer than
//! [`MAX_SCOPE_DEPTH`], a nesting table chained deeper than its bound, a row on the walk that
//! has no merge state, or a row that several referrers claim. A malformed chain resolves as
//! [`Home::Unresolved`], never as a space.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::{
    Change, ChangeAction, Field, GroupId, ScopeKind, SpaceId, SpaceKind, TableId, Value,
};
use sqlx::SqliteConnection;

use crate::Engine;
use crate::error::{SyncResult, corrupt};
use crate::manifest::scopes::{MAX_SCOPE_DEPTH, Parent, ScopeRule};
use crate::manifest::{GroupSpec, Manifest, TableSpec};
use crate::merge::RowState;
use crate::{hydrate, merge};

/// The home a row names through its [`ScopeRule::InSpace`] column. The column holds the space id
/// as 16 bytes or as 32 lowercase hexadecimal characters, the one canonical text form. A value
/// that is not a well-formed id, a null, or a missing value is unresolved, never personal, so no
/// value can pull a row into the personal space.
pub(crate) fn named_home(field: Option<&Field>) -> Home {
    let space = match field {
        Some(Field::Blob(bytes)) => SpaceId::from_slice(bytes),
        Some(Field::Text(text)) => SpaceId::from_hex(text).filter(|space| space.to_hex() == *text),
        _ => None,
    };
    space.map_or(Home::Unresolved(Unresolved::Missing), Home::Space)
}

/// The space a row lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// The personal space of the vault.
    Personal,
    /// An active shared space.
    Space(SpaceId),
    /// A shared space whose root is recorded but not yet bound.
    Pending(SpaceId),
    /// The parent walk is malformed.
    Unresolved(Unresolved),
}

/// Why a parent walk found no home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unresolved {
    /// The walk came back to a row it had passed.
    Cycle,
    /// The walk passed [`MAX_SCOPE_DEPTH`] rows, or a nesting table's bound.
    TooDeep,
    /// A row on the walk has no merge state.
    Missing,
    /// More than one row claims the row as its own, so no claim is followed.
    Contested,
}

/// The rows whose reference names a row, for a parent reached through its referrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Referrers {
    /// No row names it.
    None,
    /// Exactly one row names it.
    One(String),
    /// Several rows name it.
    Many,
}

/// Resolves home spaces, remembering each row a walk passes. The memory holds until
/// [`Resolver::clear`], so a resolver lives for one pass over unchanging merge state.
#[derive(Debug, Default)]
pub struct Resolver {
    homes: BTreeMap<(TableId, String), Home>,
    any_scope: Option<bool>,
}

impl Resolver {
    /// An empty resolver.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets every resolved row, for merge state that changed.
    pub fn clear(&mut self) {
        self.homes.clear();
        self.any_scope = None;
    }

    /// The home of row `key` of `table` in the merge state of `conn`.
    pub async fn resolve(
        &mut self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: TableId,
        key: &str,
    ) -> SyncResult<Home> {
        let mut source = MergeState {
            engine,
            conn,
            overlay: None,
        };
        self.resolve_in(engine.manifest(), &mut source, table, key)
            .await
    }

    /// The home of row `key` of `table` read from the domain rows of `conn` instead of merge
    /// state, for a command that checks a write before it makes it: a row the device created
    /// and has not sealed yet has no merge state, and the domain rows are what the command
    /// changes. The walk follows the same scope rules and stops at the same recorded roots; a
    /// row missing from its domain table resolves as [`Unresolved::Missing`].
    pub async fn resolve_materialized(
        &mut self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: TableId,
        key: &str,
    ) -> SyncResult<Home> {
        let mut source = Materialized { conn };
        self.resolve_in(engine.manifest(), &mut source, table, key)
            .await
    }

    /// The home of row `key` of `table` in the merge state of `conn` with the values of
    /// `overlay` read first, for rows a seal is about to publish.
    pub(crate) async fn resolve_planned(
        &mut self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        overlay: &Overlay,
        table: TableId,
        key: &str,
    ) -> SyncResult<Home> {
        let mut source = MergeState {
            engine,
            conn,
            overlay: Some(overlay),
        };
        self.resolve_in(engine.manifest(), &mut source, table, key)
            .await
    }

    /// The home of a row read through `source`.
    pub(crate) async fn resolve_in<S: RowSource>(
        &mut self,
        manifest: &Manifest,
        source: &mut S,
        table: TableId,
        key: &str,
    ) -> SyncResult<Home> {
        if manifest.scopes.is_empty() {
            return Ok(Home::Personal);
        }
        let names_space = names_space(manifest, table);
        let any_scope = match self.any_scope {
            Some(any) => any,
            None => {
                let any = source.any_scope().await?;
                self.any_scope = Some(any);
                any
            }
        };
        // Without a scope root every walk ends in the personal space, except a row that names
        // its space itself.
        if !any_scope && !names_space {
            return Ok(Home::Personal);
        }
        let mut path: Vec<(TableId, String)> = Vec::new();
        let mut passed = BTreeSet::new();
        let mut chained = 0usize;
        let mut at = (table, key.to_string());
        let home = loop {
            if let Some(home) = self.homes.get(&at) {
                break *home;
            }
            if !passed.insert(at.clone()) {
                break Home::Unresolved(Unresolved::Cycle);
            }
            if path.len() >= MAX_SCOPE_DEPTH {
                break Home::Unresolved(Unresolved::TooDeep);
            }
            path.push(at.clone());
            let (table, key) = &at;
            let step = step(manifest, source, *table, key).await?;
            let next = match step {
                Step::Home(home) => break home,
                Step::Parent(next) => next,
            };
            chained = if next.0 == *table { chained + 1 } else { 0 };
            if let Some(ScopeRule::Under {
                nesting: Some(bound),
                ..
            }) = manifest.scope(*table).map(|scope| scope.rule)
                && chained >= usize::from(bound)
            {
                break Home::Unresolved(Unresolved::TooDeep);
            }
            at = next;
        };
        for row in path {
            self.homes.insert(row, home);
        }
        Ok(home)
    }
}

/// The rows the planned walk from row `key` of `table` passes, the row itself first, read
/// through the merge state of `conn` with the values of `overlay` read first. Unlike
/// [`Resolver::resolve_planned`] it keeps no memo, so every row of the walk is listed. The walk
/// stops where a row decides a home, at a repeated row, or after [`MAX_SCOPE_DEPTH`] rows.
pub(crate) async fn planned_path(
    engine: &Engine,
    conn: &mut SqliteConnection,
    overlay: &Overlay,
    table: TableId,
    key: &str,
) -> SyncResult<Vec<(TableId, String)>> {
    let manifest = engine.manifest();
    let mut source = MergeState {
        engine,
        conn,
        overlay: Some(overlay),
    };
    let mut path = Vec::new();
    let mut passed = BTreeSet::new();
    let mut at = (table, key.to_string());
    while path.len() < MAX_SCOPE_DEPTH && passed.insert(at.clone()) {
        path.push(at.clone());
        if manifest.scopes.is_empty() {
            break;
        }
        match step(manifest, &mut source, at.0, &at.1).await? {
            Step::Home(_) => break,
            Step::Parent(next) => at = next,
        }
    }
    Ok(path)
}

/// One row of a walk: its home, or the parent row to continue with.
enum Step {
    Home(Home),
    Parent((TableId, String)),
}

/// The home of one row if it decides one, otherwise its first set parent.
async fn step<S: RowSource>(
    manifest: &Manifest,
    source: &mut S,
    table: TableId,
    key: &str,
) -> SyncResult<Step> {
    let spec = manifest
        .table(table)
        .ok_or_else(|| corrupt("home of an unknown table"))?;
    let scope = manifest
        .scope(table)
        .ok_or_else(|| corrupt(format!("{} has no scope rule", spec.name)))?;
    if let ScopeRule::Root { kind, .. } = scope.rule
        && let Some((space, active)) = source.scope(kind, key).await?
    {
        return Ok(Step::Home(if active {
            Home::Space(space)
        } else {
            Home::Pending(space)
        }));
    }
    if !source.exists(spec, key).await? {
        return Ok(Step::Home(Home::Unresolved(Unresolved::Missing)));
    }
    let parents = match scope.rule {
        ScopeRule::Personal => return Ok(Step::Home(Home::Personal)),
        ScopeRule::InSpace(column) => {
            return Ok(Step::Home(named_home(
                source.field(spec, key, column).await?.as_ref(),
            )));
        }
        ScopeRule::Under {
            personal_when: Some(when),
            ..
        } if matches!(
            source.field(spec, key, when.column).await?,
            Some(Field::Text(value)) if value == when.value
        ) =>
        {
            return Ok(Step::Home(Home::Personal));
        }
        ScopeRule::Root { parents, .. } | ScopeRule::Under { parents, .. } => parents,
    };
    for parent in parents {
        let next = match *parent {
            Parent::Column(column) => {
                let target = spec
                    .references()
                    .find(|(_, _, reference)| reference.column == column)
                    .map(|(_, _, reference)| reference.table)
                    .ok_or_else(|| corrupt(format!("{}.{column} is not a reference", spec.name)))?;
                match source.field(spec, key, column).await? {
                    Some(Field::Text(parent)) => Some((target, parent)),
                    _ => None,
                }
            }
            Parent::Key => {
                let parent = spec
                    .key_parent
                    .ok_or_else(|| corrupt(format!("{} has no key parent", spec.name)))?;
                Some((parent, key.to_string()))
            }
            Parent::ReferencedBy { table, column } => {
                let referrer = manifest
                    .table(table)
                    .ok_or_else(|| corrupt("a parent in an unknown table"))?;
                match source.referrers(referrer, column, key).await? {
                    Referrers::None => None,
                    Referrers::One(parent) => Some((table, parent)),
                    Referrers::Many => {
                        return Ok(Step::Home(Home::Unresolved(Unresolved::Contested)));
                    }
                }
            }
        };
        if let Some(next) = next {
            return Ok(Step::Parent(next));
        }
    }
    Ok(Step::Home(Home::Personal))
}

/// The merge state a walk reads.
pub(crate) trait RowSource {
    /// Whether any scope root is recorded at all.
    async fn any_scope(&mut self) -> SyncResult<bool>;

    /// The space a recorded scope root roots, and whether it is active.
    async fn scope(&mut self, kind: ScopeKind, key: &str) -> SyncResult<Option<(SpaceId, bool)>>;

    /// Whether the row has merge state.
    async fn exists(&mut self, table: &TableSpec, key: &str) -> SyncResult<bool>;

    /// The winning value of one column of the row, `None` when no version holds it.
    async fn field(
        &mut self,
        table: &TableSpec,
        key: &str,
        column: &str,
    ) -> SyncResult<Option<Field>>;

    /// The `table` rows whose winning `column` names `key`. Live rows count first; tombstoned
    /// rows count only when no live row names `key`, so a deleted pair keeps its home.
    async fn referrers(
        &mut self,
        table: &TableSpec,
        column: &str,
        key: &str,
    ) -> SyncResult<Referrers>;
}

/// Group values of rows a seal is about to create or write, which merge state does not hold
/// yet. A walk reads a group from here before it reads the row's winning version.
#[derive(Debug, Default)]
pub(crate) struct Overlay {
    rows: BTreeMap<(TableId, String), OverlayRow>,
}

#[derive(Debug)]
struct OverlayRow {
    /// Whether the row is created, so it has no merge state yet.
    created: bool,
    groups: BTreeMap<GroupId, Value>,
}

impl Overlay {
    /// The values the creates and writes among `changes` carry. Tombstones carry none.
    pub(crate) fn from_changes<'c>(changes: impl IntoIterator<Item = &'c Change>) -> Self {
        let mut rows = BTreeMap::new();
        for change in changes {
            if change.action == ChangeAction::Tombstone {
                continue;
            }
            rows.insert(
                (change.table, change.row.as_str().to_string()),
                OverlayRow {
                    created: change.action == ChangeAction::Create,
                    groups: change
                        .groups
                        .iter()
                        .map(|group| (group.group, group.value.clone()))
                        .collect(),
                },
            );
        }
        Self { rows }
    }

    /// Whether the overlay holds the row.
    pub(crate) fn contains(&self, table: TableId, key: &str) -> bool {
        self.rows.contains_key(&(table, key.to_string()))
    }

    /// Field `index` of `group` of the row, `None` when the overlay does not carry the group.
    pub(crate) fn field(
        &self,
        table: TableId,
        key: &str,
        group: GroupId,
        index: usize,
    ) -> Option<Option<Field>> {
        self.rows
            .get(&(table, key.to_string()))
            .and_then(|row| row.groups.get(&group))
            .map(|value| value.fields().get(index).cloned())
    }

    /// Keys of the `table` rows that carry `group`, in key order.
    pub(crate) fn rows_with(&self, table: TableId, group: GroupId) -> Vec<String> {
        self.rows
            .iter()
            .filter(|((row_table, _), row)| *row_table == table && row.groups.contains_key(&group))
            .map(|((_, key), _)| key.clone())
            .collect()
    }

    fn created(&self, table: TableId, key: &str) -> bool {
        self.rows
            .get(&(table, key.to_string()))
            .is_some_and(|row| row.created)
    }
}

/// The group holding `column` of `table` and the column's index in the group value.
pub(crate) fn column_position(
    table: &TableSpec,
    column: &str,
) -> Option<(&'static GroupSpec, usize)> {
    table.groups.iter().find_map(|group| {
        group
            .columns()
            .iter()
            .position(|spec| spec.name == column)
            .map(|index| (group, index))
    })
}

/// The engine's merge state on one connection, with planned values read first.
struct MergeState<'a> {
    engine: &'a Engine,
    conn: &'a mut SqliteConnection,
    overlay: Option<&'a Overlay>,
}

impl RowSource for MergeState<'_> {
    async fn any_scope(&mut self) -> SyncResult<bool> {
        Ok(
            sqlx::query_scalar::<_, i64>("SELECT EXISTS (SELECT 1 FROM sync_scopes)")
                .fetch_one(&mut *self.conn)
                .await?
                != 0,
        )
    }

    async fn scope(&mut self, kind: ScopeKind, key: &str) -> SyncResult<Option<(SpaceId, bool)>> {
        recorded_scope(self.conn, kind, key).await
    }

    async fn exists(&mut self, table: &TableSpec, key: &str) -> SyncResult<bool> {
        if self
            .overlay
            .is_some_and(|overlay| overlay.contains(table.id, key))
        {
            return Ok(true);
        }
        Ok(merge::row_state(&mut *self.conn, table.id, key)
            .await?
            .is_some())
    }

    async fn field(
        &mut self,
        table: &TableSpec,
        key: &str,
        column: &str,
    ) -> SyncResult<Option<Field>> {
        let Some((group, index)) = column_position(table, column) else {
            return Err(corrupt(format!("{}.{column} is not a column", table.name)));
        };
        if let Some(planned) = self
            .overlay
            .and_then(|overlay| overlay.field(table.id, key, group.id, index))
        {
            return Ok(planned);
        }
        let rows = sqlx::query(
            "SELECT group_id, writer_id, seq, clock, value_hash, value FROM sync_register_versions
             WHERE table_id = ? AND row_key = ? AND group_id = ? ORDER BY writer_id",
        )
        .bind(merge::table_param(table.id))
        .bind(key)
        .bind(i64::from(group.id.get()))
        .fetch_all(&mut *self.conn)
        .await?;
        let stored = rows
            .iter()
            .map(|row| merge::stored_from_row(row, 0))
            .collect::<SyncResult<Vec<_>>>()?;
        let versions = hydrate::row(self.engine, &mut *self.conn, table, key, stored).await?;
        Ok(merge::winner(self.engine, table, group, versions.iter())
            .and_then(|version| version.value.fields().get(index).cloned()))
    }

    async fn referrers(
        &mut self,
        table: &TableSpec,
        column: &str,
        key: &str,
    ) -> SyncResult<Referrers> {
        let Some((group, index)) = table.groups.iter().find_map(|group| {
            group
                .reference_columns()
                .find(|(_, reference)| reference.column == column)
                .map(|(index, _)| (group, index))
        }) else {
            return Err(corrupt(format!(
                "{}.{column} is not a reference",
                table.name
            )));
        };
        let field = i64::try_from(index).map_err(|_| corrupt("reference field out of range"))?;
        let stored: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT row_key FROM sync_version_refs
             WHERE ref_key = ? AND table_id = ? AND group_id = ? AND field = ? ORDER BY row_key",
        )
        .bind(key)
        .bind(merge::table_param(table.id))
        .bind(i64::from(group.id.get()))
        .bind(field)
        .fetch_all(&mut *self.conn)
        .await?;
        let mut candidates: BTreeSet<String> = stored.into_iter().collect();
        if let Some(overlay) = self.overlay {
            candidates.extend(overlay.rows_with(table.id, group.id));
        }
        let mut live = Vec::new();
        let mut tombstoned = Vec::new();
        for candidate in candidates {
            if self.field(table, &candidate, column).await? != Some(Field::Text(key.to_string())) {
                continue;
            }
            if self
                .overlay
                .is_some_and(|overlay| overlay.created(table.id, &candidate))
            {
                live.push(candidate);
                continue;
            }
            match merge::row_state(&mut *self.conn, table.id, &candidate).await? {
                Some(RowState::Live) => live.push(candidate),
                Some(RowState::Tombstoned) => tombstoned.push(candidate),
                None => {}
            }
        }
        let mut claims = if live.is_empty() { tombstoned } else { live };
        Ok(match claims.len() {
            0 => Referrers::None,
            1 => claims.pop().map_or(Referrers::None, Referrers::One),
            _ => Referrers::Many,
        })
    }
}

/// The space a recorded scope root roots, and whether it is active.
async fn recorded_scope(
    conn: &mut SqliteConnection,
    kind: ScopeKind,
    key: &str,
) -> SyncResult<Option<(SpaceId, bool)>> {
    let row: Option<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT space_id, state FROM sync_scopes WHERE scope_kind = ? AND root_key = ?",
    )
    .bind(kind.as_str())
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|(space, state)| {
        let space = SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored scope space id"))?;
        match state.as_str() {
            "active" => Ok((space, true)),
            "pending" => Ok((space, false)),
            _ => Err(corrupt("stored scope state")),
        }
    })
    .transpose()
}

/// The domain rows on one connection, read as a walk reads merge state. Table and column names
/// come from the manifest, never from input. A field reads as text or bytes, the only kinds a
/// parent reference or a space column holds; any other value reads as unset.
struct Materialized<'a> {
    conn: &'a mut SqliteConnection,
}

impl RowSource for Materialized<'_> {
    async fn any_scope(&mut self) -> SyncResult<bool> {
        Ok(
            sqlx::query_scalar::<_, i64>("SELECT EXISTS (SELECT 1 FROM sync_scopes)")
                .fetch_one(&mut *self.conn)
                .await?
                != 0,
        )
    }

    async fn scope(&mut self, kind: ScopeKind, key: &str) -> SyncResult<Option<(SpaceId, bool)>> {
        recorded_scope(self.conn, kind, key).await
    }

    async fn exists(&mut self, table: &TableSpec, key: &str) -> SyncResult<bool> {
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM \"{}\" WHERE \"{}\" = ?)",
            table.name, table.key_column
        );
        Ok(sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
            .bind(key)
            .fetch_one(&mut *self.conn)
            .await?
            != 0)
    }

    async fn field(
        &mut self,
        table: &TableSpec,
        key: &str,
        column: &str,
    ) -> SyncResult<Option<Field>> {
        if column_position(table, column).is_none() {
            return Err(corrupt(format!("{}.{column} is not a column", table.name)));
        }
        let sql = format!(
            "SELECT CASE typeof(\"{column}\") WHEN 'text' THEN \"{column}\" END,
                    CASE typeof(\"{column}\") WHEN 'blob' THEN \"{column}\" END
             FROM \"{}\" WHERE \"{}\" = ?",
            table.name, table.key_column
        );
        let row: Option<(Option<String>, Option<Vec<u8>>)> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .bind(key)
                .fetch_optional(&mut *self.conn)
                .await?;
        Ok(row.and_then(|(text, bytes)| text.map(Field::Text).or(bytes.map(Field::Blob))))
    }

    async fn referrers(
        &mut self,
        table: &TableSpec,
        column: &str,
        key: &str,
    ) -> SyncResult<Referrers> {
        if !table.groups.iter().any(|group| {
            group
                .reference_columns()
                .any(|(_, reference)| reference.column == column)
        }) {
            return Err(corrupt(format!(
                "{}.{column} is not a reference",
                table.name
            )));
        }
        let sql = format!(
            "SELECT \"{}\" FROM \"{}\" WHERE \"{column}\" = ? ORDER BY 1 LIMIT 2",
            table.key_column, table.name
        );
        let mut claims: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(key)
            .fetch_all(&mut *self.conn)
            .await?;
        Ok(match claims.len() {
            0 => Referrers::None,
            1 => claims.pop().map_or(Referrers::None, Referrers::One),
            _ => Referrers::Many,
        })
    }
}

/// The personal space of the local vault, `None` before one is recorded. A vault database
/// records exactly one personal space, its own vault's.
pub(crate) async fn personal_space(conn: &mut SqliteConnection) -> SyncResult<Option<SpaceId>> {
    let personal: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT space_id FROM sync_spaces WHERE kind = 'personal' LIMIT 2")
            .fetch_all(&mut *conn)
            .await?;
    match personal.as_slice() {
        [] => Ok(None),
        [bytes] => Ok(Some(
            SpaceId::from_slice(bytes).ok_or_else(|| corrupt("stored space id"))?,
        )),
        _ => Err(corrupt("the database records more than one personal space")),
    }
}

/// The shared spaces `space` descends from, nearest first: the parent its signed charter names,
/// that parent's charter parent, and so on, stopping at the personal space, at a space whose
/// charter this replica does not hold, or past [`crate::bind::MAX_SPACE_DEPTH`]. The personal
/// space is never among them. A replica of a child holds every ancestor's charter, since only a
/// member of the parent enrolls in a child, so every replica of `space` reads the same list.
pub async fn shared_ancestors(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<SpaceId>> {
    let mut ancestors = Vec::new();
    let mut charter = crate::authorization::load_charter(conn, space).await?;
    while ancestors.len() < crate::bind::MAX_SPACE_DEPTH {
        let Some(SpaceKind::Shared { parent, .. }) = charter.map(|signed| signed.charter.kind)
        else {
            break;
        };
        if parent == space || ancestors.contains(&parent) {
            break;
        }
        charter = crate::authorization::load_charter(conn, parent).await?;
        if !charter
            .as_ref()
            .is_some_and(|signed| matches!(signed.charter.kind, SpaceKind::Shared { .. }))
        {
            break;
        }
        ancestors.push(parent);
    }
    Ok(ancestors)
}

/// Whether every row that does not name its space lives in the personal space: the vault records
/// no scope root and holds no shared space. A row of a table whose rule names its space (see
/// [`names_space`]) is never covered, since its column may name a space the vault does not hold.
pub(crate) async fn all_personal(conn: &mut SqliteConnection) -> SyncResult<bool> {
    let shared: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sync_scopes)
             OR EXISTS(SELECT 1 FROM sync_spaces WHERE kind = 'shared')",
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(!shared)
}

/// Whether the rows of `table` name their space in a column, [`ScopeRule::InSpace`].
pub(crate) fn names_space(manifest: &Manifest, table: TableId) -> bool {
    manifest
        .scope(table)
        .is_some_and(|scope| matches!(scope.rule, ScopeRule::InSpace(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: &str = "00112233445566778899aabbccddeeff";

    fn text(value: &str) -> Field {
        Field::Text(value.to_owned())
    }

    #[test]
    fn a_canonical_hex_id_or_sixteen_bytes_names_the_space() {
        let space = SpaceId::from_hex(SPACE).unwrap();
        assert_eq!(named_home(Some(&text(SPACE))), Home::Space(space));
        assert_eq!(
            named_home(Some(&Field::Blob(space.as_bytes().to_vec()))),
            Home::Space(space)
        );
    }

    #[test]
    fn a_malformed_id_is_unresolved_and_never_personal() {
        let unresolved = Home::Unresolved(Unresolved::Missing);
        assert_eq!(named_home(Some(&text(&SPACE.to_uppercase()))), unresolved);
        assert_eq!(named_home(Some(&text(&SPACE[1..]))), unresolved);
        assert_eq!(named_home(Some(&text(""))), unresolved);
        assert_eq!(named_home(Some(&Field::Blob(vec![1, 2, 3]))), unresolved);
    }

    #[test]
    fn a_missing_or_null_column_is_unresolved_and_never_personal() {
        let unresolved = Home::Unresolved(Unresolved::Missing);
        assert_eq!(named_home(None), unresolved);
        assert_eq!(named_home(Some(&Field::Null)), unresolved);
        assert_eq!(named_home(Some(&Field::Integer(0))), unresolved);
    }
}
