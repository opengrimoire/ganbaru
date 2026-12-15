//! Sync engine for replicated vault tables.
//!
//! The manifest declares which tables replicate, how their columns form field groups, and how
//! each group merges. Capture triggers rendered from the manifest record local changes in
//! `sync_capture`; the engine seals them into signed operations, stores remote operations, and
//! applies them with deterministic merges so every replica converges.
//!
//! Capture suppression depends on the single-connection invariant of vault pools: the
//! `sync_apply_state.applying` flag is only correct because nothing interleaves inside an engine
//! transaction.
//!
//! Every engine entry point takes the vault connection and runs in its own transaction, so a
//! failure leaves engine state and domain tables as they were.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    DeviceKeyPair, Digest32, EncryptionPublicKey, KeyEnvelope, SignedCertificate, SpaceId,
    SpaceKey, TableId, WriterId, WriterKeyPair,
};
use sqlx::SqliteConnection;

pub mod acknowledge;
pub mod adapter;
pub mod assets;
pub mod codec;
pub mod devices;
pub mod domains;
pub mod error;
pub mod hold;
pub mod hooks;
pub mod local;
pub mod manifest;
pub mod provenance;
pub mod relay;
pub mod scope;
pub mod seed;
pub mod stability;
pub mod triggers;

mod apply;
mod authorization;
mod bind;
mod checkpoint;
mod compact;
mod conflicts;
mod edges;
mod enforce;
mod exclusion;
mod fork;
mod hydrate;
mod joining;
mod log;
mod materialize;
mod merge;
mod merge_base;
mod op_state;
mod publication;
mod purge;
mod records;
mod recovery;
mod refused;
mod repair;
mod reseal;
mod seal;
mod space_recovery;
mod sql;
mod status;
mod store;
mod tree;
mod upgrade;
mod validate;
mod visibility;
mod withheld;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;

pub use adapter::{AdapterError, Adapters, DomainAdapter, Presentation};
pub use apply::{ApplyReport, ClockWarning, MAX_CHANGES_PER_APPLY, MAX_OPS_PER_APPLY};
pub use authorization::{
    AuthorizationStorage, AuthorizationTotals, AuthorizationView, CandidateKind, ChannelAdmins,
    ChildAnchorProof, ContestAction, ContestCandidate, ContestCause, ContestEntry, ContestInstance,
    ContestObjection, ContestRejection, ContestRole, ContestView, ContestYield, ContestsView,
    EnrolledDevice, ForkedWriter, HandoverPoint, KeyEpochStanding, KitPoint, KitPointPlace,
    LaneBounds, LaneItem, LaneTier, LosingRemoval, MAX_MIRRORED_PER_PASS, OfferedKey,
    PersonAccessView, RECORD_CLASSES, RecordAdmission, RecordClass, RecordCursor, RecordEnvelope,
    RecordPage, RecordRole, RecordWants, StopSharing, StoredSpaceKey, UnenrolledDeadline,
};
pub use checkpoint::{
    CheckpointBuilder, CheckpointImport, CheckpointRefusal, HistoryBoundary, Joiner,
};
pub use compact::{
    COMPACTION_BATCH_OPS, COMPACTION_TIME_BUDGET, CompactionReport, compaction_limit,
};
pub use conflicts::{
    ConflictDetail, ConflictRow, ConflictVersion, OPEN_CONFLICT_MASK_SQL, OpenConflict,
};
pub use devices::{DeviceNames, DeviceRef};
pub use error::{SyncError, SyncResult};
pub use exclusion::{
    LateChange, LateKind, MAX_EXCLUDED_ENTRIES_PER_WRITER, MAX_EXCLUDED_PER_WRITER,
};
pub use fork::{EvidenceOutcome, EvidenceRefusal, ForkEvidence};
pub use joining::{JOIN_NONCE_LIFETIME_MS, JoinConfirmation, SelectedHead};
pub use local::{CarryReport, LocalRestoreReport, LocalWriterHead};
pub use log::{OpsPage, WriterState};
pub use purge::{PurgeRefusal, PurgeReport};
pub use records::{ReverifyReport, WriterRetirement};
pub use recovery::{MAX_UNSEEN_PRESENTATIONS, RecoveryDescendant, RecoveryEntry};
pub use relay::{RelayKeys, open_space_keys};
pub use reseal::ResealReport;
pub use seal::{
    InvalidRow, MAX_BYTES_PER_SEAL, MAX_CHANGES_PER_SEAL, MAX_OPS_PER_SEAL,
    MAX_SCOPE_CONTENTS_WALK, ScopeContents, SealReport, UnrestatableRow,
};
pub use space_recovery::SpaceRecovery;
pub use status::{ChangeMark, HeldCounts, HeldOp, SyncStatus, WriterSummary};
pub use store::{HoldReason, StoreOutcome, StoreRefusal};

