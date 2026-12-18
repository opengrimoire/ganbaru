//! Deterministic seeded vaults for measurement: `tiny`, `y1`, and `y4`.
//!
//! The builder writes a migrated vault database that looks like one heavy all-day user after one
//! year (`y1`) or four years (`y4`) of use, plus `tiny`, a few rows of everything that builds in
//! well under a second so every measurement also runs in the normal test gate.
//!
//! # Determinism
//!
//! A build takes a fixed [`SeedOptions::seed`] and an anchor date ([`SeedOptions::anchor`]), the
//! last day of the seeded history. Every identifier, text, and timestamp comes from a
//! [`rng::SplitMix64`] stream forked per domain or from the anchor, never from the wall clock,
//! so the same options write the same rows. Sync capture triggers stamp rows with the current
//! time; the builder rewrites those stamps from the anchor once seeding ends.
//!
//! # Profiles
//!
//! [`SeedCounts`] holds the growing dimensions. `y4` is exactly four times `y1` in each of them,
//! and the history span grows with it (365 days against 1,460), so visible windows stay
//! comparable: a Calendar week holds the same number of events in both profiles, list pages hold
//! the same page size, and only the totals behind them grow. Dimensions that describe one object
//! (timeline rows per agent thread, blocks per ordinary page) stay the same in both.
//!
//! [`AddOnFixtures`] holds the fixed objects the action contracts open by name: a 5,000-task
//! project, a project with 16,000 completed tasks, Notes pages of 5,000 blocks, two Notes
//! databases of 2,000 rows, and a 500-message Chat channel. They are identical in `y1` and `y4`
//! and sit outside the profile counts, so an action on them measures how the surrounding growth
//! affects the same object. `tiny` holds small versions of each.
//!
//! # Shapes
//!
//! [`SeedShape::Standalone`] is a vault with no paired device, relay, or contacts: every seeded
//! row waits in the sync capture table, as on a vault that never shared a space.
//! [`SeedShape::Paired`] adds a two-device sync history (see [`sync_history`]): the vault's own
//! space, an anchor device, a second enrolled device, and signed operations for the seeded rows.
//! Device and writer keys live outside the vault, so a paired build also returns the device
//! folder holding them. Signatures and key generation in a paired build are not deterministic;
//! the row data is.
//! The tests check the paired shape on `tiny` only. A paired `y1` takes more than an hour and a
//! paired `y4` many hours, and neither has completed a build, so their sync counts are unverified.
//!
//! # What is not on disk
//!
//! A seeded vault is its database only. Rows that name managed files (Quick note images, Music
//! artwork) point at files that do not exist, and projects have no working folder on disk; the
//! measured paths read rows, so a missing file shows only where a view would load its bytes.
//!
//! # Speed and the cache
//!
//! The builder writes through a dedicated seeding connection with relaxed durability (memory
//! journal, `synchronous=OFF`) on a file no vault pool has open; production pragmas and the
//! vault pool are untouched. Rows go in through the domain write paths where those are fast
//! enough and through bulk SQL elsewhere, inside the same triggers and constraints a real write
//! meets. `y1` and `y4` are built once into `<target>/seeded-vaults/`, keyed by
//! [`SEEDER_VERSION`], the migration set, the profile, the shape, the anchor, and the seed, and
//! reused by file copy. An entry of an older migration set is upgraded by applying the missing
//! migrations, and one of the previous seeder version by running the stage it lacks; see [`cache`].
//! The builder runs no `ANALYZE`, so the planner sees the same missing statistics a fresh install
//! does.
//!
//! # Entry points
//!
//! - [`seeded_database`] returns a private copy that a test may mutate.
//! - [`build_seeded_database`] writes a new database file.
//! - [`write_seeded_vault_folder`] writes a complete vault folder (marker and database) that a
//!   release build opens as a normal vault; `pnpm -w run seed:vault -- <profile> <path>` drives
//!   it through an ignored test.

use chrono::NaiveDate;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod cache;
mod calendar;
mod chat;
mod chat_readers;
mod distractions;
mod focus;
mod notes;
mod projects;
mod quick_notes;
mod receipts;
pub(crate) mod rng;
mod seal_order;
pub(crate) mod sync_history;
#[cfg(test)]
mod tests;

/// Version of the seeded data shape. Raise it whenever a builder writes different rows, so a
/// cached vault of an older shape is replaced.
pub(crate) const SEEDER_VERSION: u32 = 5;

/// The seeder version a cached standalone vault can have and still become a current one. Its rows are
/// those of [`seed_previous_version`], so running [`chat_readers`] on a copy gives the rows of a
/// fresh build.
const PREVIOUS_SEEDER_VERSION: u32 = 4;

