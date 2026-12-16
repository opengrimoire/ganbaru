//! The sweep keeps asset files that only a `Local` row names, and files a row names once it
//! commits while the sweep lists the directories.

use super::{
    AssetSweep, InFlightAssets, aged_candidates, collect_unreferenced_assets, read_released,
    remove_candidates, unnamed_files,
};
use crate::backup::ArchiveGate;
use ganbaru_sync::assets::{AssetClass, LocalAssetColumn, LocalDigest};
use ganbaru_sync::manifest::{DeviceTable, DomainManifest, Manifest, TableIdRange};
use ganbaru_sync::{Adapters, Engine, Hooks};
use sha2::{Digest as _, Sha256};
use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime};

const GRACE: Duration = Duration::from_secs(60 * 60);

static PINS_CLASS: AssetClass = AssetClass {
    name: "test/pins",
    max_bytes: 1024,
};

/// A domain whose only reference to its class is a `Local` table, as a device-only cover or
/// icon choice is.
static PINS_DOMAIN: DomainManifest = DomainManifest {
    name: "pins",
    table_ids: TableIdRange { first: 1, last: 16 },
    tables: &[],
    derived: &[],
    local: &[DeviceTable {
        name: "pins",
        seed: None,
        triggers: &[],
        assets: &[LocalAssetColumn {
            column: "asset_id",
            json_path: None,
            digest: LocalDigest::AssetId {
                classes: &[PINS_CLASS.name],
            },
        }],
    }],
    engine: &[],
    unconverted: &[],
    assets: &[PINS_CLASS],
};

static PINS_DOMAINS: [&DomainManifest; 1] = [&PINS_DOMAIN];

static PINS_MANIFEST: LazyLock<Manifest> =
    LazyLock::new(|| Manifest::from_domains(1, &PINS_DOMAINS));

/// A vault root under the system temporary directory, removed on drop.
struct Root(PathBuf);

impl Root {
    /// A root of its own for the test named `label`, since tests of one process run at once.
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru-sync-local-assets-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create vault root");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(future)
}

async fn sweep(engine: &Engine, pool: &SqlitePool, root: &Path) -> Result<usize, String> {
    collect_unreferenced_assets(
        &ArchiveGate::default(),
        AssetSweep {
            engine,
            pool,
            vault_root: root,
            in_flight: &Arc::new(InFlightAssets::default()),
            grace: GRACE,
            now: SystemTime::now(),
        },
        |_| Some(()),
    )
    .await
}

/// A vault of the pins domain holding one asset file older than the grace that no row names.
struct Vault {
    root: Root,
    engine: Engine,
    pool: SqlitePool,
    digest: String,
    file: PathBuf,
}

impl Vault {
    async fn new(label: &str) -> Self {
        let root = Root::new(label);
        let engine = Engine::with(&PINS_MANIFEST, Adapters::default(), Hooks::default())
            .expect("pins manifest");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("pool");
        sqlx::raw_sql(
            "CREATE TABLE pins (id TEXT PRIMARY KEY, asset_id TEXT);
             CREATE TABLE sync_late_changes (table_id INTEGER, groups BLOB, resolution TEXT);
             CREATE TABLE sync_displaced_versions (table_id INTEGER, group_id INTEGER, value BLOB);",
        )
        .execute(&pool)
        .await
        .expect("schema");
        let digest: String = Sha256::digest(b"pinned")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let directory = PINS_CLASS.directory(root.path());
        std::fs::create_dir_all(&directory).expect("class directory");
        let file = directory.join(format!("{digest}.png"));
        std::fs::write(&file, b"pinned").expect("write asset");
        std::fs::File::open(&file)
            .and_then(|handle| handle.set_modified(SystemTime::now() - GRACE * 2))
            .expect("age asset");
        Self {
            root,
            engine,
            pool,
            digest,
            file,
        }
    }

    async fn pin(&self) {
        sqlx::query("INSERT INTO pins (id, asset_id) VALUES ('pin', ?)")
            .bind(format!("{}:{}", PINS_CLASS.name, self.digest))
            .execute(&self.pool)
            .await
            .expect("pin");
    }