use domains::{vault_adapters, vault_hooks};
pub use hooks::{
    ChangeNotice, ChangeSink, ConcurrentVersion, DomainChanges, HookError, HookFuture, Hooks,
    MaterializeHook, MergeBase, SettleFuture, rebuild_every_key,
};
use manifest::Manifest;
use manifest::vault::VAULT_MANIFEST;

/// The space an engine call works in and the person key that signs its charter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceContext {
    /// Replication space the call works in.
    pub space: SpaceId,
    /// Person key of the space's founder, which signs its charter.
    pub person_key: PersonPublicKey,
}

/// Makes a writer sequence durable before an operation with it is signed, so a restored or
/// cloned database can never sign a second operation with the same sequence.
pub trait SequenceReservation: Send {
    /// Ensures sequences up to `seq` are reserved, advancing the durable reservation if needed.
    fn ensure_reserved(&mut self, seq: u64) -> io::Result<()>;

    /// Records the epoch, authorization revision, and entry hash the anchor is about to seal
    /// under the charter its log starts from, before it signs the entry, so a database restored
    /// behind the record can be told apart from one that never sequenced that far. The seal can
    /// still roll back, so the record may run ahead of the database by this one entry. The
    /// default records nothing.
    fn reserve_entry(
        &mut self,
        charter: Digest32,
        epoch: u32,
        revision: u64,
        entry_hash: Digest32,
    ) -> io::Result<()> {
        let _ = (charter, epoch, revision, entry_hash);
        Ok(())
    }
}

/// The local writer an engine call may seal with.
pub struct LocalWriter<'a> {
    /// Writer signing key.
    pub key: &'a WriterKeyPair,
    /// Certificate binding the key to an enrolled device key.
    pub certificate: &'a SignedCertificate,
    /// Durable sequence reservation of the writer record.
    pub reservation: &'a mut dyn SequenceReservation,
    /// The keys an anchor seals key epochs and key envelopes with, `None` on an installation
    /// that holds no encryption key. An anchor without them refuses removals, recovery changes,
    /// and device keys once the space has a key epoch.
    pub keys: Option<&'a dyn SpaceKeyHolder>,
}

/// The keys of the local installation that an anchor needs to rotate the space key. Plaintext
/// space keys opened with them stay in memory and are dropped after the call that needed them.
pub trait SpaceKeyHolder: Send + Sync {
    /// The device signing key of the installation, which signs the key epochs it seals.
    fn device_key(&self) -> &DeviceKeyPair;

    /// The encryption key the installation publishes in its device key entry.
    fn encryption_key(&self) -> EncryptionPublicKey;

    /// Opens `envelope` as the key of epoch `epoch` of `space` with an encryption key the
    /// installation holds, its device encryption key or a recovery key, or `None` when none
    /// opens it.
    fn open(&self, space: &SpaceId, epoch: u32, envelope: &KeyEnvelope) -> Option<SpaceKey>;
}

impl LocalWriter<'_> {
    /// Writer id the certificate binds.
    pub fn id(&self) -> WriterId {
        self.certificate.certificate.writer_id()
    }
}