/// Version of the paired history built on the seeded rows. Raise it whenever the history changes but
/// the rows do not, so only cached paired builds are replaced.
pub(crate) const PAIRED_VERSION: u32 = 1;

/// The seed every measurement uses unless it asks for another.
pub(crate) const DEFAULT_SEED: u64 = 0x6761_6E62_6172_7531;

/// Vault id of every seeded vault folder, and the personal space id of a paired build.
pub(crate) const SEEDED_VAULT_ID: &str = "vault-seeded-measurement";

/// The anchor every measurement uses unless it asks for another: the last day of the seeded
/// history.
pub(crate) fn default_anchor() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 30).unwrap_or_default()
}

/// The size of a seeded vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SeedProfile {
    /// A few rows of everything, for the normal test gate.
    Tiny,
    /// One year of heavy use.
    Y1,
    /// Four years of heavy use, four times `y1` in every growing dimension.
    Y4,
}

impl SeedProfile {
    /// The profile's name as the root script and cache keys spell it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Y1 => "y1",
            Self::Y4 => "y4",
        }
    }

    /// The profile named `name`.
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        match name {
            "tiny" => Ok(Self::Tiny),
            "y1" => Ok(Self::Y1),
            "y4" => Ok(Self::Y4),
            other => Err(format!("unknown seeded vault profile {other:?}")),
        }
    }

    /// The growing dimensions of the profile.
    pub(crate) fn counts(self) -> SeedCounts {
        match self {
            Self::Tiny => SeedCounts::TINY,
            Self::Y1 => SeedCounts::Y1,
            Self::Y4 => SeedCounts::Y1.times(4),
        }
    }

    /// The fixed objects the action contracts open by name.
    pub(crate) fn add_ons(self) -> AddOnFixtures {
        match self {
            Self::Tiny => AddOnFixtures::TINY,
            Self::Y1 | Self::Y4 => AddOnFixtures::FULL,
        }
    }

    /// Whether builds of the profile are cached in the target directory.
    fn cached(self) -> bool {
        !matches!(self, Self::Tiny)
    }
}

/// Whether a seeded vault carries a two-device sync history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SeedShape {
    /// No paired device, relay, or contacts.
    Standalone,
    /// An anchor device and a second enrolled device with signed operations for the seeded rows.
    Paired,
}

impl SeedShape {
    fn name(self) -> &'static str {
        match self {
            Self::Standalone => "standalone",
            Self::Paired => "paired",
        }
    }
}

/// What to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeedOptions {
    pub profile: SeedProfile,
    pub shape: SeedShape,
    /// The last day of the seeded history.
    pub anchor: NaiveDate,
    pub seed: u64,
}

impl SeedOptions {
    /// A standalone vault of `profile` with the default anchor and seed.
    pub(crate) fn standalone(profile: SeedProfile) -> Self {
        Self {
            profile,
            shape: SeedShape::Standalone,
            anchor: default_anchor(),
            seed: DEFAULT_SEED,
        }
    }

    /// A paired vault of `profile` with the default anchor and seed.
    pub(crate) fn paired(profile: SeedProfile) -> Self {
        Self {
            shape: SeedShape::Paired,
            ..Self::standalone(profile)
        }
    }

    /// Whether the build holds the dense Music library. A paired `tiny` leaves it out: its rows
    /// outnumber every other seeded row many times over, and sealing them takes minutes.
    pub(crate) fn dense_music(&self) -> bool {
        self.profile != SeedProfile::Tiny || self.shape == SeedShape::Standalone
    }

    /// The cache entry name: every part a build depends on.
    fn cache_key(&self) -> String {
        format!("{}-{}", self.build_key(), cache::migration_set_hash())
    }

    /// The cache key without its migration set, so entries that share it hold the same build at
    /// different schema versions.
    fn build_key(&self) -> String {
        self.build_key_of(SEEDER_VERSION)
    }

    /// The build key of the entry of [`PREVIOUS_SEEDER_VERSION`] this build can start from. A paired
    /// build has none: its operations already carry the older rows.
    fn previous_build_key(&self) -> Option<String> {
        (self.shape == SeedShape::Standalone).then(|| self.build_key_of(PREVIOUS_SEEDER_VERSION))
    }

    fn build_key_of(&self, seeder_version: u32) -> String {
        let history = match self.shape {
            SeedShape::Standalone => String::new(),
            SeedShape::Paired => format!(".{PAIRED_VERSION}"),
        };
        format!(
            "{}-v{seeder_version}{history}-{}-{:016x}",
            self.cache_prefix(),
            self.anchor.format("%Y%m%d"),
            self.seed,
        )
    }

