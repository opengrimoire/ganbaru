//! Relay persistence: spaces, epochs, sealed records with per-writer floors, sealed asset
//! chunks, authorization record lanes, setup tokens, person mailboxes, one-time checkpoint
//! grants, and retention by quota and age.
//!
//! Every write that a refusal can stop runs in one transaction, so a refused request leaves the
//! store as it was.

mod authorization;
mod checkpoint;
mod epoch;
mod head;
mod mailbox;
mod proposal;

pub use authorization::{AuthorizationPage, AuthorizationPolicy};

pub use epoch::{
    DEFAULT_CATCH_UP_WINDOW, EpochPolicy, EpochStanding, MAX_CATCH_UP_WINDOW,
    MAX_SPACE_EPOCH_ENTRY_BYTES,
};

pub use head::MAX_RELAY_HEADS;

pub use proposal::{ProposalDepositor, ProposalPage, ProposalPolicy, ProposalShare};

pub use checkpoint::{
    CHECKPOINT_READ_WINDOW, CheckpointOffer, CheckpointPolicy, DEFAULT_CHECKPOINT_LIFETIME,
    DEFAULT_MAX_CHECKPOINT_BYTES, DEFAULT_MAX_CHECKPOINTS, DEFAULT_MAX_CHECKPOINTS_PER_SPACE,
    OpenedCheckpoint,
};

pub use mailbox::{
    DEFAULT_MAX_MAILBOX_MESSAGES, DEFAULT_MAX_MAILBOX_MESSAGES_PER_SOURCE, DEFAULT_MAX_MAILBOXES,
    MailboxPage, MailboxPolicy, StoredMailboxMessage,
};

use ganbaru_sync_contracts::bounds::MAX_WRITERS_PER_SPACE;
use ganbaru_sync_contracts::keys::PUBLIC_KEY_BYTES;
use ganbaru_sync_contracts::relay::RELAY_ASSET_ID_BYTES;
use ganbaru_sync_contracts::{
    AdminPublicKey, RelayAccessPublicKey, RelayAssetHeader, RelayRecordHeader, SpaceId, WriterId,
};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_ADMIN_KEYS, MAX_RELAY_EPOCH_ENTRY_BYTES, MAX_RELAY_PAGE_RECORDS, RELAY_PAGE_BYTES,
    RelayAssetOutcome, RelayPushOutcome, RelayRefusalCode, RelayRepairDirection, RelaySetupToken,
    constant_time_equal,
};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePool, SqlitePoolOptions,
    SqliteSynchronous,
};
use sqlx::{Connection, Row};
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::time::Duration;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// How long a write waits for a lock held by another process, such as `setup`.
const WRITE_CONTENTION_TIMEOUT: Duration = Duration::from_secs(5);
/// Page size of a database file with a size limit.
const DATABASE_PAGE_BYTES: u32 = 4096;
/// Rows retention examines per query.
const RETENTION_BATCH: i64 = 256;
/// Epoch entries one epoch page examines.
const EPOCH_PAGE_ROWS: i64 = 256;

/// Further spaces one space may claim without a setup token, by default.
pub const DEFAULT_MAX_CLAIMS_PER_CLAIMANT: u64 = 64;
/// Default storage quota of one space claimed with a setup token and the spaces it claimed.
pub const DEFAULT_QUOTA_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// What the quota divides by for the own data of a space that has claimed others; the spaces it
/// claimed share the rest. The line is fixed because every member of a shared space can fill it,
/// and must not trim the claimant's personal data, while a full claimant must still leave shared
/// spaces room. Half favors neither.
pub const CLAIMANT_QUOTA_DIVISOR: u64 = 2;
/// Smallest quota a relay accepts, so a space always holds many pages.
pub const MIN_QUOTA_BYTES: u64 = 64 * 1024 * 1024;
/// Default age after which records and unread assets are trimmed.
pub const DEFAULT_MAX_AGE: Duration = Duration::from_secs(90 * 24 * 60 * 60);
/// Shortest maximum age a relay accepts.
pub const MIN_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// When stored data is trimmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Bytes of records and asset chunks a space claimed with a setup token and every space it
    /// claimed may hold together. It has the whole quota while it has claimed none, and
    /// [`Self::claimant_bytes`] afterwards.
    pub quota_bytes: u64,
    /// Age after which a record, or an asset not read since, is trimmed.
    pub max_age: Duration,
}

impl RetentionPolicy {
    /// Bytes a space that has claimed others may hold itself.
    pub fn claimant_bytes(&self) -> u64 {
        self.quota_bytes / CLAIMANT_QUOTA_DIVISOR
    }

    /// Bytes the spaces of one claimant may hold together, the rest of the quota.
    pub fn claimed_bytes(&self) -> u64 {
        self.quota_bytes - self.claimant_bytes()
    }
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            quota_bytes: DEFAULT_QUOTA_BYTES,
            max_age: DEFAULT_MAX_AGE,
        }
    }
}

/// A store operation that failed.
#[derive(Debug)]
pub enum StoreError {
    /// The request is refused for a reason the device can act on.
    Refused(RelayRefusalCode, &'static str),
    /// The admin counter is not above the last accepted counter, which this carries.
    StaleAdminCounter(u64),
    /// The database failed.
    Database(sqlx::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(code, reason) => write!(formatter, "refused ({code:?}): {reason}"),
            Self::StaleAdminCounter(last) => {
                write!(
                    formatter,
                    "refused (AdminCounter): last accepted counter is {last}"
                )
            }
            Self::Database(error) => write!(formatter, "relay database: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Result of a store operation.
pub type StoreResult<T> = Result<T, StoreError>;

fn refuse<T>(code: RelayRefusalCode, reason: &'static str) -> StoreResult<T> {
    Err(StoreError::Refused(code, reason))
}

fn to_sql(value: u64, reason: &'static str) -> StoreResult<i64> {
    i64::try_from(value).map_err(|_| StoreError::Refused(RelayRefusalCode::BadRequest, reason))
}

fn from_sql(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn epoch_from_sql(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn writer_from_sql(bytes: &[u8]) -> StoreResult<WriterId> {
    WriterId::from_slice(bytes)
        .ok_or_else(|| StoreError::Database(sqlx::Error::Protocol("stored writer id".into())))
}

fn space_from_sql(bytes: &[u8]) -> StoreResult<SpaceId> {
    SpaceId::from_slice(bytes)
        .ok_or_else(|| StoreError::Database(sqlx::Error::Protocol("stored space id".into())))
}

fn token_hash(token: &RelaySetupToken) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Deletes expired setup tokens and returns the stored digest of `token` when it is live. Every
/// stored digest is compared in constant time. The caller deletes the digest to consume it.
async fn live_setup_token(
    connection: &mut SqliteConnection,
    token: &RelaySetupToken,
    now_ms: i64,
) -> StoreResult<Option<Vec<u8>>> {
    sqlx::query("DELETE FROM relay_setup_tokens WHERE expires_at_ms <= ?")
        .bind(now_ms)
        .execute(&mut *connection)
        .await?;
    let wanted = token_hash(token);
    let stored: Vec<Vec<u8>> = sqlx::query("SELECT token_hash FROM relay_setup_tokens")
        .fetch_all(&mut *connection)
        .await?
        .into_iter()
        .map(|row| row.try_get::<Vec<u8>, _>(0))
        .collect::<Result<_, _>>()?;
    let mut matched = None;
    for hash in stored {
        if constant_time_equal(&hash, &wanted) {
            matched = Some(hash);
        }
    }
    Ok(matched)
}

/// How many spaces the admins of one space may claim without a setup token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimPolicy {
    /// Further spaces and mailboxes one space claimed with a setup token may claim, together.
    /// Zero turns authorized claims off; spaces and mailboxes claimed earlier stay.
    pub max_claims_per_claimant: u64,
}

impl Default for ClaimPolicy {
    fn default() -> Self {
        Self {
            max_claims_per_claimant: DEFAULT_MAX_CLAIMS_PER_CLAIMANT,
        }
    }
}

/// What allows a claim.
#[derive(Clone, Copy, Debug)]
pub enum ClaimAuthority<'a> {
    /// A one-time setup token, which the claim consumes.
    SetupToken(&'a RelaySetupToken),
    /// An admin of a space claimed with a setup token, after its signature verified.
    Claimant {
        /// Space that answers for the claim.
        space: SpaceId,
        /// Key that signed for it.
        signer: AdminPublicKey,
    },
}

/// What a claim creates.
#[derive(Clone, Debug)]
pub struct ClaimRequest<'a> {
    /// Space to create.
    pub space: SpaceId,
    /// What allows the claim.
    pub authority: ClaimAuthority<'a>,
    /// First epoch the relay accepts credentials for.
    pub epoch: u32,
    /// Relay access key of that epoch.
    pub access_key: RelayAccessPublicKey,
    /// Initial admin set.
    pub admins: &'a [AdminPublicKey],
    /// Initial admin counter.
    pub counter: u64,
}

/// A change an admin makes, after its signature verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdminChange {
    /// Adds a key to the admin set.
    AddKey(AdminPublicKey),
    /// Removes a key from the admin set.
    RemoveKey(AdminPublicKey),
    /// Deletes stored records, floors, and assets.
    Wipe,
    /// Deletes the space.
    RemoveSpace,
    /// Sets the current epoch and its access key and deletes what is stored above it.
    RelayEpochRepair {
        /// Epoch that becomes current, at most the one after the current epoch.
        epoch: u32,
        /// Access key of that epoch.
        access_key: RelayAccessPublicKey,
        /// Where the signer says `epoch` is from the current epoch.
        direction: RelayRepairDirection,
        /// Key epoch entry the epoch serves from now on. Without one, an epoch whose key stays
        /// keeps its entry and any other has none.
        entry: Option<Vec<u8>>,
        /// Newest epoch that closes at once; zero closes none.
        revoked_through: u32,
    },
    /// Spends the counter of an epoch read, see [`RelayStore::epoch_state`].
    EpochRead {
        /// Epoch whose entry it asks for.
        epoch: u32,
    },
    /// Makes the signer the one admin whose epoch repairs the relay takes.
    HoldEpochs {
        /// Authorization epoch that names the signer.
        term: u32,
    },
}

/// The admin whose epoch repairs the relay takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpochHolder {
    /// Its key.
    pub key: AdminPublicKey,
    /// Authorization epoch it named.
    pub term: u32,
}

/// What an admin reads about the epochs of a space, whatever its credential may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpochState {
    /// Current epoch.
    pub current_epoch: u32,
    /// Entry of the epoch asked for, when it has one.
    pub entry: Option<Vec<u8>>,
    /// Admin set.
    pub admins: Vec<AdminPublicKey>,
    /// Last accepted admin counter.
    pub admin_counter: u64,
    /// Who holds the epochs.
    pub epoch_holder: Option<EpochHolder>,
}

/// Stored range of one writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriterRange {
    /// Writer id.
    pub writer: WriterId,
    /// Lowest stored sequence.
    pub floor: u64,
    /// Sequence the next record takes.
    pub next: u64,
}

