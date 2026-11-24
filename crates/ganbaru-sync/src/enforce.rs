//! Write rules: what the capabilities of the person behind a writer let it change.
//!
//! Every change of an operation is judged against the write rule of its table and the
//! capabilities its writer's person held at the operation's authorization revision
//! (invariant 3). A column that names an author equals the writer's person and never changes
//! after the create, and a person column names the writer's person or no person (invariant 4).
//! Nothing is granted by default: a writer whose device the selected chain does not name, a
//! person without a grant at the revision, a table without a write rule written by anyone but
//! the owner, and a requirement no known capability meets are all denied (invariant 13).
//!
//! A decision reads only the operation, the people the selected chain derives up to the
//! operation's revision, the scope roots the log binds, and the versions the operation saw:
//! versions of groups fixed at creation that its own context covers, which every replica that
//! applies the operation holds (invariant 15). The seal runs the same judge over planned
//! changes with the local merge state, which the sealed context covers, so an honest writer
//! never seals a change its receivers hold.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    Capabilities, Change, ChangeAction, Field, Seq, SpaceId, TableId, VersionVector, WriterId,
};
use sqlx::SqliteConnection;

use crate::error::{SyncResult, corrupt};
use crate::manifest::TableSpec;
use crate::manifest::scopes::{Capability, ScopeRule, WriteRule};
use crate::merge::{self, Version};
use crate::scope::column_position;
use crate::{Engine, authorization};

/// Why a change is denied.
pub(crate) type Denial = &'static str;

/// A writer whose device the selected chain does not name with a person.
const NO_PERSON: Denial = "writer has no person";
/// The person lacks the capability the table's write rule asks for.
const CAPABILITY: Denial = "capability not held";
/// A personal table, or a table without a write rule, written by someone other than the owner.
const OWNER_ONLY: Denial = "only the owner writes this table";
/// A change or deletion of a row of an append-only table.
const APPEND_ONLY: Denial = "append-only row changed";
/// An author column that does not name the writer's person.
const AUTHOR: Denial = "author column names another person";
/// A person column that names another person.
const PERSON: Denial = "person column names another person";

/// The capability bit of a manifest capability.
pub(crate) const fn capability_bits(capability: Capability) -> Capabilities {
    match capability {
        Capability::Comment => Capabilities::COMMENT,
        Capability::EditTasks => Capabilities::EDIT_TASKS,
        Capability::EditNotes => Capabilities::EDIT_NOTES,
        Capability::ManageChannels => Capabilities::MANAGE_CHANNELS,
        Capability::Invite => Capabilities::INVITE,
        Capability::ManageMembers => Capabilities::MANAGE_MEMBERS,
        Capability::ManageSpace => Capabilities::MANAGE_SPACE,
    }
}

/// The person behind a device in one space, as the selected chain derives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Person {
    /// The person's key.
    pub(crate) key: PersonPublicKey,
    /// The id domain rows name the person by: the contact id of the key.
    pub(crate) id: String,
    /// Whether the person is the space's owner, who holds every capability.
    pub(crate) owner: bool,
}

/// The person the selected chain of `space` maps `device_id` to, or `None` when the chain does
/// not name the device.
pub(crate) async fn device_person(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
) -> SyncResult<Option<Person>> {
    let row: Option<(Option<Vec<u8>>, Option<i64>)> = sqlx::query_as(
        "SELECT d.person_key, p.is_owner FROM sync_devices d
         LEFT JOIN sync_people p ON p.space_id = d.space_id AND p.person_key = d.person_key
         WHERE d.space_id = ? AND d.device_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((Some(key), owner)) = row else {
        return Ok(None);
    };
    let key = PersonPublicKey::from_slice(&key).map_err(|_| corrupt("stored device person"))?;
    Ok(Some(Person {
        id: key.contact_id(),
        key,
        owner: owner == Some(1),
    }))
}

/// The capabilities `person` held in `space` at `revision`: every bit for the owner, otherwise
/// the effective capabilities of the latest entry at or below the revision that changed them,
/// and none before the person was admitted. It reads only what the selected chain derives.
pub(crate) async fn capabilities_at(
    conn: &mut SqliteConnection,
    space: SpaceId,
    person: &Person,
    revision: u64,
) -> SyncResult<Capabilities> {
    if person.owner {
        return Ok(authorization::OWNER_CAPABILITIES);
    }
    let revision = i64::try_from(revision).unwrap_or(i64::MAX);
    let bits: Option<i64> = sqlx::query_scalar(
        "SELECT capabilities FROM sync_person_access
         WHERE space_id = ? AND person_key = ? AND revision <= ?
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.key.as_bytes().as_slice())
    .bind(revision)
    .fetch_optional(&mut *conn)
    .await?;
    bits.map_or(Ok(Capabilities::NONE), |bits| {
        u32::try_from(bits)
            .map(Capabilities::from_bits)
            .map_err(|_| corrupt("stored capabilities out of range"))
    })
}

/// Which versions of a row a judged change saw.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Seen<'a> {
    /// A replicated operation: its writer's earlier versions and those its context covers.
    Operation {
        writer: WriterId,
        seq: Seq,
        context: &'a VersionVector,
    },
    /// A planned change of the local writer: every version the local merge state holds.
    Local,
}