    /// The part of the cache key that names the slot one entry occupies, so another entry for
    /// the same slot is stale.
    fn cache_prefix(&self) -> String {
        format!("{}-{}", self.profile.name(), self.shape.name())
    }
}

/// The growing dimensions of a profile. `y4` is [`SeedCounts::Y1`] times four.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeedCounts {
    /// Days of history before the anchor.
    pub span_days: u32,
    pub calendar_single_events: u32,
    /// Recurring series, each with overrides, rdates, and exdates; 30 percent with reminders.
    pub calendar_series: u32,
    pub focus_runs: u32,
    pub projects: u32,
    /// Tasks across the ordinary projects, 80 percent completed.
    pub tasks: u32,
    pub notes_pages: u32,
    pub notes_blocks: u32,
    pub notes_history_snapshots: u32,
    pub quick_notes: u32,
    pub agent_threads: u32,
    /// Chat organizational messages across the ordinary channels.
    pub chat_messages: u32,
    /// Chat provider events across the agent threads.
    pub provider_events: u32,
    /// Days of distraction usage totals and block history.
    pub distraction_days: u32,
    /// Days of device-local receipts and Notes undo state.
    pub receipt_days: u32,
    /// Sync operations in a paired build.
    pub sync_ops: u32,
    /// Authorization records in a paired build.
    pub sync_auth_records: u32,
}

impl SeedCounts {
    /// One year of heavy use, from the profile table in `goal/performance/measurement.md`.
    pub(crate) const Y1: Self = Self {
        span_days: 365,
        calendar_single_events: 6_000,
        calendar_series: 40,
        focus_runs: 3_650,
        projects: 12,
        tasks: 5_000,
        notes_pages: 1_250,
        notes_blocks: 50_000,
        notes_history_snapshots: 5_000,
        quick_notes: 2_500,
        agent_threads: 50,
        chat_messages: 20_000,
        provider_events: 200_000,
        distraction_days: 365,
        receipt_days: 365,
        sync_ops: 125_000,
        sync_auth_records: 100,
    };

    /// A few rows of everything.
    pub(crate) const TINY: Self = Self {
        span_days: 14,
        calendar_single_events: 12,
        calendar_series: 3,
        focus_runs: 6,
        projects: 2,
        tasks: 20,
        notes_pages: 6,
        notes_blocks: 60,
        notes_history_snapshots: 6,
        quick_notes: 12,
        agent_threads: 2,
        chat_messages: 30,
        provider_events: 120,
        distraction_days: 3,
        receipt_days: 3,
        sync_ops: 400,
        sync_auth_records: 8,
    };

    /// Every growing dimension times `factor`.
    pub(crate) const fn times(self, factor: u32) -> Self {
        Self {
            span_days: self.span_days * factor,
            calendar_single_events: self.calendar_single_events * factor,
            calendar_series: self.calendar_series * factor,
            focus_runs: self.focus_runs * factor,
            projects: self.projects * factor,
            tasks: self.tasks * factor,
            notes_pages: self.notes_pages * factor,
            notes_blocks: self.notes_blocks * factor,
            notes_history_snapshots: self.notes_history_snapshots * factor,
            quick_notes: self.quick_notes * factor,
            agent_threads: self.agent_threads * factor,
            chat_messages: self.chat_messages * factor,
            provider_events: self.provider_events * factor,
            distraction_days: self.distraction_days * factor,
            receipt_days: self.receipt_days * factor,
            sync_ops: self.sync_ops * factor,
            sync_auth_records: self.sync_auth_records * factor,
        }
    }

    /// Timeline rows in every agent thread: fixed, so a thread page costs the same in every
    /// profile.
    pub(crate) fn timeline_rows_per_thread(self) -> u32 {
        if self.agent_threads <= SeedCounts::TINY.agent_threads {
            10
        } else {
            500
        }
    }
}

/// Fixed objects the action contracts open by name, outside the profile counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AddOnFixtures {
    /// Tasks in the large project, which spans at least five list pages.
    pub large_project_tasks: u32,
    /// Completed tasks in the project that holds mostly finished work.
    pub completed_project_tasks: u32,
    /// Notes pages of [`Self::large_page_blocks`] blocks each.
    pub large_pages: u32,
    pub large_page_blocks: u32,
    /// Notes databases of [`Self::database_rows`] rows each.
    pub databases: u32,
    pub database_rows: u32,
    /// Messages in the large Chat channel, with reply threads, reactions, and mentions.
    pub large_channel_messages: u32,
}