/// The sync engine: a manifest, the domain adapters it names, and the hooks the app registers.
#[derive(Debug)]
pub struct Engine {
    manifest: &'static Manifest,
    adapters: Adapters,
    hooks: Hooks,
    /// Enrollments of every stored chain, for the last stored entry set a genesis was checked
    /// against.
    enrolled: authorization::EnrolledCache,
    /// Operation bodies read last for elided values.
    bodies: hydrate::BodyCache,
    /// The component of every table, see [`Manifest::reference_components`].
    components: BTreeMap<TableId, TableId>,
    /// The default value of every group the manifest history adds, see [`upgrade`].
    defaults: upgrade::Defaults,
    /// Plain inserts a seal call plans first when more are pending.
    seal_window: usize,
}

impl Engine {
    /// An engine for a manifest, its domain adapters, and its hooks. Refuses a manifest that
    /// fails [`Manifest::validate`], names an unregistered adapter, leaves a registered adapter
    /// unnamed, an adapter asset group the table lacks or whose domain declares no asset class,
    /// a hook of a table the manifest does not replicate, or a hook that settles a group it may
    /// not, see [`MaterializeHook::settled_groups`].
    pub fn with(manifest: &'static Manifest, adapters: Adapters, hooks: Hooks) -> SyncResult<Self> {
        manifest.validate().map_err(SyncError::InvalidManifest)?;
        if let Some(table) = hooks
            .tables()
            .find(|table| manifest.table(*table).is_none())
        {
            return Err(SyncError::InvalidManifest(format!(
                "a hook is registered for unknown table {}",
                table.0
            )));
        }
        for table in manifest.tables {
            for group in hooks.settled_groups(table) {
                if let Some(problem) = hooks::settle_problem(table, *group) {
                    return Err(SyncError::InvalidManifest(format!(
                        "the hook of {} settles group {}: it {problem}",
                        table.name,
                        group.get()
                    )));
                }
            }
        }
        for table in manifest.tables {
            if let Some(name) = table.adapter
                && adapters.get(name).is_none()
            {
                return Err(SyncError::InvalidManifest(format!(
                    "adapter {name} is not registered"
                )));
            }
        }
        for domain in manifest.domains {
            for table in domain.tables {
                let Some(adapter) = table.adapter.and_then(|name| adapters.get(name)) else {
                    continue;
                };
                let groups = adapter.asset_groups(table.id);
                if groups.iter().any(|group| table.group(*group).is_none()) {
                    return Err(SyncError::InvalidManifest(format!(
                        "adapter of {} names an unknown asset group",
                        table.name
                    )));
                }
                if !groups.is_empty() && domain.assets.is_empty() {
                    return Err(SyncError::InvalidManifest(format!(
                        "{} has asset groups but {} declares no asset class",
                        table.name, domain.name
                    )));
                }
            }
        }
        for name in adapters.names() {
            if !manifest
                .tables
                .iter()
                .any(|table| table.adapter == Some(name))
            {
                return Err(SyncError::InvalidManifest(format!(
                    "adapter {name} is registered but no table names it"
                )));
            }
        }
        let mut engine = Self {
            manifest,
            adapters,
            hooks,
            enrolled: authorization::EnrolledCache::default(),
            bodies: hydrate::BodyCache::default(),
            components: manifest.reference_components(),
            defaults: upgrade::Defaults::new(),
            seal_window: seal::SEAL_WINDOW,
        };
        engine.defaults = upgrade::defaults(&engine)?;
        Ok(engine)
    }

    /// The engine planning `captures` plain inserts of a larger backlog per seal call, at least
    /// one. `usize::MAX` plans the whole backlog every time. Every value seals the same batches;
    /// the window only bounds the work of one call.
    #[must_use]
    pub fn with_seal_window(mut self, captures: usize) -> Self {
        self.seal_window = captures.max(1);
        self
    }