impl Seen<'_> {
    fn covers(&self, version: &Version) -> bool {
        self.covers_op(version.writer, version.seq)
    }

    fn covers_op(&self, by: WriterId, at: Seq) -> bool {
        match self {
            Self::Operation {
                writer,
                seq,
                context,
            } => (by == *writer && at < *seq) || context.covers(&by, at),
            Self::Local => true,
        }
    }
}

/// What one writer may change in one space at one revision.
#[derive(Debug, Clone)]
pub(crate) struct Judge {
    space: SpaceId,
    /// Whether `space` is the personal space.
    personal: bool,
    person: Option<Person>,
    held: Capabilities,
}

impl Judge {
    /// The judge of changes a writer of `device_id` sealed at `revision` into `space`.
    pub(crate) async fn load(
        conn: &mut SqliteConnection,
        space: SpaceId,
        device_id: &str,
        revision: u64,
    ) -> SyncResult<Self> {
        let person = device_person(conn, space, device_id).await?;
        let held = match &person {
            Some(person) => capabilities_at(conn, space, person, revision).await?,
            None => Capabilities::NONE,
        };
        let personal = crate::scope::personal_space(conn).await? == Some(space);
        Ok(Self {
            space,
            personal,
            person,
            held,
        })
    }

    /// The capabilities the judge's writer holds.
    pub(crate) fn held(&self) -> Capabilities {
        self.held
    }

    /// Why `change` is denied, or `None` when its table's write rule allows it. With `bound`
    /// false only the rule's capability and the values the change writes are judged, not the
    /// versions it saw: a change containment skipped lives in another space here.
    pub(crate) async fn denies(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        change: &Change,
        siblings: &[Change],
        seen: Seen<'_>,
        bound: bool,
    ) -> SyncResult<Option<Denial>> {
        let Some(person) = &self.person else {
            return Ok(Some(NO_PERSON));
        };
        // The owner's personal space holds only the owner's own rows.
        if person.owner && self.personal {
            return Ok(None);
        }
        // A cascade follows a deletion the rules already judged.
        if cascades(conn, change, siblings, seen).await? {
            return Ok(None);
        }
        let table = engine
            .manifest()
            .table(change.table)
            .ok_or_else(|| corrupt("judged change of an unknown table"))?;
        let scope = engine.manifest().scope(change.table);
        let Some(rule) = scope.and_then(|scope| scope.write) else {
            return Ok((!person.owner).then_some(OWNER_ONLY));
        };
        let required = match rule.at_root {
            Some(at_root)
                if roots_space(conn, scope.map(|scope| scope.rule), self.space, change).await? =>
            {
                at_root
            }
            _ => rule.capability,
        };
        if !self.held.grants(capability_bits(required)) {
            return Ok(Some(CAPABILITY));
        }
        if rule.append_only && change.action != ChangeAction::Create {
            return Ok(Some(APPEND_ONLY));
        }
        if let Some(denial) = self
            .bound_columns(engine, conn, table, rule, change, seen, bound)
            .await?
        {
            return Ok(Some(denial));
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    async fn bound_columns(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        rule: WriteRule,
        change: &Change,
        seen: Seen<'_>,
        bound: bool,
    ) -> SyncResult<Option<Denial>> {
        let Some(person) = &self.person else {
            return Ok(Some(NO_PERSON));
        };
        if let Some(column) = rule.author {
            // Written, the author is the writer; seen, it was the writer all along, unless a
            // holder of manage_space deletes the row.
            if written(table, change, column).is_some_and(|value| !names(value, &person.id)) {
                return Ok(Some(AUTHOR));
            }
            if change.action == ChangeAction::Create {
                if written(table, change, column).is_none() {
                    return Ok(Some(AUTHOR));
                }
            } else if bound {
                let moderates = change.action == ChangeAction::Tombstone
                    && self.held.grants(Capabilities::MANAGE_SPACE);
                let author = seen_value(engine, conn, table, change, column, seen).await?;
                if !moderates && !author.is_some_and(|value| names(&value, &person.id)) {
                    return Ok(Some(AUTHOR));
                }
            }
        }
        if let Some(column) = rule.person {
            let value = written(table, change, column);
            if value.is_some_and(|value| names_person(value) && !names(value, &person.id)) {
                return Ok(Some(PERSON));
            }
            // A change that leaves the person column as it is changes a row bound to the person
            // the column names, so only that person makes it. A create writes every group, so
            // an honest writer has seen a version of the column.
            if value.is_none() && bound && change.action != ChangeAction::Create {
                let value = seen_value(engine, conn, table, change, column, seen).await?;
                if value.is_none_or(|value| names_person(&value) && !names(&value, &person.id)) {
                    return Ok(Some(PERSON));
                }
            }
        }
        Ok(None)
    }
}

/// Whether `change` is a tombstone that follows the deletion of its cause: the same operation
/// tombstones the cause row, or a tombstone of it among the versions `seen` covers exists.
async fn cascades(
    conn: &mut SqliteConnection,
    change: &Change,
    siblings: &[Change],
    seen: Seen<'_>,
) -> SyncResult<bool> {
    let (ChangeAction::Tombstone, Some(cause)) = (change.action, &change.cause) else {
        return Ok(false);
    };
    if siblings.iter().any(|sibling| {
        sibling.action == ChangeAction::Tombstone
            && sibling.table == cause.table
            && sibling.row == cause.row
    }) {
        return Ok(true);
    }
    let tombstones: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_tombstones WHERE table_id = ? AND row_key = ?",
    )
    .bind(i64::from(cause.table.0))
    .bind(cause.row.as_str())
    .fetch_all(&mut *conn)
    .await?;
    for (writer, seq) in tombstones {
        let writer = crate::log::writer_id(&writer)?;
        let seq = crate::log::stored_u64(seq, "tombstone sequence")?;
        if seen.covers_op(writer, seq) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the row of `change` roots `space` by the scope roots the log binds.
async fn roots_space(
    conn: &mut SqliteConnection,
    rule: Option<ScopeRule>,
    space: SpaceId,
    change: &Change,
) -> SyncResult<bool> {
    let Some(ScopeRule::Root { kind, .. }) = rule else {
        return Ok(false);
    };
    let rooted: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sync_scopes WHERE scope_kind = ? AND root_key = ? AND space_id = ?",
    )
    .bind(kind.as_str())
    .bind(change.row.as_str())
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(rooted.is_some())
}

/// The field `change` writes for `column`: the row key for the key column, `None` when the
/// change does not write the column's group.
fn written<'c>(table: &TableSpec, change: &'c Change, column: &str) -> Option<&'c Field> {
    if column == table.key_column {
        return None;
    }
    let (group, index) = column_position(table, column)?;
    change
        .groups
        .iter()
        .find(|value| value.group == group.id)
        .and_then(|value| value.value.fields().get(index))
}