impl AddOnFixtures {
    /// The sizes `y1` and `y4` share.
    pub(crate) const FULL: Self = Self {
        large_project_tasks: 5_000,
        completed_project_tasks: 16_000,
        large_pages: 3,
        large_page_blocks: 5_000,
        databases: 2,
        database_rows: 2_000,
        large_channel_messages: 500,
    };

    /// Small versions for `tiny`.
    pub(crate) const TINY: Self = Self {
        large_project_tasks: 60,
        completed_project_tasks: 40,
        large_pages: 1,
        large_page_blocks: 50,
        databases: 2,
        database_rows: 5,
        large_channel_messages: 20,
    };
}

/// Names the add-on fixtures carry, so a measurement can find them.
pub(crate) mod names {
    /// The large project's id.
    pub(crate) const LARGE_PROJECT_ID: &str = "seeded-project-large";
    /// The id of the project that holds mostly completed tasks.
    pub(crate) const COMPLETED_PROJECT_ID: &str = "seeded-project-completed";
    /// The prefix of every ordinary project id, followed by its index.
    pub(crate) const PROJECT_ID_PREFIX: &str = "seeded-project-";
    /// The large Chat channel's name, in the large project.
    pub(crate) const LARGE_CHANNEL_NAME: &str = "large-channel";
    /// The device the seeded usage totals and device-local rows belong to, the id that derives
    /// from [`SEEDED_TLS_FINGERPRINT`].
    pub(crate) const SEEDED_DEVICE_ID: &str = "d-0qs6jwv444bdfc0pxhzvhp6evq524gtj";
    /// The certificate fingerprint [`SEEDED_DEVICE_ID`] derives from.
    pub(crate) const SEEDED_TLS_FINGERPRINT: [u8; 32] = [0x6b; 32];
    /// The title of every large Notes page, followed by its one-based number.
    pub(crate) const LARGE_PAGE_TITLE: &str = "Large page";
    /// The title of every large Notes database and its host page, followed by its number.
    pub(crate) const LARGE_DATABASE_TITLE: &str = "Large database";

    /// A fixed UUID-shaped id: `kind` names the object family and `index` the object.
    fn fixed_id(kind: u32, index: u32) -> String {
        format!("5eed{kind:04x}-0000-4000-8000-{index:012x}")
    }

    /// The id of large Notes page `index`, zero-based.
    pub(crate) fn large_page_id(index: u32) -> String {
        fixed_id(1, index)
    }

    /// The id of the page that holds large database `index`.
    pub(crate) fn database_host_page_id(index: u32) -> String {
        fixed_id(2, index)
    }

    /// The id of large database `index`, which is also its block id.
    pub(crate) fn database_id(index: u32) -> String {
        fixed_id(3, index)
    }

    /// The id of the data source of large database `index`.
    pub(crate) fn database_data_source_id(index: u32) -> String {
        fixed_id(4, index)
    }

    /// The id of the default view of large database `index`.
    pub(crate) fn database_view_id(index: u32) -> String {
        fixed_id(5, index)
    }
}

/// What one build wrote: the row count of every table, for assertions and reports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SeedReport {
    pub tables: BTreeMap<String, i64>,
}

impl SeedReport {
    /// Rows in `table`, zero when the table is empty or missing.
    pub(crate) fn rows(&self, table: &str) -> i64 {
        self.tables.get(table).copied().unwrap_or(0)
    }
}

/// Shared state of one build, handed to every domain builder.
pub(crate) struct Seed<'a> {
    pub pool: &'a SqlitePool,
    pub options: SeedOptions,
    pub counts: SeedCounts,
    pub add_ons: AddOnFixtures,
    /// The local person's Chat participant id, which authors every seeded row that names one apart
    /// from the agent's replies.
    pub participant_id: String,
}

impl<'a> Seed<'a> {
    /// The state of a build of `options` into `pool`.
    fn new(pool: &'a SqlitePool, options: SeedOptions) -> Result<Self, String> {
        Ok(Self {
            pool,
            options,
            counts: options.profile.counts(),
            add_ons: options.profile.add_ons(),
            participant_id: person_participant_id(options)?,
        })
    }
}