    fn sweep<'a>(&'a self, in_flight: &'a Arc<InFlightAssets>) -> AssetSweep<'a> {
        AssetSweep {
            engine: &self.engine,
            pool: &self.pool,
            vault_root: self.root.path(),
            in_flight,
            grace: GRACE,
            now: SystemTime::now(),
        }
    }
}

#[test]
fn a_row_that_commits_while_the_sweep_lists_keeps_its_file() {
    block_on(async {
        let vault = Vault::new("listing").await;
        let in_flight = Arc::new(InFlightAssets::default());
        let sweep = vault.sweep(&in_flight);
        let candidates =
            aged_candidates(vault.root.path(), &[&PINS_CLASS], GRACE, sweep.now).unwrap();
        assert_eq!(candidates.len(), 1, "the aged file is a candidate");
        let listed = BTreeSet::from([(PINS_CLASS.name, vault.digest.clone())]);
        let before = unnamed_files(sweep, listed.clone()).await.unwrap();
        assert_eq!(before, listed);

        vault.pin().await;
        let after = unnamed_files(sweep, listed).await.unwrap();

        assert_eq!(
            remove_candidates(candidates.clone(), &after, &in_flight, GRACE),
            Ok(0)
        );
        assert!(
            vault.file.exists(),
            "a read after the commit keeps the file"
        );
        assert_eq!(
            remove_candidates(candidates, &before, &in_flight, GRACE),
            Ok(1),
            "a file no row names goes"
        );
    });
}

#[test]
fn a_sweep_without_an_aged_file_does_not_read_the_vault() {
    block_on(async {
        let vault = Vault::new("young").await;
        std::fs::File::open(&vault.file)
            .and_then(|handle| handle.set_modified(SystemTime::now()))
            .expect("renew asset");
        vault.pool.close().await;
        assert_eq!(
            sweep(&vault.engine, &vault.pool, vault.root.path()).await,
            Ok(0),
            "a closed pool serves no read"
        );
        assert!(vault.file.exists());
    });
}

#[test]
fn a_write_between_batches_voids_the_read_and_an_error_removes_nothing() {
    block_on(async {
        let vault = Vault::new("between").await;
        let in_flight = Arc::new(InFlightAssets::default());
        let sweep = vault.sweep(&in_flight);
        let listed = BTreeSet::from([(PINS_CLASS.name, vault.digest.clone())]);
        // The released read waits for the connection before its first batch and between
        // batches, so a write queued behind its first wait lands between two batches.
        let held = vault.pool.acquire().await.unwrap();
        let (read, ()) = tokio::join!(biased; read_released(sweep, listed), async {
            let pin = vault.pin();
            tokio::join!(biased; pin, async { drop(held) });
        });
        assert_eq!(read, Ok(None));
        assert_eq!(
            collect_unreferenced_assets(&ArchiveGate::default(), sweep, |_| Some(())).await,
            Ok(0)
        );
        sqlx::raw_sql("DELETE FROM pins; DROP TABLE sync_displaced_versions;")
            .execute(&vault.pool)
            .await
            .unwrap();
        assert!(
            collect_unreferenced_assets(&ArchiveGate::default(), sweep, |_| Some(()))
                .await
                .is_err()
        );
        assert!(vault.file.exists(), "a batch that fails removes nothing");
    });
}

#[test]
fn a_file_only_a_local_row_names_stays_until_the_row_goes() {
    block_on(async {
        let vault = Vault::new("local-row").await;
        let (engine, pool, root, file) = (&vault.engine, &vault.pool, &vault.root, &vault.file);
        vault.pin().await;

        assert_eq!(sweep(engine, pool, root.path()).await, Ok(0));
        assert!(file.exists(), "a file a Local row names stays");

        sqlx::query("DELETE FROM pins")
            .execute(pool)
            .await
            .expect("unpin");
        assert_eq!(sweep(engine, pool, root.path()).await, Ok(1));
        assert!(!file.exists(), "the file goes once no row names it");
    });
}