/// The value of `column` in the winning version, among those `seen` covers, of the column's
/// group, or the row key for the key column.
async fn seen_value(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: &TableSpec,
    change: &Change,
    column: &str,
    seen: Seen<'_>,
) -> SyncResult<Option<Field>> {
    if column == table.key_column {
        return Ok(Some(Field::Text(change.row.as_str().to_string())));
    }
    let Some((group, index)) = column_position(table, column) else {
        return Ok(None);
    };
    let versions = merge::versions(engine, conn, table.id, change.row.as_str()).await?;
    let candidates = versions
        .iter()
        .filter(|version| version.group == group.id && seen.covers(version));
    Ok(merge::winner(engine, table, group, candidates)
        .and_then(|version| version.value.fields().get(index).cloned()))
}

fn names(field: &Field, person_id: &str) -> bool {
    matches!(field, Field::Text(text) if text == person_id)
}

/// Whether a field names a person, rather than an agent or nobody.
fn names_person(field: &Field) -> bool {
    matches!(field, Field::Text(text) if ganbaru_contacts::is_contact_id(text))
}

/// The first change of one operation `judge` denies, with why. `bound` tells whether a change's
/// row lives in the judged space here, see [`Judge::denies`].
pub(crate) async fn first_denial(
    engine: &Engine,
    conn: &mut SqliteConnection,
    judge: &Judge,
    changes: &[Change],
    bound: impl Fn(&Change) -> bool,
    seen: Seen<'_>,
) -> SyncResult<Option<(TableId, Denial)>> {
    for change in changes {
        if let Some(denial) = judge
            .denies(engine, conn, change, changes, seen, bound(change))
            .await?
        {
            return Ok(Some((change.table, denial)));
        }
    }
    Ok(None)
}

impl Engine {
    /// Whether a writer of `device_id` holds `capability` in `space` at the selected revision,
    /// so the app offers only the edits its seal would carry. The owner holds every capability;
    /// a device the selected chain does not name holds none.
    pub async fn can(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        device_id: &str,
        capability: Capability,
    ) -> SyncResult<bool> {
        let revision = authorization::selected_revision(conn, space).await?;
        let judge = Judge::load(conn, space, device_id, revision).await?;
        Ok(judge.held().grants(capability_bits(capability)))
    }
}