impl Seed<'_> {
    /// An independent random stream for `domain`.
    pub(crate) fn rng(&self, domain: &str) -> rng::SplitMix64 {
        rng::SplitMix64::fork(self.options.seed, domain)
    }

    /// Midnight UTC at the start of the anchor day.
    pub(crate) fn anchor(&self) -> chrono::DateTime<chrono::Utc> {
        rng::anchor_instant(self.options.anchor)
    }

    /// The first instant of the seeded history.
    pub(crate) fn history_start(&self) -> chrono::DateTime<chrono::Utc> {
        self.anchor() - chrono::Duration::days(i64::from(self.counts.span_days))
    }

    /// A deterministic instant `fraction` of the way through the history, in `0.0..1.0`.
    pub(crate) fn at_fraction(
        &self,
        numerator: u64,
        denominator: u64,
    ) -> chrono::DateTime<chrono::Utc> {
        let span_minutes = i64::from(self.counts.span_days) * 24 * 60;
        let offset = if denominator == 0 {
            0
        } else {
            i64::try_from(u128::from(numerator) * span_minutes as u128 / u128::from(denominator))
                .unwrap_or(0)
        };
        rng::plus_minutes(self.history_start(), offset)
    }
}

/// A private copy of a seeded database, deleted with its folder on drop.
pub(crate) struct SeededDatabase {
    root: PathBuf,
    /// The database file.
    pub path: PathBuf,
    /// For a paired build, the folder holding this device's sync files and keys.
    pub device_dir: Option<PathBuf>,
    pub report: SeedReport,
}

impl Drop for SeededDatabase {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A private copy of the database `options` describes: built fresh for `tiny`, copied from the
/// cache for `y1` and `y4`, which are built first when the cache lacks them.
pub(crate) async fn seeded_database(options: SeedOptions) -> Result<SeededDatabase, String> {
    let root = unique_temp_dir(&format!("seeded-{}", options.cache_prefix()))?;
    let copy = async {
        if options.profile.cached() {
            let entry = cache::cached_entry(options).await?;
            copy_tree(&entry, &root)?;
        } else {
            let device_dir = (options.shape == SeedShape::Paired).then(|| root.join(DEVICE_DIR));
            build_seeded_database(&root.join(DATABASE_FILE), device_dir.as_deref(), options)
                .await?;
        }
        let path = root.join(DATABASE_FILE);
        let report = table_counts_at(&path).await?;
        let device_dir = root.join(DEVICE_DIR);
        Ok::<_, String>(SeededDatabase {
            path,
            device_dir: device_dir.is_dir().then_some(device_dir),
            report,
            root: root.clone(),
        })
    };
    match copy.await {
        Ok(database) => Ok(database),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&root);
            Err(error)
        }
    }
}

/// Writes the database `options` describes to `path`, which must not exist yet. A paired build
/// writes its device folder to `device_dir`. Returns the row counts.
pub(crate) async fn build_seeded_database(
    path: &Path,
    device_dir: Option<&Path>,
    options: SeedOptions,
) -> Result<SeedReport, String> {
    if path.exists() {
        return Err(format!("refusing to overwrite {}", path.display()));
    }
    ganbaru_db::test_support::write_migrated_database(path).await?;
    let pool = seeding_pool(path).await?;
    let built = seed_all(&pool, device_dir, options).await;
    let finished = finish_seeding_pool(&pool).await;
    pool.close().await;
    built?;
    finished?;
    table_counts_at(path).await
}

/// Writes a complete standalone vault folder for `options` into `folder`, which must be missing
/// or empty: the marker and the database, nothing else. A release build opens it as a normal
/// vault; the person key and device sync state are not part of a vault, so contact and sync
/// features there start as on a vault restored to a new device.
pub(crate) async fn write_seeded_vault_folder(
    folder: &Path,
    options: SeedOptions,
) -> Result<SeedReport, String> {
    if options.shape != SeedShape::Standalone {
        return Err("a seeded vault folder is standalone: device keys live outside a vault".into());
    }
    refuse_occupied_folder(folder)?;
    std::fs::create_dir_all(folder).map_err(|e| format!("create {}: {e}", folder.display()))?;
    let database = folder.join(DATABASE_FILE);
    let report = if options.profile.cached() {
        let entry = cache::cached_entry(options).await?;
        copy_file(&entry.join(DATABASE_FILE), &database)?;
        table_counts_at(&database).await?
    } else {
        build_seeded_database(&database, None, options).await?
    };
    write_vault_marker(folder, options)?;
    Ok(report)
}

/// Refuses a folder that holds a vault or anything else.
pub(crate) fn refuse_occupied_folder(folder: &Path) -> Result<(), String> {
    if folder
        .join(ganbaru_sync_replica::backup::VAULT_MANIFEST_FILE)
        .exists()
    {
        return Err(format!("{} already holds a vault", folder.display()));
    }
    match std::fs::read_dir(folder) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(format!("{} is not empty", folder.display()));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("inspect {}: {error}", folder.display())),
    }
}

const DATABASE_FILE: &str = "ganbaru.sqlite";
const DEVICE_DIR: &str = "device";

