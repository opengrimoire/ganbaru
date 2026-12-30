//! Write rules: what the capabilities of the person behind a writer let it change.
//!
//! Every change of an operation is judged against the write rule of its table and the
//! capabilities its writer's person held at the operation's authorization revision
//! (invariant 3). An author column names the writer's person at the create, and only the
//! row's creator changes the row afterwards; an editor column names the writer's person or no
//! one (invariant 4). A decision, such as accepting a suggestion, writes only the decided state
//! of a row someone else created, takes its own capability, and names its decider the same way.
//! A column names a person by the person's contact id; a rule that lets a person speak for
//! their agents also accepts an agent that person published, whose id names its owner. Any
//! other agent id is denied in a shared space. Nothing is granted by default: a writer whose
//! device the selected chain does not name, a person without a grant at the revision, a table
//! without a write rule written by anyone but the owner, and a requirement no known capability
//! meets are all denied (invariant 13).
//!
//! A decision reads only the operation, the later operations of the chain it continues, the
//! people the selected chain derives up to the operation's revision, the space's charter, the
//! scope roots the log binds, the writers the log records, and what the operation saw: versions of groups fixed at
//! creation and tombstones that its own context covers, which every replica that applies the
//! operation holds and never prunes (invariant 15). The seal runs the same judge over planned
//! changes with the local merge state, which the sealed context covers, so an honest writer
//! never seals a change its receivers hold.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::chat_agents::{
    is_person_participant_key, participant_person, published_agent_owner,
};
use ganbaru_sync_contracts::{
    Capabilities, Change, ChangeAction, Field, ScopeKind, Seq, SpaceId, SpaceKind, TableId,
    VersionVector, WriterId, key_commits_to,
};
use sqlx::SqliteConnection;

use crate::error::{SyncResult, corrupt};
use crate::manifest::scopes::{
    Capability, Decision, MAX_SCOPE_DEPTH, Parent, ScopeRule, WriteRule,
};
use crate::manifest::{MergeKind, OnDelete, TableSpec};
use crate::merge::{self, Version};
use crate::scope::{Home, Resolver, Unresolved, column_position};
use crate::{Engine, authorization};

/// Why a change is denied.
pub(crate) type Denial = &'static str;

/// A writer whose device the selected chain does not name with a person.
const NO_PERSON: Denial = "writer has no person";
/// The person lacks the capability the table's write rule asks for.
pub(crate) const CAPABILITY: Denial = "capability not held";
/// A personal table, or a table without a write rule, written by someone other than the owner.
const OWNER_ONLY: Denial = "only the owner writes this table";
/// A change or deletion of a row of an append-only table.
const APPEND_ONLY: Denial = "append-only row changed";
/// A create of a creator-bound row whose key does not commit to the writer's person.
pub(crate) const CREATOR_KEY: Denial = "row key commits to another person";
/// A create of the root row of a space, or of a channel or conversation in a space hung from
/// one, by someone other than the space's owner, under a key that does not commit to the
/// writer's person.
pub(crate) const ROOT_CREATE: Denial = "only the owner creates a space's root";
/// An author column naming someone else, or a change of a row someone else created.
pub(crate) const AUTHOR: Denial = "row of another person";
/// A deletion of a row that other people's rows cascade from, without the capability its rule
/// asks for deleting it.
const DELETION: Denial = "deletion takes rows of others";
/// An editor column that names someone else.
pub(crate) const EDITOR: Denial = "editor column names another person";
/// A decision column that names someone else, or any person at the row's create.
pub(crate) const DECISION: Denial = "decision column names another person";
/// A participant column naming an agent that is not published, or another person's agent where
/// only the writer's own may stand.
const PARTICIPANT: Denial = "participant column names an agent the writer does not speak for";
/// A row of a table whose rows hold device-local values, in a shared space.
const DEVICE_LOCAL: Denial = "device-local row in a shared space";
/// A column naming a row that does not live in the row's space.
pub(crate) const OUTSIDE_SPACE: Denial = "names a row outside the space";
/// A row filed under, or taken from, a row of a table the space roots none of, by someone other
/// than the owner.
pub(crate) const ANCHORED: Denial = "files the row under a row the space does not carry";
/// A column a shared space holds only empty, written with a value.
pub(crate) const WITHHELD: Denial = "personal value in a shared space";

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
        // Membership is not a mask bit: [`Judge::grants`] decides it from the admission record.
        Capability::Member => Capabilities::NONE,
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

/// Whether `change` creates a row of the creator-bound `table` under a key that does not commit
/// to `person_id`. The check reads only the change, never the rows it saw.
fn creates_under_another_key(table: &TableSpec, change: &Change, person_id: &str) -> bool {
    table.creator_bound
        && change.action == ChangeAction::Create
        && !key_commits_to(change.row.as_str(), person_id)
}

/// The Chat scope kinds whose spaces only their owner creates channels and conversations in.
const CHAT_ROOTS: [ScopeKind; 2] = [ScopeKind::ChatChannel, ScopeKind::ChatConversation];

/// The rows that root spaces, as the log of one space names them: the row its charter hangs it
/// from, and every root its log bound into another space up to a revision. The charter is
/// signed and never changes, and the binds are entries of the log, so every replica that
/// reached the revision reads the same roots whatever order the operations arrived in.
#[derive(Debug, Clone, Default)]
pub(crate) struct SpaceRoots {
    /// Whether the charter hangs the space from a Chat channel or conversation.
    chat: bool,
    /// The scope kind and key of each root.
    rows: Vec<(ScopeKind, String)>,
}