    /// Whether two replicated tables share a reference component.
    pub(crate) fn same_component(&self, left: TableId, right: TableId) -> bool {
        match (self.components.get(&left), self.components.get(&right)) {
            (Some(left), Some(right)) => left == right,
            _ => false,
        }
    }

    /// Every table sharing a reference component with one of `tables`.
    pub(crate) fn components_of(&self, tables: &BTreeSet<TableId>) -> BTreeSet<TableId> {
        let components: BTreeSet<&TableId> = tables
            .iter()
            .filter_map(|table| self.components.get(table))
            .collect();
        self.components
            .iter()
            .filter(|(_, component)| components.contains(component))
            .map(|(table, _)| *table)
            .collect()
    }

    /// The engine for the vault manifest with its built-in adapters and hooks.
    pub fn vault() -> Self {
        Self::with(&VAULT_MANIFEST, vault_adapters(), vault_hooks())
            .expect("the vault manifest and its adapters should agree")
    }

    /// The manifest the engine replicates.
    pub fn manifest(&self) -> &'static Manifest {
        self.manifest
    }

    /// Adapter of a table, when the manifest names one.
    pub(crate) fn adapter(&self, table: &manifest::TableSpec) -> Option<&dyn DomainAdapter> {
        table.adapter.and_then(|name| self.adapters.get(name))
    }

    /// Creates the personal space of a vault if it does not exist and returns its id.
    ///
    /// Refuses with [`SyncError::PendingKey`] while a replicated row still holds a `pending:`
    /// placeholder key, and with [`SyncError::Corrupt`] when the database already holds another
    /// vault's space: a vault database holds only its own vault's spaces, so such a database was
    /// moved in from another vault and its sync state must not be mixed with this one's. Reset
    /// sync state clears the space and lets the next start found this vault's.
    pub async fn init_space(
        &self,
        conn: &mut SqliteConnection,
        vault_id: &str,
        now_ms: u64,
    ) -> SyncResult<SpaceId> {
        self.refuse_pending_keys(conn).await?;
        let foreign: Option<String> =
            sqlx::query_scalar("SELECT vault_id FROM sync_spaces WHERE vault_id <> ? LIMIT 1")
                .bind(vault_id)
                .fetch_optional(&mut *conn)
                .await?;
        if foreign.is_some() {
            return Err(error::corrupt(
                "the database belongs to another vault than this folder",
            ));
        }
        let space = SpaceId::personal(vault_id);
        // A space that exists is only read, so starting a pass on it commits nothing.
        let mut stored = personal_space_id(conn, vault_id).await?;
        if stored.is_none() {
            sqlx::query(
                "INSERT INTO sync_spaces (space_id, vault_id, kind, created_at_ms)
                 VALUES (?, ?, 'personal', ?)
                 ON CONFLICT DO NOTHING",
            )
            .bind(space.as_bytes().as_slice())
            .bind(vault_id)
            .bind(log::clamp_ms(now_ms))
            .execute(&mut *conn)
            .await?;
            stored = personal_space_id(conn, vault_id).await?;
        }
        match stored {
            Some(bytes) if bytes == space.as_bytes() => Ok(space),
            _ => Err(error::corrupt("sync space does not match the vault id")),
        }
    }

    /// Refuses when a replicated row holds a `pending:` placeholder key.
    async fn refuse_pending_keys(&self, conn: &mut SqliteConnection) -> SyncResult<()> {
        for table in self.manifest().tables {
            seed::refuse_pending_key(conn, table).await?;
        }
        Ok(())
    }
}

/// The id of the personal space `sync_spaces` holds for `vault_id`, if any.
async fn personal_space_id(
    conn: &mut SqliteConnection,
    vault_id: &str,
) -> SyncResult<Option<Vec<u8>>> {
    Ok(sqlx::query_scalar(
        "SELECT space_id FROM sync_spaces WHERE vault_id = ? AND kind = 'personal'",
    )
    .bind(vault_id)
    .fetch_optional(&mut *conn)
    .await?)
}