/// Writes the vault marker of a seeded folder, created at the anchor and marked as holding data.
fn write_vault_marker(folder: &Path, options: SeedOptions) -> Result<(), String> {
    use ganbaru_sync_replica::backup::{
        VAULT_APP_MARKER, VAULT_MANIFEST_FILE, VAULT_SCHEMA_VERSION, VaultManifest,
        parse_vault_manifest,
    };
    let manifest = VaultManifest {
        app: VAULT_APP_MARKER.to_string(),
        schema_version: VAULT_SCHEMA_VERSION,
        vault_id: SEEDED_VAULT_ID.to_string(),
        display_name: format!("Seeded {}", options.profile.name()),
        created_at: rng::stamp(rng::anchor_instant(options.anchor)),
        has_data: true,
    };
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    parse_vault_manifest(json.as_bytes())?;
    std::fs::write(folder.join(VAULT_MANIFEST_FILE), json)
        .map_err(|e| format!("write seeded vault marker: {e}"))
}

/// Opens the seeding connection: one connection, memory journal, no syncs, foreign keys on.
/// Only the builder ever opens a file this way, before any vault pool sees it.
async fn seeding_pool(path: &Path) -> Result<SqlitePool, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Memory)
        .synchronous(SqliteSynchronous::Off)
        .pragma("cache_size", "-262144")
        .pragma("temp_store", "MEMORY");
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|e| format!("open seeding connection: {e}"))
}

/// Leaves the file in the rollback journal mode a fresh vault file has, so the vault pool
/// switches it to WAL on open.
async fn finish_seeding_pool(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query("PRAGMA journal_mode = DELETE")
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("restore journal mode: {e}"))
}

/// Runs every domain builder in order, then the shared finishing steps, then the paired history when
/// `device_dir` names its folder.
async fn seed_all(
    pool: &SqlitePool,
    device_dir: Option<&Path>,
    options: SeedOptions,
) -> Result<(), String> {
    let seed = Seed::new(pool, options)?;
    let mut timer = PhaseTimer::new(options);
    seed_previous_version(&seed, &mut timer).await?;
    chat_readers::seed(&seed).await?;
    timer.lap("chat readers");
    normalize_capture_stamps(pool, options).await?;
    timer.lap("capture stamps");
    if let Some(device_dir) = device_dir {
        sync_history::seed(&seed, device_dir).await?;
        timer.lap("sync history");
    }
    Ok(())
}

/// Writes the rows a build of [`PREVIOUS_SEEDER_VERSION`] holds, apart from its capture stamps. A
/// change here makes cached vaults of that version differ from fresh builds, so it needs a new
/// seeder version with no previous one.
async fn seed_previous_version(seed: &Seed<'_>, timer: &mut PhaseTimer) -> Result<(), String> {
    seed_identity(seed).await?;
    quick_notes::seed(seed).await?;
    timer.lap("quick notes");
    projects::seed(seed).await?;
    timer.lap("projects");
    calendar::seed(seed).await?;
    timer.lap("calendar");
    focus::seed(seed).await?;
    timer.lap("focus");
    distractions::seed(seed).await?;
    timer.lap("distractions");
    notes::seed(seed).await?;
    timer.lap("notes");
    chat::seed(seed).await?;
    timer.lap("chat");
    if seed.options.dense_music() {
        ganbaru_music_library::fixtures::seed_dense_music_fixture(seed.pool)
            .await
            .map_err(|e| format!("seed dense Music fixture: {e}"))?;
    }
    restamp_build_time_rows(seed).await?;
    timer.lap("music");
    receipts::seed(seed).await?;
    timer.lap("receipts");
    Ok(())
}

/// Reports how long each builder of a cached profile, and each step of a paired history, took on
/// standard error, so a slow build shows where its time goes. Silent for a standalone `tiny`.
struct PhaseTimer {
    options: SeedOptions,
    lap_started: std::time::Instant,
}

impl PhaseTimer {
    fn new(options: SeedOptions) -> Self {
        Self {
            options,
            lap_started: std::time::Instant::now(),
        }
    }

    fn lap(&mut self, phase: &str) {
        if self.options.profile.cached() || self.options.shape == SeedShape::Paired {
            eprintln!(
                "seeding {} {}: {phase} {:.1} s",
                self.options.profile.name(),
                self.options.shape.name(),
                self.lap_started.elapsed().as_secs_f64()
            );
        }
        self.lap_started = std::time::Instant::now();
    }
}

/// Most often a [`Progress`] prints.
const PROGRESS_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// Reports on standard error how far a long phase is and how long the rest takes at its average
/// rate so far, at most once per [`PROGRESS_INTERVAL`].
struct Progress {
    options: SeedOptions,
    phase: &'static str,
    total: u64,
    done: u64,
    started: std::time::Instant,
    printed: std::time::Instant,
}