impl SpaceRoots {
    /// The roots `space` names up to `revision`, or up to its head when `None`.
    pub(crate) async fn load(
        conn: &mut SqliteConnection,
        space: SpaceId,
        revision: Option<u64>,
    ) -> SyncResult<Self> {
        let mut roots = Self::default();
        if let Some(charter) = authorization::load_charter(conn, space).await?
            && let SpaceKind::Shared { root, .. } = &charter.charter.kind
        {
            roots.chat = CHAT_ROOTS.contains(&root.kind);
            roots.rows.push((root.kind, root.key.as_str().to_string()));
        }
        let through = revision.map_or(i64::MAX, |revision| {
            i64::try_from(revision).unwrap_or(i64::MAX)
        });
        let bound: Vec<(String, String)> = sqlx::query_as(
            "SELECT scope_kind, root_key FROM sync_binds WHERE space_id = ? AND revision <= ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(through)
        .fetch_all(&mut *conn)
        .await?;
        for (kind, key) in bound {
            let kind =
                ScopeKind::from_name(&kind).ok_or_else(|| corrupt("stored bind scope kind"))?;
            roots.rows.push((kind, key));
        }
        Ok(roots)
    }

    /// The roots of a space whose charter hangs it from the row `key` of `kind`, with no binds.
    #[cfg(test)]
    pub(crate) fn hung_from(kind: ScopeKind, key: &str) -> Self {
        Self {
            chat: CHAT_ROOTS.contains(&kind),
            rows: vec![(kind, key.to_string())],
        }
    }

    /// Whether `person` creates one of the roots, or a channel or conversation in a space hung
    /// from one, without owning the space and under a key that does not commit to the person.
    /// A Create is never judged against the authorship of the row it replaces, so without this
    /// rule a member could re-Create a root under its plain key and win the merge with a later
    /// clock, moving it out of its project or putting it away.
    fn created_by_another(&self, engine: &Engine, change: &Change, person: &Person) -> bool {
        let table = |kind: ScopeKind| crate::bind::root_table(engine, kind) == Some(change.table);
        change.action == ChangeAction::Create
            && !person.owner
            && !key_commits_to(change.row.as_str(), &person.id)
            && ((self.chat && CHAT_ROOTS.into_iter().any(table))
                || self
                    .rows
                    .iter()
                    .any(|(kind, key)| key == change.row.as_str() && table(*kind)))
    }
}

/// Why every peer would hold a writer of `device_id` sealing `change` into `space`, or `None`
/// when no peer refuses it on its key. [`CREATOR_KEY`]: the change creates a creator-bound row,
/// outside the owner's personal space, or a scope root in the creator-bound form, outside the
/// personal space, under a key that does not commit to the device's person. [`ROOT_CREATE`]:
/// it creates a root the space's log names, or a channel or conversation in a space hung from
/// one, see [`SpaceRoots`]. A device the chain names with no person is refused too, since peers
/// deny all of its changes.
pub(crate) async fn refused_create(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: &TableSpec,
    change: &Change,
    device_id: &str,
) -> SyncResult<Option<Denial>> {
    let roots = matches!(
        engine.manifest().scope(table.id).map(|scope| scope.rule),
        Some(ScopeRule::Root { .. })
    );
    if !(table.creator_bound || roots) || change.action != ChangeAction::Create {
        return Ok(None);
    }
    let Some(person) = device_person(conn, space, device_id).await? else {
        return Ok(Some(NO_PERSON));
    };
    let personal = crate::scope::personal_space(conn).await? == Some(space);
    if person.owner && personal {
        return Ok(None);
    }
    if creates_under_another_key(table, change, &person.id)
        || (!personal && crate::bind::creates_root_of_another(engine, change, &person.id))
    {
        return Ok(Some(CREATOR_KEY));
    }
    if SpaceRoots::load(conn, space, None)
        .await?
        .created_by_another(engine, change, &person)
    {
        return Ok(Some(ROOT_CREATE));
    }
    Ok(None)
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

/// The person who owned `space` at `revision` by the selected chain: the latest owner the
/// chain names at or below the revision, see `sync_space_owners`.
pub(crate) async fn owner_at(
    conn: &mut SqliteConnection,
    space: SpaceId,
    revision: u64,
) -> SyncResult<Option<PersonPublicKey>> {
    let revision = i64::try_from(revision).unwrap_or(i64::MAX);
    let key: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT person_key FROM sync_space_owners
         WHERE space_id = ? AND revision <= ?
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(revision)
    .fetch_optional(&mut *conn)
    .await?;
    key.map(|key| PersonPublicKey::from_slice(&key).map_err(|_| corrupt("stored space owner")))
        .transpose()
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

/// Whether `person` is a member of `space` at `revision`: the owner at that revision, or a person
/// whose latest access change at or below the revision left them a grant. It reads the access
/// history the selected chain derives, so a later removal, readmission, or transfer of ownership
/// never changes how an operation sealed at `revision` is judged.
pub(crate) async fn member_at(
    conn: &mut SqliteConnection,
    space: SpaceId,
    person: &Person,
    revision: u64,
) -> SyncResult<bool> {
    if person.owner {
        return Ok(true);
    }
    let revision = i64::try_from(revision).unwrap_or(i64::MAX);
    let member: Option<i64> = sqlx::query_scalar(
        "SELECT member FROM sync_person_access
         WHERE space_id = ? AND person_key = ? AND revision <= ?
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.key.as_bytes().as_slice())
    .bind(revision)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(member == Some(1))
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

/// The changes a judged change may follow by cascade: those of its own operation, and the
/// tombstones of the later operations of the chain it continues, which every replica stores
/// before the chain applies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Siblings<'a> {
    pub(crate) own: &'a [Change],
    pub(crate) later: &'a [Change],
}

impl<'a> Siblings<'a> {
    /// Changes of one operation, with no later operations.
    pub(crate) fn of(own: &'a [Change]) -> Self {
        Self { own, later: &[] }
    }

    /// Whether the operation itself creates row `key` of `table`.
    fn creates(&self, table: TableId, key: &str) -> bool {
        self.own.iter().any(|change| {
            change.action == ChangeAction::Create
                && change.table == table
                && change.row.as_str() == key
        })
    }

    fn tombstone(&self, table: TableId, key: &str) -> Option<&'a Change> {
        self.own.iter().chain(self.later).find(|change| {
            change.action == ChangeAction::Tombstone
                && change.table == table
                && change.row.as_str() == key
        })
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
    /// Whether the writer is a member of `space` at the judged revision.
    member: bool,
    /// Whether the judged changes restate rows a share moves into `space`, so every create
    /// among the siblings is a row of the space whatever home its walk reads before the bind.
    restates: bool,
    /// The roots the log of `space` names up to the judged revision.
    roots: SpaceRoots,
    /// The shared spaces `space` descends from, see [`crate::scope::shared_ancestors`].
    ancestors: Vec<SpaceId>,
}

impl Judge {
    /// The judge of changes a writer of `device_id` sealed at `revision` into `space`.
    pub(crate) async fn load(
        conn: &mut SqliteConnection,
        space: SpaceId,
        device_id: &str,
        revision: u64,
    ) -> SyncResult<Self> {
        // Ownership moves with a transfer, so the writer is judged as the owner only at the
        // revisions it owned the space. The space's kind and its scope roots never move, so
        // `personal` and the roots the rules read need no revision.
        let mut person = device_person(conn, space, device_id).await?;
        if let Some(person) = &mut person {
            person.owner = owner_at(conn, space, revision).await? == Some(person.key);
        }
        let held = match &person {
            Some(person) => capabilities_at(conn, space, person, revision).await?,
            None => Capabilities::NONE,
        };
        let member = match &person {
            Some(person) => member_at(conn, space, person, revision).await?,
            None => false,
        };
        let personal = crate::scope::personal_space(conn).await? == Some(space);
        let roots = SpaceRoots::load(conn, space, Some(revision)).await?;
        let ancestors = crate::scope::shared_ancestors(conn, space).await?;
        Ok(Self {
            space,
            personal,
            person,
            held,
            member,
            restates: false,
            roots,
            ancestors,
        })
    }

    /// The judge of the person `key` as the owner of the shared space `space`, who holds every
    /// capability: what the write rules leave the founder of a space whatever its log grants.
    /// It judges the restatement of the rows a share moves, so a reference to a row the same
    /// restatement creates counts as inside the space.
    pub(crate) fn owner(space: SpaceId, key: PersonPublicKey) -> Self {
        Self {
            space,
            personal: false,
            person: Some(Person {
                id: key.contact_id(),
                key,
                owner: true,
            }),
            held: authorization::OWNER_CAPABILITIES,
            member: true,
            restates: true,
            roots: SpaceRoots::default(),
            ancestors: Vec::new(),
        }
    }

    /// Whether the writer holds `capability`: a mask bit, or for [`Capability::Member`] admission
    /// to the space at the judged revision.
    pub(crate) fn grants(&self, capability: Capability) -> bool {
        match capability {
            Capability::Member => self.member,
            other => self.held.grants(capability_bits(other)),
        }
    }

    /// The judge of the person `key`, a member of the shared space `space` who is not its owner
    /// and holds `held`.
    #[cfg(test)]
    pub(crate) fn member(space: SpaceId, key: PersonPublicKey, held: Capabilities) -> Self {
        Self {
            space,
            personal: false,
            person: Some(Person {
                id: key.contact_id(),
                key,
                owner: false,
            }),
            held,
            member: true,
            restates: false,
            roots: SpaceRoots::default(),
            ancestors: Vec::new(),
        }
    }

    /// The judge with the shared spaces its space descends from replaced by `ancestors`.
    pub(crate) fn with_ancestors(mut self, ancestors: Vec<SpaceId>) -> Self {
        self.ancestors = ancestors;
        self
    }

    /// The judge with the space's roots replaced by `roots`.
    #[cfg(test)]
    pub(crate) fn with_roots(mut self, roots: SpaceRoots) -> Self {
        self.roots = roots;
        self
    }

    /// The capabilities the judge's writer holds.
    #[cfg(test)]
    pub(crate) fn held(&self) -> Capabilities {
        self.held
    }

    /// Why `change` is denied, or `None` when its table's write rule allows it. With `bound`
    /// false only the rule's capability and the values the change writes are judged, not the
    /// versions it saw: a change containment skipped lives in another space here.
    ///
    /// The capability always decides. A tombstone that follows a deletion, see
    /// [`Self::follows_deletion`], is exempt only from the append-only rule, the author
    /// binding, and the rule's deletion capability, as the row goes with its parent on every
    /// replica anyway.
    pub(crate) async fn denies(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        change: &Change,
        siblings: Siblings<'_>,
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
        let (table, rule) = match self.rule(engine, conn, change).await? {
            Ok(found) => found,
            Err(denial) => return Ok(Some(denial)),
        };
        let Some(denial) = self
            .bindings(engine, conn, table, rule, change, siblings, seen, bound)
            .await?
        else {
            return Ok(None);
        };
        if denial != CREATOR_KEY
            && denial != EDITOR
            && denial != PARTICIPANT
            && denial != DECISION
            && self
                .follows_deletion(engine, conn, change, siblings, seen, bound)
                .await?
        {
            return Ok(None);
        }
        Ok(Some(denial))
    }

    /// The table and write rule of `change` when the writer holds the capability the rule asks
    /// for, otherwise why not.
    async fn rule(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        change: &Change,
    ) -> SyncResult<Result<(&'static TableSpec, WriteRule), Denial>> {
        let owner = self.person.as_ref().is_some_and(|person| person.owner);
        let table = engine
            .manifest()
            .table(change.table)
            .ok_or_else(|| corrupt("judged change of an unknown table"))?;
        let scope = engine.manifest().scope(change.table);
        let Some(rule) = scope.and_then(|scope| scope.write) else {
            return Ok(if owner {
                Ok((table, WriteRule::needs(Capability::ManageSpace)))
            } else {
                Err(OWNER_ONLY)
            });
        };
        if rule.device_local {
            return Ok(Err(DEVICE_LOCAL));
        }
        let decision = rule
            .decision
            .filter(|decision| decides(table, change, decision));
        let required = match (decision, rule.at_root, rule.activity) {
            (Some(decision), _, _) => decision.capability,
            (None, Some(at_root), _)
                if !writes_only(table, change, rule.open_at_root)
                    && roots_space(conn, scope.map(|scope| scope.rule), self.space, change)
                        .await? =>
            {
                at_root
            }
            (None, _, Some((capability, columns)))
                if writes_only_columns(table, change, columns) =>
            {
                capability
            }
            _ => rule.capability,
        };
        if !self.grants(required) {
            return Ok(Err(CAPABILITY));
        }
        // Judged from the operation and the scope roots the log binds alone, so it holds
        // whether or not the change is bound here and whatever rows the replica holds.
        if !owner && moves_anchor(engine, conn, self.space, table, change, rule.anchored).await? {
            return Ok(Err(ANCHORED));
        }
        // Any other later write of the decided state takes the decision's capability too.
        if let Some(other) = rule.decision
            && decision.is_none()
            && change.action != ChangeAction::Create
            && other
                .groups
                .first()
                .is_some_and(|group| writes_group(table, change, group))
            && !self.grants(other.capability)
        {
            return Ok(Err(CAPABILITY));
        }
        Ok(Ok((table, rule)))
    }

    /// Why the rule's append-only flag, author, editor, participant, creator, parent author or
    /// creator, or in-space columns, or its withheld columns, deny `change`.
    #[allow(clippy::too_many_arguments)]
    async fn bindings(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        rule: WriteRule,
        change: &Change,
        siblings: Siblings<'_>,
        seen: Seen<'_>,
        bound: bool,
    ) -> SyncResult<Option<Denial>> {
        let Some(person) = &self.person else {
            return Ok(Some(NO_PERSON));
        };
        if rule.append_only && change.action != ChangeAction::Create {
            return Ok(Some(APPEND_ONLY));
        }
        // The key names its creator, so a create under a key another person minted is refused
        // whether or not the writer saw that person's row: the check reads only the operation.
        if creates_under_another_key(table, change, &person.id)
            || (!self.personal && crate::bind::creates_root_of_another(engine, change, &person.id))
        {
            return Ok(Some(CREATOR_KEY));
        }
        // A Create replaces a row whatever its authorship, so the rows that root spaces are left
        // to the owner, judged from the charter and the binds the log holds at the revision.
        if self.roots.created_by_another(engine, change, person) {
            return Ok(Some(ROOT_CREATE));
        }
        // Other people's rows cascade from the row, so deleting it outright takes the rule's
        // deletion capability, not only the one that writes it.
        if deletes(table, change)
            && let Some(capability) = rule.deletion
            && !self.grants(capability)
        {
            return Ok(Some(DELETION));
        }
        if let Some(decision) = rule.decision {
            // A create records no decision; a decision names its own decider or no one.
            let create = change.action == ChangeAction::Create;
            let names_other = decision.columns.iter().any(|column| {
                written(table, change, column).is_some_and(|value| {
                    *value != Field::Null && (create || !names(value, &person.id, false))
                })
            });
            if names_other {
                return Ok(Some(DECISION));
            }
        }
        // A Create of a row that already has a creator among the versions it saw is judged as a
        // Write of that row: it keeps the creator, and only the creator re-sends it.
        let recreates = change.action == ChangeAction::Create
            && bound
            && (rule.author.is_some() || !rule.creator_columns.is_empty())
            && self
                .created_by(engine, conn, table, change.row.as_str(), seen)
                .await?
                .is_some();
        let decided = rule
            .decision
            .is_some_and(|decision| decides(table, change, &decision));
        if let Some(column) = rule.author.filter(|_| !decided) {
            let value = written(table, change, column);
            if change.action == ChangeAction::Create {
                let named = if column == table.key_column {
                    change.row.as_str() == person.id
                } else {
                    value.is_some_and(|value| names(value, &person.id, rule.on_behalf))
                };
                if !named {
                    return Ok(Some(AUTHOR));
                }
            }
            if change.action != ChangeAction::Create || recreates {
                // A later write keeps the creator or clears the column, as removing the
                // creator's participant does.
                if value.is_some_and(|value| {
                    *value != Field::Null && !names(value, &person.id, rule.on_behalf)
                }) {
                    return Ok(Some(AUTHOR));
                }
                // Deleting another person's row is moderation, which takes the rule's deletion
                // capability, or managing the space when the rule names none.
                let moderates = change.action == ChangeAction::Tombstone
                    && self.grants(rule.deletion.unwrap_or(Capability::ManageSpace));
                if bound && !moderates {
                    let creator = self
                        .creator(engine, conn, table, change.row.as_str(), column, seen)
                        .await?;
                    if !creator
                        .as_deref()
                        .is_some_and(|creator| speaks_for(creator, &person.id, rule.on_behalf))
                    {
                        return Ok(Some(AUTHOR));
                    }
                }
            }
        }
        if let Some(column) = rule.editor
            && written(table, change, column)
                .is_some_and(|value| *value != Field::Null && !names(value, &person.id, false))
        {
            return Ok(Some(EDITOR));
        }
        let columns = (rule.participants.iter().map(|column| (*column, true)))
            .chain(rule.mentions.iter().map(|column| (*column, false)));
        for (column, own) in columns {
            match written(table, change, column) {
                None | Some(Field::Null) => {}
                Some(Field::Text(text)) if names_participant(text, &person.id, own) => {}
                Some(_) => return Ok(Some(PARTICIPANT)),
            }
        }
        for (owned, column) in rule.owned_mentions {
            if !owned_rows_name_participants(table, change, owned, column) {
                return Ok(Some(PARTICIPANT));
            }
        }
        // An attribution names the writer, or keeps what the row held, as clearing the source
        // item of a note keeps its proposer.
        for column in rule.attributed {
            let Some(value) = written(table, change, column) else {
                continue;
            };
            let kept = change.action != ChangeAction::Create
                && (!bound
                    || seen_field(engine, conn, table, change.row.as_str(), column, seen)
                        .await?
                        .as_ref()
                        == Some(value));
            if *value != Field::Null && !names(value, &person.id, true) && !kept {
                return Ok(Some(PARTICIPANT));
            }
        }
        for column in rule.withheld {
            match written(table, change, column) {
                None | Some(Field::Null) => {}
                Some(Field::Text(text)) if text.is_empty() => {}
                Some(_) => return Ok(Some(WITHHELD)),
            }
        }
        if !bound {
            return Ok(None);
        }
        if (change.action == ChangeAction::Write || recreates)
            && rule
                .creator_columns
                .iter()
                .any(|column| written(table, change, column).is_some())
            && !self.grants(rule.deletion.unwrap_or(Capability::ManageSpace))
            && !self
                .created_by(engine, conn, table, change.row.as_str(), seen)
                .await?
                .is_some_and(|creator| creator == person.id)
        {
            return Ok(Some(AUTHOR));
        }
        if rule.parent_author
            && !self
                .speaks_for_parent(engine, conn, table, change, siblings, seen)
                .await?
        {
            return Ok(Some(AUTHOR));
        }
        if rule.parent_creator
            && !self.grants(rule.deletion.unwrap_or(Capability::ManageSpace))
            && !self
                .creates_for_parent(engine, conn, table, change, siblings, seen)
                .await?
        {
            return Ok(Some(AUTHOR));
        }
        let columns = rule
            .in_space
            .iter()
            .map(|(column, target)| (*column, *target, false))
            .chain(
                rule.in_space_or_ancestor
                    .iter()
                    .map(|(column, target)| (*column, *target, true)),
            );
        let mut resolver = Resolver::new();
        for (column, target, ancestor) in columns {
            let key = match written(table, change, column) {
                None | Some(Field::Null) => continue,
                Some(Field::Text(key)) => key,
                Some(_) => return Ok(Some(OUTSIDE_SPACE)),
            };
            // A row that the same operation creates, while no replica records it yet or in the
            // restatement of a share, lives in the operation's space, as apply containment
            // requires of every create, so a row created together with the rows naming it
            // counts as inside. Otherwise a row keeps the home its walk reads whatever the
            // operation carries for it.
            if self.restates && siblings.creates(target, key) {
                continue;
            }
            // An ancestor counts only for a reference column: every person of a child space is
            // a person of its parent, since the parent's anchor enrolls a device in a child only
            // for a live member of the parent (`NotParentMember`) and a removal from the parent
            // removes the person's devices from each child, so naming an ancestor's row shows
            // nobody a row they cannot read already. The ancestors come from signed charters,
            // so every replica of the space reads the same ones.
            let inside = match resolver.resolve(engine, conn, target, key).await? {
                Home::Space(space) => {
                    space == self.space || (ancestor && self.ancestors.contains(&space))
                }
                Home::Personal => self.personal,
                Home::Unresolved(Unresolved::Missing) => siblings.creates(target, key),
                Home::Pending(_) | Home::Unresolved(_) => false,
            };
            if !inside {
                return Ok(Some(OUTSIDE_SPACE));
            }
        }
        Ok(None)
    }

    /// The person who created row `key` of `table`, as every replica that applies the change
    /// derives it: the author column's value when its group is fixed at creation, otherwise
    /// the person behind the writer of the row's create, see [`Self::created_by`], both among
    /// the versions `seen` covers. Versions of those groups are never pruned, unlike register
    /// versions a later write supersedes.
    async fn creator(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        key: &str,
        column: &str,
        seen: Seen<'_>,
    ) -> SyncResult<Option<String>> {
        if column == table.key_column {
            return Ok(Some(key.to_string()));
        }
        let Some((group, _)) = column_position(table, column) else {
            return Ok(None);
        };
        if group.kind == MergeKind::Immutable {
            return Ok(
                match seen_field(engine, conn, table, key, column, seen).await? {
                    Some(Field::Text(text)) => Some(text),
                    _ => None,
                },
            );
        }
        self.created_by(engine, conn, table, key, seen).await
    }

    /// The person behind the writer of the winning version of the first group fixed at
    /// creation of row `key` of `table`, among the versions `seen` covers.
    async fn created_by(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        key: &str,
        seen: Seen<'_>,
    ) -> SyncResult<Option<String>> {
        creating_person(engine, conn, self.space, table, key, seen).await
    }

    /// Whether the writer is the creator of the first parent of the row of `change`: the person
    /// behind the writer of the parent's first group fixed at creation among the versions
    /// `seen` covers, or, for a parent with no such version, the writer creating it in the same
    /// operation. A parent the writer has not seen binds nothing to the writer.
    async fn creates_for_parent(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        change: &Change,
        siblings: Siblings<'_>,
        seen: Seen<'_>,
    ) -> SyncResult<bool> {
        let Some(person) = &self.person else {
            return Ok(false);
        };
        let Some((parent, parent_key)) =
            first_parent(engine, conn, table, change.row.as_str(), Some(change), seen).await?
        else {
            return Ok(false);
        };
        if let Some(creator) = self
            .created_by(engine, conn, parent, &parent_key, seen)
            .await?
        {
            return Ok(creator == person.id);
        }
        Ok(siblings.own.iter().any(|sibling| {
            sibling.action == ChangeAction::Create
                && sibling.table == parent.id
                && sibling.row.as_str() == parent_key
        }))
    }

    /// Whether the writer speaks for the creator of the first parent of the row of `change`,
    /// walking up through parents that are themselves bound to their parent, at most
    /// [`MAX_SCOPE_DEPTH`] rows. A parent the writer creates in the same operation stands for
    /// itself, as its own rule judges that create; any other parent is read from the versions
    /// `seen` covers, so a parent the writer has not seen binds nothing to the writer.
    async fn speaks_for_parent(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        change: &Change,
        siblings: Siblings<'_>,
        seen: Seen<'_>,
    ) -> SyncResult<bool> {
        let Some(person) = &self.person else {
            return Ok(false);
        };
        let mut current = (table, change.row.as_str().to_string());
        let mut written_by = Some(change);
        for _ in 0..MAX_SCOPE_DEPTH {
            let (table, key) = &current;
            let Some((parent, parent_key)) =
                first_parent(engine, conn, table, key, written_by, seen).await?
            else {
                return Ok(false);
            };
            let rule = engine
                .manifest()
                .scope(parent.id)
                .and_then(|scope| scope.write);
            let Some(rule) = rule else {
                return Ok(false);
            };
            let versions = merge::versions(engine, conn, parent.id, &parent_key).await?;
            if !versions.iter().any(|version| seen.covers(version)) {
                return Ok(siblings.own.iter().any(|sibling| {
                    sibling.action == ChangeAction::Create
                        && sibling.table == parent.id
                        && sibling.row.as_str() == parent_key
                }));
            }
            if let Some(column) = rule.author {
                let creator = self
                    .creator(engine, conn, parent, &parent_key, column, seen)
                    .await?;
                return Ok(
                    creator.is_some_and(|creator| speaks_for(&creator, &person.id, rule.on_behalf))
                );
            }
            if !rule.parent_author {
                return Ok(false);
            }
            current = (parent, parent_key);
            written_by = None;
        }
        Ok(false)
    }

    /// Whether `change` is a tombstone that follows the deletion of its parent. It names a
    /// cause other than its own row, and one of its parents through a key parent or a
    /// cascading reference fixed at creation is deleted: by a tombstone `seen` covers, which
    /// is final, or by a tombstone among `siblings` that the rules allow this writer, itself
    /// directly or by following its own parent's deletion, at most [`MAX_SCOPE_DEPTH`] rows
    /// up. A cause alone proves nothing, since the writer chooses it.
    async fn follows_deletion(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        change: &Change,
        siblings: Siblings<'_>,
        seen: Seen<'_>,
        bound: bool,
    ) -> SyncResult<bool> {
        let (ChangeAction::Tombstone, Some(cause)) = (change.action, &change.cause) else {
            return Ok(false);
        };
        if cause.table == change.table && cause.row == change.row {
            return Ok(false);
        }
        let mut current = change;
        for _ in 0..MAX_SCOPE_DEPTH {
            let parents = fixed_parents(engine, conn, current, seen).await?;
            for parent in &parents {
                if tombstoned(conn, parent, seen).await? {
                    return Ok(true);
                }
            }
            let Some(next) = parents
                .iter()
                .find_map(|(table, key)| siblings.tombstone(*table, key))
            else {
                return Ok(false);
            };
            let (table, rule) = match self.rule(engine, conn, next).await? {
                Ok(found) => found,
                Err(_) => return Ok(false),
            };
            if self
                .bindings(engine, conn, table, rule, next, siblings, seen, bound)
                .await?
                .is_none()
            {
                return Ok(true);
            }
            current = next;
        }
        Ok(false)
    }
}

/// The parents of the row of `change` that are fixed at creation and delete it with them:
/// its key parent, and the targets of cascading references in groups fixed at creation, read
/// from the versions `seen` covers.
async fn fixed_parents(
    engine: &Engine,
    conn: &mut SqliteConnection,
    change: &Change,
    seen: Seen<'_>,
) -> SyncResult<Vec<(TableId, String)>> {
    let table = engine
        .manifest()
        .table(change.table)
        .ok_or_else(|| corrupt("judged change of an unknown table"))?;
    let key = change.row.as_str();
    let mut parents: Vec<(TableId, String)> = table
        .key_parent
        .map(|parent| (parent, key.to_string()))
        .into_iter()
        .collect();
    let references: Vec<_> = table
        .references()
        .filter(|(group, _, reference)| {
            group.kind == MergeKind::Immutable && reference.on_delete == OnDelete::Cascade
        })
        .collect();
    if references.is_empty() {
        return Ok(parents);
    }
    let versions = merge::versions(engine, conn, table.id, key).await?;
    for (group, field, reference) in references {
        let candidates = versions
            .iter()
            .filter(|version| version.group == group.id && seen.covers(version));
        if let Some(Field::Text(target)) = merge::winner(engine, table, group, candidates)
            .and_then(|version| version.value.fields().get(field))
        {
            parents.push((reference.table, target.clone()));
        }
    }
    Ok(parents)
}

/// The value of `column` of row `key` of `table` in the winning version of its group among the
/// versions `seen` covers.
async fn seen_field(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: &TableSpec,
    key: &str,
    column: &str,
    seen: Seen<'_>,
) -> SyncResult<Option<Field>> {
    let Some((group, index)) = column_position(table, column) else {
        return Ok(None);
    };
    let versions = merge::versions(engine, conn, table.id, key).await?;
    let winner = merge::winner(
        engine,
        table,
        group,
        versions
            .iter()
            .filter(|version| version.group == group.id && seen.covers(version)),
    );
    Ok(winner.and_then(|version| version.value.fields().get(index).cloned()))
}

/// The first parent the scope rule of `table` names for row `key`: its key parent, or the row
/// its first parent column names, read from `change` when it writes the column and otherwise
/// from the versions `seen` covers.
async fn first_parent(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: &TableSpec,
    key: &str,
    change: Option<&Change>,
    seen: Seen<'_>,
) -> SyncResult<Option<(&'static TableSpec, String)>> {
    let manifest = engine.manifest();
    let Some(ScopeRule::Under { parents, .. }) = manifest.scope(table.id).map(|scope| scope.rule)
    else {
        return Ok(None);
    };
    let (parent, parent_key) = match parents.first() {
        Some(Parent::Key) => match table.key_parent {
            Some(parent) => (parent, key.to_string()),
            None => return Ok(None),
        },
        Some(Parent::Column(column)) => {
            let Some((group, index)) = column_position(table, column) else {
                return Ok(None);
            };
            let Some(parent) = table
                .references()
                .find(|(other, field, _)| other.id == group.id && *field == index)
                .map(|(_, _, reference)| reference.table)
            else {
                return Ok(None);
            };
            let value = match change.and_then(|change| written(table, change, column)) {
                Some(value) => Some(value.clone()),
                None => seen_field(engine, conn, table, key, column, seen).await?,
            };
            let Some(Field::Text(parent_key)) = value else {
                return Ok(None);
            };
            (parent, parent_key)
        }
        _ => return Ok(None),
    };
    Ok(manifest.table(parent).map(|parent| (parent, parent_key)))
}

/// Whether a tombstone `seen` covers deletes the row.
async fn tombstoned(
    conn: &mut SqliteConnection,
    (table, key): &(TableId, String),
    seen: Seen<'_>,
) -> SyncResult<bool> {
    let tombstones: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_tombstones WHERE table_id = ? AND row_key = ?",
    )
    .bind(i64::from(table.0))
    .bind(key.as_str())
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

/// Whether `change` writes one of the `anchored` columns, see [`WriteRule::anchored`], through
/// `space` while the space does not carry that column's table. A create filing the row under
/// no row writes nothing the owner holds.
async fn moves_anchor(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: &TableSpec,
    change: &Change,
    anchored: &[(&str, TableId)],
) -> SyncResult<bool> {
    for (column, target) in anchored {
        let Some(value) = written(table, change, column) else {
            continue;
        };
        if change.action == ChangeAction::Create && *value == Field::Null {
            continue;
        }
        if !carries_table(engine, conn, space, *target).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `space` carries the rows of `table`: the personal space carries every row, and a
/// shared space only the rows under a root of that table the log binds to it.
async fn carries_table(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
) -> SyncResult<bool> {
    let Some(ScopeRule::Root { kind, .. }) = engine.manifest().scope(table).map(|scope| scope.rule)
    else {
        return Ok(false);
    };
    let carried: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM sync_spaces WHERE space_id = ?1 AND kind = 'shared')
             OR EXISTS (SELECT 1 FROM sync_scopes WHERE scope_kind = ?2 AND space_id = ?1)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(kind.as_str())
    .fetch_one(&mut *conn)
    .await?;
    Ok(carried)
}

/// Whether `change` is a write of an existing row that touches only the groups named in
/// `groups`, and at least one group. A create or a tombstone never is.
fn writes_only(table: &TableSpec, change: &Change, groups: &[&str]) -> bool {
    change.action == ChangeAction::Write
        && !change.groups.is_empty()
        && change.groups.iter().all(|value| {
            table
                .group(value.group)
                .is_some_and(|group| groups.contains(&group.name))
        })
}

/// Whether `change` writes the group named `name`.
fn writes_group(table: &TableSpec, change: &Change, name: &str) -> bool {
    change.groups.iter().any(|value| {
        table
            .group(value.group)
            .is_some_and(|group| group.name == name)
    })
}

/// Whether `change` is a `decision`: a write that touches only its groups, the decided state
/// among them.
fn decides(table: &TableSpec, change: &Change, decision: &Decision) -> bool {
    writes_only(table, change, decision.groups)
        && decision
            .groups
            .first()
            .is_some_and(|group| writes_group(table, change, group))
}

/// Whether `change` deletes its row: a tombstone, or a write that records a removal in the
/// existence group of a table whose row key is derived from its content, since such a row is
/// never tombstoned.
pub(crate) fn deletes(table: &TableSpec, change: &Change) -> bool {
    change.action == ChangeAction::Tombstone
        || table.exists_group().is_some_and(|exists| {
            change
                .groups
                .iter()
                .any(|value| value.group == exists.id && merge::is_removal(Some(&value.value)))
        })
}

/// Whether `change` is a write of existing groups whose columns are all among `columns`.
fn writes_only_columns(table: &TableSpec, change: &Change, columns: &[&str]) -> bool {
    change.action == ChangeAction::Write
        && !change.groups.is_empty()
        && change.groups.iter().all(|value| {
            table
                .groups
                .iter()
                .find(|group| group.id == value.group)
                .is_some_and(|group| {
                    !group.columns().is_empty()
                        && group
                            .columns()
                            .iter()
                            .all(|column| columns.contains(&column.name))
                })
        })
}

/// The field `change` writes for `column`: `None` for the key column and when the change does
/// not write the column's group.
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

/// Whether every row of owned table `owned` that `change` writes holds null or a participant any
/// person may point at in `column`: a person, or an agent published by anyone. A blob that does
/// not decode names no one.
fn owned_rows_name_participants(
    table: &TableSpec,
    change: &Change,
    owned: &str,
    column: &str,
) -> bool {
    table.groups.iter().all(|group| {
        let Some((index, spec)) = group
            .owned_tables()
            .iter()
            .enumerate()
            .find(|(_, spec)| spec.table == owned)
        else {
            return true;
        };
        let Some(position) = spec.columns.iter().position(|spec| spec.name == column) else {
            return true;
        };
        let Some(value) = change.groups.iter().find(|value| value.group == group.id) else {
            return true;
        };
        match value.value.fields().get(group.columns().len() + index) {
            None | Some(Field::Null) => true,
            Some(Field::Blob(bytes)) => crate::codec::decode(spec, bytes).is_ok_and(|rows| {
                rows.iter().all(|row| match row.fields.get(position) {
                    None | Some(Field::Null) => true,
                    Some(Field::Text(text)) => participant_person(text).is_some(),
                    Some(_) => false,
                })
            }),
            Some(_) => false,
        }
    })
}

/// The person behind the writer of the winning version of the first group fixed at creation of
/// row `key` of `table` in `space`, among the versions `seen` covers. The writer of a kept base
/// row writes in the parent, whose log names its person, see [`crate::bind::kept_base`].
async fn creating_person(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: &TableSpec,
    key: &str,
    seen: Seen<'_>,
) -> SyncResult<Option<String>> {
    let Some(group) = table
        .groups
        .iter()
        .find(|group| group.kind == MergeKind::Immutable)
    else {
        return Ok(None);
    };
    let versions = merge::versions(engine, conn, table.id, key).await?;
    let Some(writer) = merge::winner(
        engine,
        table,
        group,
        versions
            .iter()
            .filter(|version| version.group == group.id && seen.covers(version)),
    )
    .map(|version| version.writer) else {
        return Ok(None);
    };
    let mut log = space;
    let mut row = crate::log::writer(conn, log, writer).await?;
    if row.is_none()
        && let Some(parent) = crate::bind::keeping_parent(conn, space).await?
    {
        log = parent;
        row = crate::log::writer(conn, log, writer).await?;
    }
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(device_person(conn, log, &row.device_id)
        .await?
        .map(|person| person.id))
}

/// Whether a field names the person with contact id `person_id`, or with `on_behalf` an agent
/// that person published, see [`speaks_for`].
fn names(field: &Field, person_id: &str, on_behalf: bool) -> bool {
    matches!(field, Field::Text(text) if speaks_for(text, person_id, on_behalf))
}

/// Whether a participant column may name `text` for the writer's person `person_id`: any person,
/// and an agent published by `person_id` when `own`, or by anyone otherwise.
fn names_participant(text: &str, person_id: &str, own: bool) -> bool {
    if own {
        is_person_participant_key(text) || speaks_for(text, person_id, true)
    } else {
        participant_person(text).is_some()
    }
}

/// Whether the participant id `text` is the person with contact id `person_id`, or with
/// `on_behalf` an agent that person published. A published agent's id names its owner, so the
/// binding needs nothing but the id; an agent id that is not published names no one.
fn speaks_for(text: &str, person_id: &str, on_behalf: bool) -> bool {
    text == person_id
        || (on_behalf && published_agent_owner(text).is_some_and(|owner| owner == person_id))
}

/// The first change of one operation `judge` denies, with why. `bound` tells whether a change's
/// row lives in the judged space here, see [`Judge::denies`]; `later` holds the tombstones of
/// the later operations of the chain the operation continues.
pub(crate) async fn first_denial(
    engine: &Engine,
    conn: &mut SqliteConnection,
    judge: &Judge,
    changes: &[Change],
    later: &[Change],
    bound: impl Fn(&Change) -> bool,
    seen: Seen<'_>,
) -> SyncResult<Option<(TableId, Denial)>> {
    let siblings = Siblings {
        own: changes,
        later,
    };
    for change in changes {
        if let Some(denial) = judge
            .denies(engine, conn, change, siblings, seen, bound(change))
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
        Ok(judge.grants(capability))
    }

    /// The verified author of row `key` of `table` in the shared space `space`, for display:
    /// the person whose writer created the row, read from the signed log rather than from any
    /// column, or that person's published agent when the merged author column of the table's
    /// write rule names one of theirs. `None` when the rule binds no author or no creating
    /// writer of the row is known here.
    pub async fn verified_author(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        table: TableId,
        key: &str,
    ) -> SyncResult<Option<String>> {
        let manifest = self.manifest();
        let Some(column) = manifest
            .scope(table)
            .and_then(|scope| scope.write)
            .and_then(|rule| rule.author)
        else {
            return Ok(None);
        };
        let Some(spec) = manifest.table(table) else {
            return Ok(None);
        };
        let Some(person) = creating_person(self, conn, space, spec, key, Seen::Local).await? else {
            return Ok(None);
        };
        if column != spec.key_column
            && let Some(Field::Text(named)) =
                seen_field(self, conn, spec, key, column, Seen::Local).await?
            && published_agent_owner(&named).is_some_and(|owner| owner == person)
        {
            return Ok(Some(named));
        }
        Ok(Some(person))
    }
}