/// State of a space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceState {
    /// Current epoch.
    pub current_epoch: u32,
    /// SHA-256 of the current epoch's entry, when it has one.
    pub entry_digest: Option<[u8; 32]>,
    /// Stored writer ranges, ordered by writer id.
    pub writers: Vec<WriterRange>,
    /// Bytes of stored records and chunks.
    pub stored_bytes: u64,
    /// Limit that applies to the space. Claimed spaces of one claimant share theirs.
    pub quota_bytes: u64,
    /// Admin set.
    pub admins: Vec<AdminPublicKey>,
    /// Last accepted admin counter.
    pub admin_counter: u64,
    /// Who holds the epochs.
    pub epoch_holder: Option<EpochHolder>,
}

/// One page of pulled records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullPage {
    /// Encoded records, per writer in sequence order.
    pub records: Vec<Vec<u8>>,
    /// Writers whose next wanted record was trimmed, with their floor.
    pub behind_floor: Vec<(WriterId, u64)>,
    /// Whether more records were left out of the page.
    pub more: bool,
}

/// One page of registered key epoch entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpochPage {
    /// Current epoch.
    pub current_epoch: u32,
    /// Epochs with their entries, ascending.
    pub entries: Vec<(u32, Vec<u8>)>,
    /// Whether more entries were left out of the page.
    pub more: bool,
}

/// What authenticating with an epoch credential found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpochCredential {
    /// Access key registered for the epoch.
    pub access_key: RelayAccessPublicKey,
    /// Current epoch of the space.
    pub current_epoch: u32,
}

/// What an operator sees of one claimed space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceSummary {
    /// Space id.
    pub space: SpaceId,
    /// Current epoch.
    pub current_epoch: u32,
    /// Bytes of stored records and chunks.
    pub stored_bytes: u64,
    /// When the space was claimed, in Unix milliseconds.
    pub created_at_ms: i64,
}

/// A random key the store hashes depositing sources under. It lives only in memory, so the
/// stored source tags cannot be matched to an address and become unlinkable after a restart.
#[derive(Clone)]
struct SourceSalt([u8; 32]);

impl fmt::Debug for SourceSalt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SourceSalt(..)")
    }
}

/// The relay's SQLite store.
#[derive(Clone, Debug)]
pub struct RelayStore {
    pool: SqlitePool,
    retention: RetentionPolicy,
    mailboxes: MailboxPolicy,
    checkpoints: CheckpointPolicy,
    claims: ClaimPolicy,
    authorization: AuthorizationPolicy,
    proposals: ProposalPolicy,
    epochs: EpochPolicy,
    source_salt: SourceSalt,
}

impl RelayStore {
    /// Opens or creates the store at `path` and applies its migrations.
    pub async fn open(path: &Path, retention: RetentionPolicy) -> Result<Self, String> {
        Self::open_with(path, retention, SqliteConnectOptions::new()).await
    }

    /// Opens the store as [`Self::open`] does, and lets its database file grow to `max_bytes`.
    /// A write past that fails like one on a full disk.
    pub async fn open_within(
        path: &Path,
        retention: RetentionPolicy,
        max_bytes: u64,
    ) -> Result<Self, String> {
        let pages = (max_bytes / u64::from(DATABASE_PAGE_BYTES)).to_string();
        let options = SqliteConnectOptions::new()
            .page_size(DATABASE_PAGE_BYTES)
            .pragma("max_page_count", pages);
        Self::open_with(path, retention, options).await
    }

    async fn open_with(
        path: &Path,
        retention: RetentionPolicy,
        options: SqliteConnectOptions,
    ) -> Result<Self, String> {
        let options = options
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .busy_timeout(WRITE_CONTENTION_TIMEOUT)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .pragma("trusted_schema", "OFF")
            .pragma("cell_size_check", "ON")
            // A confined relay reaches no directory for temporary files.
            .pragma("temp_store", "MEMORY");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(|error| format!("open relay database: {error}"))?;
        MIGRATOR
            .run(&pool)
            .await
            .map_err(|error| format!("migrate relay database: {error}"))?;
        let mut salt = [0u8; 32];
        rustls::crypto::ring::default_provider()
            .secure_random
            .fill(&mut salt)
            .map_err(|_| "draw relay source salt: secure random source failed".to_string())?;
        Ok(Self {
            pool,
            retention,
            mailboxes: MailboxPolicy::default(),
            checkpoints: CheckpointPolicy::default(),
            claims: ClaimPolicy::default(),
            authorization: AuthorizationPolicy::default(),
            proposals: ProposalPolicy::default(),
            epochs: EpochPolicy::default(),
            source_salt: SourceSalt(salt),
        })
    }

    /// The store with mailbox limits `policy` instead of the defaults.
    pub fn with_mailbox_policy(mut self, policy: MailboxPolicy) -> Self {
        self.mailboxes = policy;
        self
    }

    /// The store with checkpoint limits `policy` instead of the defaults.
    pub fn with_checkpoint_policy(mut self, policy: CheckpointPolicy) -> Self {
        self.checkpoints = policy;
        self
    }

    /// The store with authorized claim limits `policy` instead of the defaults.
    pub fn with_claim_policy(mut self, policy: ClaimPolicy) -> Self {
        self.claims = policy;
        self
    }

    /// Mailbox limits the store applies.
    pub fn mailbox_policy(&self) -> MailboxPolicy {
        self.mailboxes
    }