impl Progress {
    /// Progress of `phase`, a noun phrase for what it counts, over `total` steps.
    fn new(options: SeedOptions, phase: &'static str, total: u64) -> Self {
        let now = std::time::Instant::now();
        Self {
            options,
            phase,
            total,
            done: 0,
            started: now,
            printed: now,
        }
    }

    /// Counts one finished step.
    fn step(&mut self) {
        self.reach(self.done + 1);
    }

    /// Sets the finished steps.
    fn reach(&mut self, done: u64) {
        self.done = done;
        if self.printed.elapsed() < PROGRESS_INTERVAL {
            return;
        }
        self.printed = std::time::Instant::now();
        eprintln!(
            "seeding {} {}: {}",
            self.options.profile.name(),
            self.options.shape.name(),
            progress_text(self.phase, done, self.total, self.started.elapsed())
        );
    }
}

/// `phase` at `done` of `total` steps after `elapsed`, with the time the rest takes at the
/// average rate so far.
fn progress_text(phase: &str, done: u64, total: u64, elapsed: std::time::Duration) -> String {
    let elapsed = elapsed.as_secs_f64();
    let left = match done {
        0 => "unknown time left".to_string(),
        _ => format!(
            "about {:.0} s left",
            elapsed * total.saturating_sub(done) as f64 / done as f64
        ),
    };
    format!("{phase} {done} of {total}, {elapsed:.0} s so far, {left}")
}

/// The local person every seeded row is authored by, whose key pair derives from the seed so a
/// paired build can sign its charter.
pub(crate) fn person_key(options: SeedOptions) -> Result<ganbaru_contacts::PersonKeyPair, String> {
    let mut rng = rng::SplitMix64::fork(options.seed, "person");
    let mut bytes = [0_u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&rng.next_u64().to_le_bytes());
    }
    ganbaru_contacts::PersonKeyPair::from_seed(&bytes)
        .map_err(|e| format!("derive the seeded person key: {e}"))
}

/// The Chat participant id of the person [`person_key`] derives.
fn person_participant_id(options: SeedOptions) -> Result<String, String> {
    let key = person_key(options)?.public_key().to_text();
    ganbaru_sync_contracts::chat_agents::person_participant_key(&key)
        .ok_or_else(|| "the seeded person key has no participant id".to_string())
}

/// The local person's identity row, its Chat participant, and its contact card, created at the
/// history start.
async fn seed_identity(seed: &Seed<'_>) -> Result<(), String> {
    let at = rng::stamp(seed.history_start());
    let key = person_key(seed.options)?.public_key().to_text();
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at) VALUES (1, ?, ?)",
    )
    .bind(&key)
    .bind(&at)
    .execute(seed.pool)
    .await
    .map_err(|e| format!("seed person identity: {e}"))?;
    sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, avatar_schema_version, avatar_data, revision,
             archived_at, created_at, updated_at)
         VALUES (?, 'local_user', 'You', 1, '{\"kind\":\"initials\"}', 1, NULL, ?, ?)",
    )
    .bind(&seed.participant_id)
    .bind(&at)
    .bind(&at)
    .execute(seed.pool)
    .await
    .map_err(|e| format!("seed local participant: {e}"))?;
    let nonce = ganbaru_contacts::encode_nonce(&[7; ganbaru_contacts::CARD_NONCE_BYTES]);
    sqlx::query(
        "INSERT INTO contact_card (key, card_nonce, card_revision, updated_at)
         VALUES ('card', ?, 1, ?)",
    )
    .bind(nonce)
    .bind(rng::stamp(seed.history_start()))
    .execute(seed.pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed contact card: {e}"))
}

/// Gives the rows stamped with the wall clock outside the builders' control the history start:
/// the project, group, placement, and Calendar events the dense Music fixture adds for its
/// assignments, and the default calendar and Chat agent settings the migrations insert.
async fn restamp_build_time_rows(seed: &Seed<'_>) -> Result<(), String> {
    let at = rng::stamp(seed.history_start());
    restamp(
        seed.pool,
        &at,
        &[
            "UPDATE project_groups SET created_at = ?1, updated_at = ?1
             WHERE id LIKE 'benchmark-music-%'",
            "UPDATE projects SET created_at = ?1, updated_at = ?1 WHERE id LIKE 'benchmark-music-%'",
            "UPDATE collaboration_placements SET created_at = ?1, updated_at = ?1
             WHERE id LIKE 'benchmark-music-%'",
            "UPDATE calendar_events SET created_at = ?1, updated_at = ?1
             WHERE id LIKE 'benchmark-music-%'",
        ],
    )
    .await?;
    restamp_migration_rows(seed.pool, &at).await
}

/// Gives the rows the migrations insert with the wall clock, the default calendar and the Chat
/// agent settings, the stamp `at`.
pub(crate) async fn restamp_migration_rows(pool: &SqlitePool, at: &str) -> Result<(), String> {
    restamp(
        pool,
        at,
        &[
            "UPDATE calendars SET created_at = ?1, updated_at = ?1 WHERE id = 'local'",
            "UPDATE chat_agent_app_settings SET updated_at = ?1 WHERE id = 'vault'",
        ],
    )
    .await
}

/// Runs each of `statements` with `at` bound to `?1`, in one transaction marked as an apply.
async fn restamp(pool: &SqlitePool, at: &str, statements: &[&'static str]) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    set_applying(&mut tx, true).await?;
    for statement in statements {
        sqlx::query(*statement)
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("restamp build-time rows: {e}"))?;
    }
    set_applying(&mut tx, false).await?;
    tx.commit().await.map_err(|e| e.to_string())
}

/// Rewrites the wall-clock stamps the capture triggers wrote to the anchor time, so the pending
/// captures are reproducible. Sealing orders equal stamps by their table and row key.
async fn normalize_capture_stamps(pool: &SqlitePool, options: SeedOptions) -> Result<(), String> {
    sqlx::query("UPDATE sync_capture SET captured_at_ms = ?1 WHERE captured_at_ms <> ?1")
        .bind(rng::millis(rng::anchor_instant(options.anchor)))
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("normalize capture stamps: {e}"))
}

/// Marks `tx` as a sync apply, or ends the mark, so a builder can restamp the creation times
/// of rows a domain write stamped with the wall clock. The immutability triggers allow that
/// only during an apply. The capture triggers stand aside too, which loses nothing: every
/// restamped row was inserted in this build, so its pending capture already covers every
/// column.
pub(crate) async fn set_applying(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    applying: bool,
) -> Result<(), String> {
    sqlx::query("UPDATE sync_apply_state SET applying = ? WHERE singleton = 1")
        .bind(i64::from(applying))
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| format!("mark seeding restamp: {e}"))
}

/// Row counts of every table in the database at `path`, read through a read-only connection.
async fn table_counts_at(path: &Path) -> Result<SeedReport, String> {
    let options = SqliteConnectOptions::new().filename(path).read_only(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|e| format!("open seeded database for counts: {e}"))?;
    let report = table_counts(&pool).await;
    pool.close().await;
    report
}

/// Row counts of every ordinary table in `pool`.
pub(crate) async fn table_counts(pool: &SqlitePool) -> Result<SeedReport, String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_schema
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND sql NOT LIKE 'CREATE VIRTUAL%'
         ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("list seeded tables: {e}"))?;
    let mut report = SeedReport::default();
    for table in tables {
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM \"{table}\""
        )))
        .fetch_one(pool)
        .await
        .map_err(|e| format!("count {table}: {e}"))?;
        report.tables.insert(table, count);
    }
    Ok(report)
}

/// Copies the standalone database at `rows` into `folder` and turns it into a paired build there,
/// next to its device folder.
async fn pair_seeded_database(
    rows: &Path,
    folder: &Path,
    options: SeedOptions,
) -> Result<(), String> {
    let database = folder.join(DATABASE_FILE);
    copy_file(rows, &database)?;
    let pool = seeding_pool(&database).await?;
    let paired =
        async { sync_history::seed(&Seed::new(&pool, options)?, &folder.join(DEVICE_DIR)).await }
            .await;
    let finished = finish_seeding_pool(&pool).await;
    pool.close().await;
    paired?;
    finished
}

fn unique_temp_dir(label: &str) -> Result<PathBuf, String> {
    unique_temp_dir_in(&std::env::temp_dir(), label)
}

/// Creates a new folder named after `label`, the process, and a per-process counter.
fn unique_temp_dir_in(parent: &Path, label: &str) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("{label}-{}-{index}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("create {}: {error}", path.display())),
        }
    }
}

/// Copies the files of `from`, recursively, into the existing folder `to`.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(from).map_err(|e| format!("read {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read {}: {e}", from.display()))?;
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|e| format!("inspect entry: {e}"))?;
        if kind.is_dir() {
            std::fs::create_dir(&target)
                .map_err(|e| format!("create {}: {e}", target.display()))?;
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            copy_file(&entry.path(), &target)?;
        }
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("refusing to overwrite {}", to.display()));
    }
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("copy {} to {}: {e}", from.display(), to.display()))
}