    /// Closes the pool.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Stores a setup token that can claim one space until `expires_at_ms`.
    pub async fn add_setup_token(
        &self,
        token: &RelaySetupToken,
        expires_at_ms: i64,
    ) -> StoreResult<()> {
        sqlx::query("INSERT INTO relay_setup_tokens (token_hash, expires_at_ms) VALUES (?, ?)")
            .bind(token_hash(token).as_slice())
            .bind(expires_at_ms)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Revokes one unused setup token. Returns whether it was still live.
    pub async fn revoke_setup_token(&self, token: &RelaySetupToken) -> StoreResult<bool> {
        let deleted = sqlx::query("DELETE FROM relay_setup_tokens WHERE token_hash = ?")
            .bind(token_hash(token).as_slice())
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(deleted > 0)
    }

    /// Revokes every unused setup token and returns how many were stored.
    pub async fn revoke_all_setup_tokens(&self) -> StoreResult<u64> {
        Ok(sqlx::query("DELETE FROM relay_setup_tokens")
            .execute(&self.pool)
            .await?
            .rows_affected())
    }

    /// Replaces the vault whose admins may claim spaces and create mailboxes without a setup
    /// code. Spaces and mailboxes they claimed before stay.
    pub async fn set_vault_claimant(
        &self,
        space: &SpaceId,
        admins: &[AdminPublicKey],
    ) -> StoreResult<()> {
        sqlx::query(
            "INSERT INTO relay_vault_claimant (singleton, space_id, admin_keys) VALUES (1, ?, ?) \
             ON CONFLICT (singleton) DO UPDATE SET space_id = excluded.space_id, \
             admin_keys = excluded.admin_keys",
        )
        .bind(space.as_bytes().as_slice())
        .bind(join_keys(admins))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lists every claimed space, ordered by space id, for an operator.
    pub async fn spaces(&self) -> StoreResult<Vec<SpaceSummary>> {
        let rows = sqlx::query(
            "SELECT space_id, current_epoch, stored_bytes, created_at_ms FROM relay_spaces \
             ORDER BY space_id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                let space: Vec<u8> = row.try_get(0)?;
                Ok(SpaceSummary {
                    space: space_from_sql(&space)?,
                    current_epoch: epoch_from_sql(row.try_get(1)?),
                    stored_bytes: from_sql(row.try_get(2)?),
                    created_at_ms: row.try_get(3)?,
                })
            })
            .collect()
    }

    /// Deletes a space with its epochs, records, and assets on an operator's command. Returns
    /// whether the space existed. Its admins can claim it again only with a new setup code
    /// or through the space that claimed it. The spaces it claimed stay.
    pub async fn remove_space(&self, space: &SpaceId) -> StoreResult<bool> {
        let deleted = sqlx::query("DELETE FROM relay_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(deleted > 0)
    }

    /// Creates a space with a setup token, consuming the token, or on the authority of an admin
    /// of a space claimed with one, within that claimant's limit. The claimant is checked first,
    /// so only its admins learn whether the space exists. A claimant's first claim lowers its
    /// own limit to its share of the quota; the claim trims nothing, and the claimant's next
    /// write or the next sweep trims the claimant alone.
    pub async fn claim(&self, claim: &ClaimRequest<'_>, now_ms: i64) -> StoreResult<()> {
        if claim.epoch == 0 {
            return refuse(
                RelayRefusalCode::BadRequest,
                "claim epoch must be at least 1",
            );
        }
        if claim.admins.is_empty() || claim.admins.len() > MAX_RELAY_ADMIN_KEYS {
            return refuse(
                RelayRefusalCode::AdminSet,
                "claim admin set has an invalid size",
            );
        }
        for (index, admin) in claim.admins.iter().enumerate() {
            if claim.admins[..index].contains(admin) {
                return refuse(RelayRefusalCode::AdminSet, "claim admin set repeats a key");
            }
        }
        let counter = to_sql(claim.counter, "admin counter is too large")?;
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let (token, claimant) = match claim.authority {
            ClaimAuthority::SetupToken(token) => {
                let Some(matched) = live_setup_token(&mut transaction, token, now_ms).await? else {
                    transaction.commit().await?;
                    return refuse(
                        RelayRefusalCode::Token,
                        "setup token is unknown, expired, or used",
                    );
                };
                (Some(matched), None)
            }
            ClaimAuthority::Claimant { space, signer } => {
                let authorized =
                    space != claim.space && may_claim(&mut transaction, &space, &signer).await?;
                if !authorized {
                    return refuse(
                        RelayRefusalCode::AdminSignature,
                        "signer is not an admin of a space that may claim",
                    );
                }
                (None, Some(space))
            }
        };
        if space_row(&mut transaction, &claim.space).await?.is_some() {
            transaction.commit().await?;
            return refuse(RelayRefusalCode::SpaceExists, "space is already claimed");
        }
        if let Some(claimant) = claimant {
            // A removed claimant comes back only with a setup token. Under another claimant it
            // would put the spaces it claimed one level deeper, with a quota of their own.
            if claimed_count(&mut transaction, &claim.space).await? > 0 {
                return refuse(
                    RelayRefusalCode::SpaceExists,
                    "spaces or mailboxes on this relay name the space as their claimant",
                );
            }
            self.check_claim_limit(&mut transaction, &claimant).await?;
        }
        if let Some(token) = token {
            sqlx::query("DELETE FROM relay_setup_tokens WHERE token_hash = ?")
                .bind(token.as_slice())
                .execute(&mut *transaction)
                .await?;
        }
        sqlx::query(
            "INSERT INTO relay_spaces (space_id, current_epoch, admin_keys, admin_counter, \
             created_at_ms, claimant_id) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(claim.space.as_bytes().as_slice())
        .bind(i64::from(claim.epoch))
        .bind(join_keys(claim.admins))
        .bind(counter)
        .bind(now_ms)
        .bind(
            claimant
                .as_ref()
                .map(|claimant| claimant.as_bytes().as_slice()),
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO relay_epochs (space_id, epoch, access_key, entry, registered_at_ms) \
             VALUES (?, ?, ?, NULL, ?)",
        )
        .bind(claim.space.as_bytes().as_slice())
        .bind(i64::from(claim.epoch))
        .bind(claim.access_key.as_bytes().as_slice())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Whether the relay holds `space`. A read only, so callers can refuse an unknown space
    /// before they keep any state for it.
    pub async fn space_exists(&self, space: &SpaceId) -> StoreResult<bool> {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM relay_spaces WHERE space_id = ?")
                .bind(space.as_bytes().as_slice())
                .fetch_optional(&self.pool)
                .await?;
        Ok(found.is_some())
    }

    /// Finds the access key a credential for `epoch` must verify against.
    pub async fn credential(&self, space: &SpaceId, epoch: u32) -> StoreResult<EpochCredential> {
        let mut connection = self.pool.acquire().await?;
        let Some(row) = space_row(&mut connection, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch > row.current_epoch {
            return refuse(
                RelayRefusalCode::UnknownEpoch,
                "epoch is not registered yet",
            );
        }
        let key: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT access_key FROM relay_epochs WHERE space_id = ? AND epoch = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(i64::from(epoch))
        .fetch_optional(&mut *connection)
        .await?;
        let Some(key) = key else {
            return refuse(
                RelayRefusalCode::StaleEpoch,
                "epoch predates the space on this relay",
            );
        };
        let access_key = RelayAccessPublicKey::from_slice(&key)
            .map_err(|_| StoreError::Database(sqlx::Error::Protocol("stored access key".into())))?;
        Ok(EpochCredential {
            access_key,
            current_epoch: row.current_epoch,
        })
    }

    /// Current epoch of a space.
    pub async fn current_epoch(&self, space: &SpaceId) -> StoreResult<u32> {
        let mut connection = self.pool.acquire().await?;
        match space_row(&mut connection, space).await? {
            Some(row) => Ok(row.current_epoch),
            None => refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay"),
        }
    }

    /// Admin set of a space, for checking a signer before its signature.
    pub async fn admins(&self, space: &SpaceId) -> StoreResult<Vec<AdminPublicKey>> {
        let mut connection = self.pool.acquire().await?;
        match space_row(&mut connection, space).await? {
            Some(row) => Ok(row.admins),
            None => refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay"),
        }
    }

    /// Refuses a request that claims `signer` and `counter` unless `space` is here, `signer` is in
    /// its admin set, and `counter` is above the last accepted one. The relay asks it before it
    /// verifies a signature; [`Self::apply_admin`] decides.
    pub async fn check_admin(
        &self,
        space: &SpaceId,
        signer: &AdminPublicKey,
        counter: u64,
    ) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        let Some(row) = space_row(&mut connection, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        row.check_admin(signer, counter)
    }

    /// Epoch state of `space` with the entry of `epoch`.
    pub async fn epoch_state(&self, space: &SpaceId, epoch: u32) -> StoreResult<EpochState> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        let entry: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT entry FROM relay_epochs WHERE space_id = ? AND epoch = ?")
                .bind(space.as_bytes().as_slice())
                .bind(i64::from(epoch))
                .fetch_optional(&mut *transaction)
                .await?
                .flatten();
        Ok(EpochState {
            current_epoch: row.current_epoch,
            entry,
            admins: row.admins,
            admin_counter: row.admin_counter,
            epoch_holder: row.epoch_holder,
        })
    }

    /// Applies a verified admin change if `signer` is an admin and `counter` is above the last
    /// accepted counter.
    pub async fn apply_admin(
        &self,
        space: &SpaceId,
        signer: &AdminPublicKey,
        counter: u64,
        change: AdminChange,
        now_ms: i64,
    ) -> StoreResult<()> {
        if let AdminChange::RelayEpochRepair {
            epoch,
            entry,
            revoked_through,
            ..
        } = &change
        {
            if revoked_through >= epoch {
                return refuse(
                    RelayRefusalCode::BadRequest,
                    "repaired epoch must be above every epoch it revokes",
                );
            }
            if entry
                .as_ref()
                .is_some_and(|entry| entry.is_empty() || entry.len() > MAX_RELAY_EPOCH_ENTRY_BYTES)
            {
                return refuse(
                    RelayRefusalCode::BadRequest,
                    "epoch entry has an invalid size",
                );
            }
        }
        let counter_sql = to_sql(counter, "admin counter is too large")?;
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        row.check_admin(signer, counter)?;
        let space_bytes = space.as_bytes().as_slice();
        match change {
            AdminChange::EpochRead { .. } => {
                set_admins(&mut transaction, space, &row.admins, counter_sql).await?;
            }
            AdminChange::HoldEpochs { term } => {
                if let Some(holder) = row.present_holder()
                    && holder.key != *signer
                    && term <= holder.term
                {
                    return refuse(
                        RelayRefusalCode::AdminSet,
                        "another admin holds the epochs at this term or a later one",
                    );
                }
                sqlx::query(
                    "UPDATE relay_spaces SET epoch_holder_key = ?, epoch_holder_term = ?, \
                     admin_counter = ? WHERE space_id = ?",
                )
                .bind(signer.as_bytes().as_slice())
                .bind(i64::from(term))
                .bind(counter_sql)
                .bind(space_bytes)
                .execute(&mut *transaction)
                .await?;
            }
            AdminChange::AddKey(key) => {
                let mut admins = row.admins;
                if !admins.contains(&key) {
                    if admins.len() >= MAX_RELAY_ADMIN_KEYS {
                        return refuse(RelayRefusalCode::AdminSet, "admin set is full");
                    }
                    admins.push(key);
                }
                set_admins(&mut transaction, space, &admins, counter_sql).await?;
            }
            AdminChange::RemoveKey(key) => {
                let mut admins = row.admins;
                let Some(position) = admins.iter().position(|admin| *admin == key) else {
                    return refuse(RelayRefusalCode::AdminSet, "key is not an admin");
                };
                if admins.len() == 1 {
                    return refuse(
                        RelayRefusalCode::AdminSet,
                        "the last admin cannot be removed",
                    );
                }
                admins.remove(position);
                set_admins(&mut transaction, space, &admins, counter_sql).await?;
                sqlx::query(
                    "DELETE FROM relay_proposals \
                     WHERE space_id = ? AND attributed = 1 AND depositor = ?",
                )
                .bind(space_bytes)
                .bind(key.as_bytes().as_slice())
                .execute(&mut *transaction)
                .await?;
            }
            AdminChange::Wipe => {
                for statement in [
                    "DELETE FROM relay_records WHERE space_id = ?",
                    "DELETE FROM relay_floors WHERE space_id = ?",
                    "DELETE FROM relay_assets WHERE space_id = ?",
                    "DELETE FROM relay_checkpoints WHERE space_id = ?",
                    "DELETE FROM relay_authorization WHERE space_id = ?",
                    "DELETE FROM relay_proposals WHERE space_id = ?",
                    "DELETE FROM relay_heads WHERE space_id = ?",
                ] {
                    sqlx::query(statement)
                        .bind(space_bytes)
                        .execute(&mut *transaction)
                        .await?;
                }
                sqlx::query(
                    "UPDATE relay_spaces SET stored_bytes = 0, admin_counter = ? \
                     WHERE space_id = ?",
                )
                .bind(counter_sql)
                .bind(space_bytes)
                .execute(&mut *transaction)
                .await?;
            }
            AdminChange::RemoveSpace => {
                sqlx::query("DELETE FROM relay_spaces WHERE space_id = ?")
                    .bind(space_bytes)
                    .execute(&mut *transaction)
                    .await?;
            }
            AdminChange::RelayEpochRepair {
                epoch,
                access_key,
                direction,
                entry,
                revoked_through,
            } => {
                if row
                    .present_holder()
                    .is_some_and(|holder| holder.key != *signer)
                {
                    return refuse(RelayRefusalCode::AdminSet, "another admin holds the epochs");
                }
                match RelayRepairDirection::between(row.current_epoch, epoch) {
                    None => {
                        return refuse(
                            RelayRefusalCode::UnknownEpoch,
                            "repaired epoch is past the one after the current",
                        );
                    }
                    Some(actual) if actual != direction => {
                        return refuse(
                            RelayRefusalCode::StaleEpoch,
                            "the current epoch is not where the repair was signed for",
                        );
                    }
                    Some(_) => {}
                }
                repair_epoch(
                    &mut transaction,
                    space,
                    epoch,
                    &access_key,
                    entry.as_deref(),
                    revoked_through,
                    now_ms,
                )
                .await?;
                sqlx::query(
                    "UPDATE relay_spaces SET current_epoch = ?, admin_counter = ? \
                     WHERE space_id = ?",
                )
                .bind(i64::from(epoch))
                .bind(counter_sql)
                .bind(space_bytes)
                .execute(&mut *transaction)
                .await?;
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    /// State of a space.
    pub async fn state(&self, space: &SpaceId) -> StoreResult<SpaceState> {
        let mut connection = self.pool.acquire().await?;
        let Some(row) = space_row(&mut connection, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        let writers = writer_ranges(&mut connection, space).await?;
        let limit = QuotaPart::of(space, &row)
            .limit(&mut connection, &self.retention)
            .await?;
        let entry: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT entry FROM relay_epochs WHERE space_id = ? AND epoch = ?")
                .bind(space.as_bytes().as_slice())
                .bind(i64::from(row.current_epoch))
                .fetch_optional(&mut *connection)
                .await?
                .flatten();
        Ok(SpaceState {
            current_epoch: row.current_epoch,
            entry_digest: entry.map(|entry| Sha256::digest(entry).into()),
            writers,
            stored_bytes: row.stored_bytes,
            quota_bytes: from_sql(limit),
            admins: row.admins,
            admin_counter: row.admin_counter,
            epoch_holder: row.epoch_holder,
        })
    }

    /// Stores a page of records sealed under `epoch`, which must be the current epoch. Each
    /// header must already match the space and epoch.
    pub async fn push(
        &self,
        space: &SpaceId,
        epoch: u32,
        records: &[(RelayRecordHeader, Vec<u8>)],
        now_ms: i64,
    ) -> StoreResult<Vec<RelayPushOutcome>> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        let space_bytes = space.as_bytes().as_slice();
        let mut writer_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM relay_floors WHERE space_id = ?")
                .bind(space_bytes)
                .fetch_one(&mut *transaction)
                .await?;
        let mut floors: HashMap<WriterId, Option<(u64, u64)>> = HashMap::new();
        let mut outcomes = Vec::with_capacity(records.len());
        let mut added_bytes = 0i64;
        for (header, bytes) in records {
            if header.space != *space || header.epoch != epoch {
                return refuse(
                    RelayRefusalCode::BadRecord,
                    "record names another space or epoch",
                );
            }
            let seq = to_sql(header.seq, "record sequence is too large")?;
            let next_seq = to_sql(header.seq.saturating_add(1), "record sequence is too large")?;
            let writer_bytes = header.writer.as_bytes().as_slice();
            let range = match floors.get(&header.writer) {
                Some(range) => *range,
                None => {
                    let range = sqlx::query(
                        "SELECT floor, next_seq FROM relay_floors \
                         WHERE space_id = ? AND writer_id = ?",
                    )
                    .bind(space_bytes)
                    .bind(writer_bytes)
                    .fetch_optional(&mut *transaction)
                    .await?
                    .map(|row| -> StoreResult<(u64, u64)> {
                        Ok((
                            from_sql(row.try_get("floor")?),
                            from_sql(row.try_get("next_seq")?),
                        ))
                    })
                    .transpose()?;
                    floors.insert(header.writer, range);
                    range
                }
            };
            let outcome = match range {
                None => {
                    if usize::try_from(writer_count).unwrap_or(usize::MAX) >= MAX_WRITERS_PER_SPACE
                    {
                        return refuse(RelayRefusalCode::WriterLimit, "space has too many writers");
                    }
                    writer_count += 1;
                    sqlx::query(
                        "INSERT INTO relay_floors (space_id, writer_id, floor, next_seq) \
                         VALUES (?, ?, ?, ?)",
                    )
                    .bind(space_bytes)
                    .bind(writer_bytes)
                    .bind(seq)
                    .bind(next_seq)
                    .execute(&mut *transaction)
                    .await?;
                    floors.insert(
                        header.writer,
                        Some((header.seq, header.seq.saturating_add(1))),
                    );
                    RelayPushOutcome::Stored
                }
                Some((floor, _)) if header.seq < floor => RelayPushOutcome::Trimmed,
                Some((_, next)) if header.seq < next => {
                    let stored: Vec<u8> = sqlx::query_scalar(
                        "SELECT record FROM relay_records \
                         WHERE space_id = ? AND writer_id = ? AND seq = ?",
                    )
                    .bind(space_bytes)
                    .bind(writer_bytes)
                    .bind(seq)
                    .fetch_one(&mut *transaction)
                    .await?;
                    if stored == *bytes {
                        RelayPushOutcome::Duplicate
                    } else {
                        RelayPushOutcome::SlotTaken
                    }
                }
                Some((floor, next)) if header.seq == next => {
                    sqlx::query(
                        "UPDATE relay_floors SET next_seq = ? WHERE space_id = ? AND writer_id = ?",
                    )
                    .bind(next_seq)
                    .bind(space_bytes)
                    .bind(writer_bytes)
                    .execute(&mut *transaction)
                    .await?;
                    floors.insert(header.writer, Some((floor, next + 1)));
                    RelayPushOutcome::Stored
                }
                Some(_) => RelayPushOutcome::Gap,
            };
            if outcome == RelayPushOutcome::Stored {
                sqlx::query(
                    "INSERT INTO relay_records (space_id, writer_id, seq, epoch, record, \
                     stored_at_ms) VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(space_bytes)
                .bind(writer_bytes)
                .bind(seq)
                .bind(i64::from(epoch))
                .bind(bytes.as_slice())
                .bind(now_ms)
                .execute(&mut *transaction)
                .await?;
                added_bytes += i64::try_from(bytes.len()).unwrap_or(i64::MAX);
            }
            outcomes.push(outcome);
        }
        add_stored_bytes(&mut transaction, space, added_bytes).await?;
        transaction.commit().await?;
        drop(connection);
        self.enforce_retention(space, now_ms).await?;
        Ok(outcomes)
    }

    /// Records after `have` that a credential for `epoch` may read: only records sealed under
    /// `epoch` or earlier. A writer's records stop at its first later-epoch record.
    pub async fn pull(
        &self,
        space: &SpaceId,
        epoch: u32,
        have: &HashMap<WriterId, u64>,
    ) -> StoreResult<PullPage> {
        let mut connection = self.pool.acquire().await?;
        if space_row(&mut connection, space).await?.is_none() {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        }
        let space_bytes = space.as_bytes().as_slice();
        let mut page = PullPage::default();
        let mut page_bytes = 0usize;
        'writers: for range in writer_ranges(&mut connection, space).await? {
            let want = have
                .get(&range.writer)
                .map_or(1, |seq| seq.saturating_add(1));
            if want < range.floor {
                page.behind_floor.push((range.writer, range.floor));
                continue;
            }
            if want >= range.next {
                continue;
            }
            let room = MAX_RELAY_PAGE_RECORDS - page.records.len();
            if room == 0 {
                page.more = true;
                break;
            }
            let rows = sqlx::query(
                "SELECT seq, epoch, length(record) AS size FROM relay_records \
                 WHERE space_id = ? AND writer_id = ? AND seq >= ? ORDER BY seq LIMIT ?",
            )
            .bind(space_bytes)
            .bind(range.writer.as_bytes().as_slice())
            .bind(to_sql(want, "vector sequence is too large")?)
            .bind(i64::try_from(room).unwrap_or(i64::MAX))
            .fetch_all(&mut *connection)
            .await?;
            let mut last = None;
            let mut stopped = false;
            for row in &rows {
                let seq: i64 = row.try_get("seq")?;
                let record_epoch: i64 = row.try_get("epoch")?;
                let size = usize::try_from(row.try_get::<i64, _>("size")?).unwrap_or(usize::MAX);
                if record_epoch > i64::from(epoch) {
                    stopped = true;
                    break;
                }
                if page_bytes.saturating_add(size) > RELAY_PAGE_BYTES
                    && (!page.records.is_empty() || last.is_some())
                {
                    page.more = true;
                    stopped = true;
                    break;
                }
                page_bytes = page_bytes.saturating_add(size);
                last = Some(seq);
            }
            if let Some(last) = last {
                let records: Vec<Vec<u8>> = sqlx::query_scalar(
                    "SELECT record FROM relay_records \
                     WHERE space_id = ? AND writer_id = ? AND seq >= ? AND seq <= ? ORDER BY seq",
                )
                .bind(space_bytes)
                .bind(range.writer.as_bytes().as_slice())
                .bind(to_sql(want, "vector sequence is too large")?)
                .bind(last)
                .fetch_all(&mut *connection)
                .await?;
                page.records.extend(records);
            }
            if page.more {
                break 'writers;
            }
            if !stopped && rows.len() >= room {
                page.more = true;
                break;
            }
        }
        Ok(page)
    }

    /// Key epoch entries registered after `after`.
    pub async fn epochs(&self, space: &SpaceId, after: u32) -> StoreResult<EpochPage> {
        let mut connection = self.pool.acquire().await?;
        let Some(row) = space_row(&mut connection, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        let rows = sqlx::query(
            "SELECT epoch, length(entry) AS size FROM relay_epochs \
             WHERE space_id = ? AND epoch > ? AND entry IS NOT NULL ORDER BY epoch LIMIT ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(i64::from(after))
        .bind(EPOCH_PAGE_ROWS)
        .fetch_all(&mut *connection)
        .await?;
        let mut page = EpochPage {
            current_epoch: row.current_epoch,
            more: i64::try_from(rows.len()).unwrap_or(i64::MAX) >= EPOCH_PAGE_ROWS,
            ..EpochPage::default()
        };
        let mut total = 0usize;
        for row in rows {
            let epoch: i64 = row.try_get("epoch")?;
            let size = usize::try_from(row.try_get::<i64, _>("size")?).unwrap_or(usize::MAX);
            if !page.entries.is_empty() && total.saturating_add(size) > RELAY_PAGE_BYTES {
                page.more = true;
                break;
            }
            total = total.saturating_add(size);
            let entry: Vec<u8> = sqlx::query_scalar(
                "SELECT entry FROM relay_epochs WHERE space_id = ? AND epoch = ?",
            )
            .bind(space.as_bytes().as_slice())
            .bind(epoch)
            .fetch_one(&mut *connection)
            .await?;
            page.entries.push((epoch_from_sql(epoch), entry));
        }
        Ok(page)
    }

    /// Registers `new_epoch` with its access key and key epoch entry. The registering
    /// credential must hold the current epoch and `new_epoch` must be the current epoch plus
    /// one; repeating a registration that already happened with the same key succeeds. A space
    /// keeps a bounded amount of entries, and a registration past it is refused.
    pub async fn register_epoch(
        &self,
        space: &SpaceId,
        session_epoch: u32,
        new_epoch: u32,
        access_key: &RelayAccessPublicKey,
        entry: &[u8],
        now_ms: i64,
    ) -> StoreResult<()> {
        if entry.is_empty() || entry.len() > MAX_RELAY_EPOCH_ENTRY_BYTES {
            return refuse(
                RelayRefusalCode::BadRequest,
                "epoch entry has an invalid size",
            );
        }
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        let space_bytes = space.as_bytes().as_slice();
        if new_epoch == row.current_epoch && session_epoch.checked_add(1) == Some(new_epoch) {
            let stored: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT access_key FROM relay_epochs WHERE space_id = ? AND epoch = ?",
            )
            .bind(space_bytes)
            .bind(i64::from(new_epoch))
            .fetch_optional(&mut *transaction)
            .await?;
            // The entry is never written here: the credential of the epoch below is one the
            // rotation may have left out.
            if stored.as_deref() == Some(access_key.as_bytes().as_slice()) {
                return Ok(());
            }
        }
        if session_epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        if row.current_epoch.checked_add(1) != Some(new_epoch) {
            return refuse(
                RelayRefusalCode::UnknownEpoch,
                "only the next epoch can be registered",
            );
        }
        sqlx::query(
            "INSERT INTO relay_epochs (space_id, epoch, access_key, entry, registered_at_ms) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(space_bytes)
        .bind(i64::from(new_epoch))
        .bind(access_key.as_bytes().as_slice())
        .bind(entry)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("UPDATE relay_spaces SET current_epoch = ? WHERE space_id = ?")
            .bind(i64::from(new_epoch))
            .bind(space_bytes)
            .execute(&mut *transaction)
            .await?;
        self.close_ended_epochs_in(&mut transaction, space, now_ms)
            .await?;
        epoch::require_entry_room(&mut transaction, space).await?;
        // Whoever the new epoch leaves out deposits nothing more, and what it left goes with the
        // epoch it was sealed in. A member deposits its pending proposals again, a joining device
        // asks for a head again, and a checkpoint, which carries the key of its epoch, is
        // granted again.
        for statement in [
            "DELETE FROM relay_proposals WHERE space_id = ?",
            "DELETE FROM relay_heads WHERE space_id = ?",
            "DELETE FROM relay_checkpoints WHERE space_id = ?",
        ] {
            sqlx::query(statement)
                .bind(space_bytes)
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Stores one asset chunk sealed under `epoch`, which must be current.
    pub async fn put_asset_chunk(
        &self,
        space: &SpaceId,
        epoch: u32,
        header: &RelayAssetHeader,
        chunk: &[u8],
        now_ms: i64,
    ) -> StoreResult<RelayAssetOutcome> {
        if header.space != *space || header.epoch != epoch {
            return refuse(
                RelayRefusalCode::BadRecord,
                "chunk names another space or epoch",
            );
        }
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        let space_bytes = space.as_bytes().as_slice();
        let asset_bytes = header.asset.as_bytes().as_slice();
        let counts: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT chunk_count FROM relay_assets WHERE space_id = ? AND asset_id = ?",
        )
        .bind(space_bytes)
        .bind(asset_bytes)
        .fetch_all(&mut *transaction)
        .await?;
        if counts.iter().any(|count| *count != i64::from(header.count)) {
            return refuse(
                RelayRefusalCode::AssetMismatch,
                "chunk count differs from the asset",
            );
        }
        let stored: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT chunk FROM relay_assets WHERE space_id = ? AND asset_id = ? AND chunk_index = ?",
        )
        .bind(space_bytes)
        .bind(asset_bytes)
        .bind(i64::from(header.index))
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some(stored) = stored {
            return Ok(if stored == chunk {
                RelayAssetOutcome::Duplicate
            } else {
                RelayAssetOutcome::SlotTaken
            });
        }
        let last_read: Option<i64> = sqlx::query_scalar(
            "SELECT MAX(last_read_at_ms) FROM relay_assets WHERE space_id = ? AND asset_id = ?",
        )
        .bind(space_bytes)
        .bind(asset_bytes)
        .fetch_one(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO relay_assets (space_id, asset_id, chunk_index, chunk_count, epoch, chunk, \
             stored_at_ms, last_read_at_ms) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(space_bytes)
        .bind(asset_bytes)
        .bind(i64::from(header.index))
        .bind(i64::from(header.count))
        .bind(i64::from(epoch))
        .bind(chunk)
        .bind(now_ms)
        .bind(last_read.unwrap_or(now_ms).max(now_ms))
        .execute(&mut *transaction)
        .await?;
        add_stored_bytes(
            &mut transaction,
            space,
            i64::try_from(chunk.len()).unwrap_or(i64::MAX),
        )
        .await?;
        transaction.commit().await?;
        drop(connection);
        self.enforce_retention(space, now_ms).await?;
        Ok(RelayAssetOutcome::Stored)
    }

    /// One asset chunk a credential for `epoch` may read. Reading marks the asset as read.
    pub async fn asset_chunk(
        &self,
        space: &SpaceId,
        epoch: u32,
        asset: &[u8; RELAY_ASSET_ID_BYTES],
        index: u32,
        now_ms: i64,
    ) -> StoreResult<Vec<u8>> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        if space_row(&mut transaction, space).await?.is_none() {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        }
        let space_bytes = space.as_bytes().as_slice();
        let row = sqlx::query(
            "SELECT chunk, epoch FROM relay_assets \
             WHERE space_id = ? AND asset_id = ? AND chunk_index = ?",
        )
        .bind(space_bytes)
        .bind(asset.as_slice())
        .bind(i64::from(index))
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(row) = row else {
            return refuse(RelayRefusalCode::NotFound, "chunk is not stored");
        };
        let chunk_epoch: i64 = row.try_get("epoch")?;
        if chunk_epoch > i64::from(epoch) {
            return refuse(RelayRefusalCode::NotFound, "chunk is not stored");
        }
        let chunk: Vec<u8> = row.try_get("chunk")?;
        sqlx::query(
            "UPDATE relay_assets SET last_read_at_ms = ? WHERE space_id = ? AND asset_id = ?",
        )
        .bind(now_ms)
        .bind(space_bytes)
        .bind(asset.as_slice())
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(chunk)
    }

    /// The assets among `assets` stored completely and readable by a credential for `epoch`.
    pub async fn complete_assets(
        &self,
        space: &SpaceId,
        epoch: u32,
        assets: &[[u8; RELAY_ASSET_ID_BYTES]],
    ) -> StoreResult<Vec<[u8; RELAY_ASSET_ID_BYTES]>> {
        let mut connection = self.pool.acquire().await?;
        if space_row(&mut connection, space).await?.is_none() {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        }
        let mut complete = Vec::new();
        for asset in assets {
            let found: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM relay_assets WHERE space_id = ? AND asset_id = ? \
                 GROUP BY asset_id HAVING COUNT(*) = MAX(chunk_count) AND MAX(epoch) <= ?",
            )
            .bind(space.as_bytes().as_slice())
            .bind(asset.as_slice())
            .bind(i64::from(epoch))
            .fetch_optional(&mut *connection)
            .await?;
            if found.is_some() && !complete.contains(asset) {
                complete.push(*asset);
            }
        }
        Ok(complete)
    }

    /// Trims a space by age, then its part of the quota to that part's limit, oldest first:
    /// records in arrival order, which is always the front of their writer, and assets whole in
    /// order of last read. A space claimed with a setup token is a part of its own, and the
    /// spaces it claimed are another, so neither trims the other. Among claimed spaces each item
    /// comes from the one that holds the most, so filling one does not push out what smaller
    /// ones hold.
    pub async fn enforce_retention(&self, space: &SpaceId, now_ms: i64) -> StoreResult<()> {
        let max_age_ms = i64::try_from(self.retention.max_age.as_millis()).unwrap_or(i64::MAX);
        let cutoff = now_ms.saturating_sub(max_age_ms);
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return Ok(());
        };
        let part = QuotaPart::of(space, &row);
        let limit = part.limit(&mut transaction, &self.retention).await?;
        while evict_next(&mut transaction, space, cutoff, false).await? {}
        while let Some((stored, largest)) = part.usage(&mut transaction).await? {
            if stored <= limit || !evict_next(&mut transaction, &largest, cutoff, true).await? {
                break;
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Trims every space, drops expired mailbox messages and digests, and deletes expired setup
    /// tokens.
    pub async fn sweep(&self, now_ms: i64) -> StoreResult<()> {
        sqlx::query("DELETE FROM relay_setup_tokens WHERE expires_at_ms <= ?")
            .bind(now_ms)
            .execute(&self.pool)
            .await?;
        self.sweep_mailboxes(now_ms).await?;
        self.sweep_checkpoints(now_ms).await?;
        let mut after: Vec<u8> = Vec::new();
        loop {
            let spaces: Vec<Vec<u8>> = sqlx::query_scalar(
                "SELECT space_id FROM relay_spaces WHERE space_id > ? ORDER BY space_id LIMIT ?",
            )
            .bind(after.as_slice())
            .bind(RETENTION_BATCH)
            .fetch_all(&self.pool)
            .await?;
            let Some(last) = spaces.last().cloned() else {
                break;
            };
            for space in spaces {
                if let Some(space) = SpaceId::from_slice(&space) {
                    self.close_ended_epochs(&space, now_ms).await?;
                    self.enforce_retention(&space, now_ms).await?;
                }
            }
            after = last;
        }
        Ok(())
    }
}

/// Picks what retention trims next: `Some(true)` for the oldest record, `Some(false)` for the
/// least recently read asset, `None` when nothing is expired and the space is within quota.
/// Expired items go first; over quota the older of the two goes.
fn choose_eviction(
    record_time: Option<i64>,
    asset_time: Option<i64>,
    cutoff: i64,
    over_quota: bool,
) -> Option<bool> {
    let record_expired = record_time.is_some_and(|time| time < cutoff);
    let asset_expired = asset_time.is_some_and(|time| time < cutoff);
    if record_expired || asset_expired || over_quota {
        let candidates = (
            record_time.filter(|_| record_expired || !asset_expired),
            asset_time.filter(|_| asset_expired || !record_expired),
        );
        match candidates {
            (Some(record), Some(asset)) => Some(record <= asset),
            (Some(_), None) => Some(true),
            (None, Some(_)) => Some(false),
            (None, None) => None,
        }
    } else {
        None
    }
}

/// Trims the next item of `space` that [`choose_eviction`] picks. Returns whether it trimmed one.
async fn evict_next(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    cutoff: i64,
    over_quota: bool,
) -> StoreResult<bool> {
    let space_bytes = space.as_bytes().as_slice();
    let record = sqlx::query(
        "SELECT arrival, writer_id, seq, stored_at_ms, length(record) AS size \
         FROM relay_records WHERE space_id = ? ORDER BY arrival LIMIT 1",
    )
    .bind(space_bytes)
    .fetch_optional(&mut *connection)
    .await?;
    let asset = sqlx::query(
        "SELECT asset_id, MAX(last_read_at_ms) AS read_at, SUM(length(chunk)) AS size \
         FROM relay_assets WHERE space_id = ? GROUP BY asset_id \
         ORDER BY read_at, asset_id LIMIT 1",
    )
    .bind(space_bytes)
    .fetch_optional(&mut *connection)
    .await?;
    let record_time = record
        .as_ref()
        .map(|row| row.try_get::<i64, _>("stored_at_ms"))
        .transpose()?;
    let asset_time = asset
        .as_ref()
        .map(|row| row.try_get::<i64, _>("read_at"))
        .transpose()?;
    let Some(evict_record) = choose_eviction(record_time, asset_time, cutoff, over_quota) else {
        return Ok(false);
    };
    if evict_record {
        let Some(record) = record else {
            return Ok(false);
        };
        evict_front_record(connection, space, &record).await?;
    } else {
        let Some(asset) = asset else {
            return Ok(false);
        };
        let asset_id: Vec<u8> = asset.try_get("asset_id")?;
        let size: i64 = asset.try_get("size")?;
        sqlx::query("DELETE FROM relay_assets WHERE space_id = ? AND asset_id = ?")
            .bind(space_bytes)
            .bind(asset_id.as_slice())
            .execute(&mut *connection)
            .await?;
        add_stored_bytes(connection, space, -size).await?;
    }
    Ok(true)
}

/// The spaces that one limit covers and that trimming chooses among.
enum QuotaPart {
    /// A space claimed with a setup token, alone.
    Claimant(SpaceId),
    /// Every space the named space claimed, also after that space is gone.
    ClaimedBy(SpaceId),
}

impl QuotaPart {
    fn of(space: &SpaceId, row: &SpaceRow) -> Self {
        row.claimant.map_or(Self::Claimant(*space), Self::ClaimedBy)
    }

    /// Bytes the spaces of this part may hold together.
    async fn limit(
        &self,
        connection: &mut SqliteConnection,
        retention: &RetentionPolicy,
    ) -> StoreResult<i64> {
        let bytes = match self {
            Self::Claimant(space) if has_claimed_spaces(connection, space).await? => {
                retention.claimant_bytes()
            }
            Self::Claimant(_) => retention.quota_bytes,
            Self::ClaimedBy(_) => retention.claimed_bytes(),
        };
        Ok(i64::try_from(bytes).unwrap_or(i64::MAX))
    }

    /// Bytes the spaces of this part hold together, with the space among them that holds the
    /// most. `None` when none of them exists.
    async fn usage(
        &self,
        connection: &mut SqliteConnection,
    ) -> StoreResult<Option<(i64, SpaceId)>> {
        let (query, id) = match self {
            Self::Claimant(space) => (
                "SELECT space_id, stored_bytes FROM relay_spaces WHERE space_id = ?",
                space,
            ),
            Self::ClaimedBy(claimant) => (
                "SELECT space_id, stored_bytes FROM relay_spaces WHERE claimant_id = ? \
                 ORDER BY stored_bytes DESC, space_id",
                claimant,
            ),
        };
        let rows = sqlx::query(query)
            .bind(id.as_bytes().as_slice())
            .fetch_all(&mut *connection)
            .await?;
        let mut total = 0i64;
        for row in &rows {
            total = total.saturating_add(row.try_get("stored_bytes")?);
        }
        let Some(largest) = rows.first() else {
            return Ok(None);
        };
        let largest: Vec<u8> = largest.try_get("space_id")?;
        Ok(Some((total, space_from_sql(&largest)?)))
    }
}

/// Spaces and mailboxes that name `claimant`, which need not exist itself. Both count toward
/// one claim limit.
async fn claimed_count(connection: &mut SqliteConnection, claimant: &SpaceId) -> StoreResult<u64> {
    let claimed: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM relay_spaces WHERE claimant_id = ?1) + \
         (SELECT COUNT(*) FROM relay_mailboxes WHERE claimant_id = ?1)",
    )
    .bind(claimant.as_bytes().as_slice())
    .fetch_one(&mut *connection)
    .await?;
    Ok(from_sql(claimed))
}

impl RelayStore {
    /// Refuses with [`RelayRefusalCode::ClaimLimit`] when `claimant` holds as many spaces and
    /// mailboxes as it may.
    async fn check_claim_limit(
        &self,
        connection: &mut SqliteConnection,
        claimant: &SpaceId,
    ) -> StoreResult<()> {
        if claimed_count(connection, claimant).await? >= self.claims.max_claims_per_claimant {
            return refuse(
                RelayRefusalCode::ClaimLimit,
                "the claimant holds as many spaces and mailboxes as it may",
            );
        }
        Ok(())
    }
}

/// Whether `signer` is an admin of `claimant`, and `claimant` is the vault of this relay or a
/// space claimed with a setup token, which is what lets it claim spaces and mailboxes without one.
async fn may_claim(
    connection: &mut SqliteConnection,
    claimant: &SpaceId,
    signer: &AdminPublicKey,
) -> StoreResult<bool> {
    let vault: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT admin_keys FROM relay_vault_claimant WHERE space_id = ?")
            .bind(claimant.as_bytes().as_slice())
            .fetch_optional(&mut *connection)
            .await?;
    if let Some(keys) = vault {
        return Ok(split_keys(&keys)?.contains(signer));
    }
    Ok(space_row(connection, claimant)
        .await?
        .is_some_and(|row| row.claimant.is_none() && row.admins.contains(signer)))
}

/// Whether the relay holds a space that names `claimant`, which need not exist itself.
async fn has_claimed_spaces(
    connection: &mut SqliteConnection,
    claimant: &SpaceId,
) -> StoreResult<bool> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM relay_spaces WHERE claimant_id = ? LIMIT 1")
            .bind(claimant.as_bytes().as_slice())
            .fetch_optional(&mut *connection)
            .await?;
    Ok(found.is_some())
}

struct SpaceRow {
    /// Space whose admin authorized the claim; `None` for a claim with a setup token.
    claimant: Option<SpaceId>,
    current_epoch: u32,
    /// Newest epoch whose credentials the relay refuses outright; zero when none.
    closed_through: u32,
    admins: Vec<AdminPublicKey>,
    admin_counter: u64,
    stored_bytes: u64,
    epoch_holder: Option<EpochHolder>,
}

impl SpaceRow {
    fn check_admin(&self, signer: &AdminPublicKey, counter: u64) -> StoreResult<()> {
        if !self.admins.contains(signer) {
            return refuse(RelayRefusalCode::AdminSignature, "signer is not an admin");
        }
        if counter <= self.admin_counter {
            return Err(StoreError::StaleAdminCounter(self.admin_counter));
        }
        Ok(())
    }

    /// The holder of the epochs while the admin set carries its key. An admin that left the set
    /// holds nothing, whatever term it named.
    fn present_holder(&self) -> Option<EpochHolder> {
        self.epoch_holder
            .filter(|holder| self.admins.contains(&holder.key))
    }
}

async fn space_row(
    connection: &mut SqliteConnection,
    space: &SpaceId,
) -> StoreResult<Option<SpaceRow>> {
    let row = sqlx::query(
        "SELECT claimant_id, current_epoch, closed_through, admin_keys, admin_counter, \
         stored_bytes, epoch_holder_key, epoch_holder_term \
         FROM relay_spaces WHERE space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let keys: Vec<u8> = row.try_get("admin_keys")?;
    let admins = split_keys(&keys)?;
    let claimant: Option<Vec<u8>> = row.try_get("claimant_id")?;
    let holder: Option<Vec<u8>> = row.try_get("epoch_holder_key")?;
    let term = epoch_from_sql(row.try_get("epoch_holder_term")?);
    let epoch_holder = holder
        .map(|key| AdminPublicKey::from_slice(&key).map(|key| EpochHolder { key, term }))
        .transpose()
        .map_err(|_| stored_key_error())?;
    Ok(Some(SpaceRow {
        epoch_holder,
        claimant: claimant.as_deref().map(space_from_sql).transpose()?,
        current_epoch: epoch_from_sql(row.try_get("current_epoch")?),
        closed_through: epoch_from_sql(row.try_get("closed_through")?),
        admins,
        admin_counter: from_sql(row.try_get("admin_counter")?),
        stored_bytes: from_sql(row.try_get("stored_bytes")?),
    }))
}

async fn writer_ranges(
    connection: &mut SqliteConnection,
    space: &SpaceId,
) -> StoreResult<Vec<WriterRange>> {
    let rows = sqlx::query(
        "SELECT writer_id, floor, next_seq FROM relay_floors WHERE space_id = ? \
         ORDER BY writer_id",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *connection)
    .await?;
    rows.into_iter()
        .map(|row| {
            let writer: Vec<u8> = row.try_get("writer_id")?;
            Ok(WriterRange {
                writer: writer_from_sql(&writer)?,
                floor: from_sql(row.try_get("floor")?),
                next: from_sql(row.try_get("next_seq")?),
            })
        })
        .collect()
}

fn join_keys(keys: &[AdminPublicKey]) -> Vec<u8> {
    keys.iter().flat_map(|key| *key.as_bytes()).collect()
}

fn stored_key_error() -> StoreError {
    StoreError::Database(sqlx::Error::Protocol("stored admin key".into()))
}

/// The keys [`join_keys`] stored.
fn split_keys(bytes: &[u8]) -> StoreResult<Vec<AdminPublicKey>> {
    let (keys, []) = bytes.as_chunks::<PUBLIC_KEY_BYTES>() else {
        return Err(stored_key_error());
    };
    Ok(keys
        .iter()
        .copied()
        .map(AdminPublicKey::from_bytes)
        .collect())
}

async fn set_admins(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    admins: &[AdminPublicKey],
    counter: i64,
) -> StoreResult<()> {
    sqlx::query("UPDATE relay_spaces SET admin_keys = ?, admin_counter = ? WHERE space_id = ?")
        .bind(join_keys(admins))
        .bind(counter)
        .bind(space.as_bytes().as_slice())
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Makes `epoch` with `access_key` the newest epoch of a space and deletes everything stored
/// above it. When the stored key of `epoch` differs, its entry, records, and chunks were written
/// by whoever registered that wrong key, so they go too. `entry` becomes the entry of `epoch` when
/// given, and every epoch up to `revoked_through` closes. An admin's entry is stored whatever the
/// space already keeps.
///
/// A writer's records never move to a lower epoch as its sequence grows, so the deleted records
/// of each writer are a suffix of its stored range: its next sequence becomes the first deleted
/// one, and a writer with nothing left loses its range entirely.
async fn repair_epoch(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    epoch: u32,
    access_key: &RelayAccessPublicKey,
    entry: Option<&[u8]>,
    revoked_through: u32,
    now_ms: i64,
) -> StoreResult<()> {
    let space_bytes = space.as_bytes().as_slice();
    let stored_key: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT access_key FROM relay_epochs WHERE space_id = ? AND epoch = ?")
            .bind(space_bytes)
            .bind(i64::from(epoch))
            .fetch_optional(&mut *connection)
            .await?;
    let key_kept = stored_key.as_deref() == Some(access_key.as_bytes().as_slice());
    let last_kept = if key_kept {
        i64::from(epoch)
    } else {
        i64::from(epoch) - 1
    };
    let cut: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, MIN(seq) FROM relay_records WHERE space_id = ? AND epoch > ? \
         GROUP BY writer_id",
    )
    .bind(space_bytes)
    .bind(last_kept)
    .fetch_all(&mut *connection)
    .await?;
    let removed_bytes: i64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(length(record)), 0) FROM relay_records \
                 WHERE space_id = ?1 AND epoch > ?2) \
              + (SELECT COALESCE(SUM(length(chunk)), 0) FROM relay_assets \
                 WHERE space_id = ?1 AND epoch > ?2) \
              + (SELECT COALESCE(SUM(length(record)), 0) FROM relay_authorization \
                 WHERE space_id = ?1 AND epoch > ?2)",
    )
    .bind(space_bytes)
    .bind(last_kept)
    .fetch_one(&mut *connection)
    .await?;
    for statement in [
        "DELETE FROM relay_proposals WHERE space_id = ?",
        "DELETE FROM relay_heads WHERE space_id = ?",
        "DELETE FROM relay_checkpoints WHERE space_id = ?",
    ] {
        sqlx::query(statement)
            .bind(space_bytes)
            .execute(&mut *connection)
            .await?;
    }
    for statement in [
        "DELETE FROM relay_authorization WHERE space_id = ? AND epoch > ?",
        "DELETE FROM relay_records WHERE space_id = ? AND epoch > ?",
        "DELETE FROM relay_assets WHERE space_id = ? AND epoch > ?",
        "DELETE FROM relay_epochs WHERE space_id = ? AND epoch > ?",
    ] {
        sqlx::query(statement)
            .bind(space_bytes)
            .bind(last_kept)
            .execute(&mut *connection)
            .await?;
    }
    for (writer, first_cut) in cut {
        sqlx::query("DELETE FROM relay_floors WHERE space_id = ? AND writer_id = ? AND floor >= ?")
            .bind(space_bytes)
            .bind(writer.as_slice())
            .bind(first_cut)
            .execute(&mut *connection)
            .await?;
        sqlx::query(
            "UPDATE relay_floors SET next_seq = MIN(next_seq, ?) \
             WHERE space_id = ? AND writer_id = ?",
        )
        .bind(first_cut)
        .bind(space_bytes)
        .bind(writer.as_slice())
        .execute(&mut *connection)
        .await?;
    }
    if !key_kept {
        sqlx::query(
            "INSERT INTO relay_epochs (space_id, epoch, access_key, entry, registered_at_ms) \
             VALUES (?, ?, ?, NULL, ?)",
        )
        .bind(space_bytes)
        .bind(i64::from(epoch))
        .bind(access_key.as_bytes().as_slice())
        .bind(now_ms)
        .execute(&mut *connection)
        .await?;
    }
    if let Some(entry) = entry {
        sqlx::query("UPDATE relay_epochs SET entry = ? WHERE space_id = ? AND epoch = ?")
            .bind(entry)
            .bind(space_bytes)
            .bind(i64::from(epoch))
            .execute(&mut *connection)
            .await?;
    }
    // A closing that only a wrong registration brought about goes with it: the epoch below a
    // replaced key gets the window of the key that replaces it. A revocation stands on its own and
    // ends below the epoch that becomes current, so a repair leaves that epoch's credentials
    // usable whatever was revoked above it and reopens none that was revoked below it.
    let still_closed = if key_kept {
        i64::from(epoch) - 1
    } else {
        i64::from(epoch) - 2
    };
    sqlx::query(
        "UPDATE relay_spaces SET \
         revoked_through = MIN(MAX(revoked_through, ?1), ?2), \
         closed_through = MAX(MIN(closed_through, MAX(?3, 0)), \
                              MIN(MAX(revoked_through, ?1), ?2)) \
         WHERE space_id = ?4",
    )
    .bind(i64::from(revoked_through))
    .bind(i64::from(epoch) - 1)
    .bind(still_closed)
    .bind(space_bytes)
    .execute(&mut *connection)
    .await?;
    add_stored_bytes(connection, space, -removed_bytes).await
}

async fn add_stored_bytes(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    delta: i64,
) -> StoreResult<()> {
    sqlx::query(
        "UPDATE relay_spaces SET stored_bytes = MAX(0, stored_bytes + ?) WHERE space_id = ?",
    )
    .bind(delta)
    .bind(space.as_bytes().as_slice())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

async fn evict_front_record(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    record: &sqlx::sqlite::SqliteRow,
) -> StoreResult<()> {
    let arrival: i64 = record.try_get("arrival")?;
    let writer: Vec<u8> = record.try_get("writer_id")?;
    let seq: i64 = record.try_get("seq")?;
    let size: i64 = record.try_get("size")?;
    sqlx::query("DELETE FROM relay_records WHERE arrival = ?")
        .bind(arrival)
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "UPDATE relay_floors SET floor = MAX(floor, MIN(next_seq, ? + 1)) \
         WHERE space_id = ? AND writer_id = ?",
    )
    .bind(seq)
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_slice())
    .execute(&mut *connection)
    .await?;
    add_stored_bytes(connection, space, -size).await
}
