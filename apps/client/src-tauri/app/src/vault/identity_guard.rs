//! Decides at startup whether a lost sync network identity may be replaced. The identity belongs to
//! the installation, so every vault this installation knows has to release it.

use super::{database_path, manifest_path, read_app_state_in, read_vault_manifest};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::Engine;
use ganbaru_sync_network::pairing::IdentityReplacementGuard;
use ganbaru_sync_replica::service::SYNC_DIRECTORY;
use ganbaru_sync_replica::service::identity::{keeps_writers, release_identity};
use ganbaru_sync_replica::writer::SyncFiles;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

/// Guard that asks every vault recorded in the app config directory `config_dir`.
pub(crate) fn identity_replacement_guard(config_dir: &Path) -> IdentityReplacementGuard {
    let config_dir = config_dir.to_path_buf();
    Arc::new(move |_| {
        let config_dir = config_dir.clone();
        // The load may run inside an async runtime, which cannot block on another one.
        std::thread::Builder::new()
            .name("identity-guard".to_string())
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("start the vault check: {error}"))?
                    .block_on(every_vault_releases(&config_dir))
            })
            .map_err(|error| format!("start the vault check: {error}"))?
            .join()
            .map_err(|_| "the vault check failed".to_string())?
    })
}

/// Asks each vault this installation opened. A vault that cannot be read keeps the identity, and
/// so does one that is gone while this installation still keeps a writer of it.
async fn every_vault_releases(config_dir: &Path) -> Result<(), String> {
    let state = read_app_state_in(config_dir)?;
    let directory = config_dir.join(SYNC_DIRECTORY);
    let mut checked = BTreeSet::new();
    if let Some(active) = &state.active_vault_path {
        checked.insert(vault_releases(Path::new(active), &directory).await?);
    }
    for path in &state.recent_vault_paths {
        let path = Path::new(path);
        // A folder that is gone counts only through the writers kept for it, checked below.
        if state.active_vault_path.as_deref().map(Path::new) == Some(path)
            || !path_exists(&manifest_path(path))?
        {
            continue;
        }
        checked.insert(vault_releases(path, &directory).await?);
    }
    for vault_id in stored_vaults(&directory)? {
        if !checked.contains(&vault_id)
            && keeps_writers(&SyncFiles::new(directory.clone(), &vault_id)?)?
        {
            return Err(format!(
                "vault {vault_id} takes part in sync and was not found"
            ));
        }
    }
    Ok(())
}

/// Asks the vault at `path`, whose sync files are under `directory`, and returns its id.
async fn vault_releases(path: &Path, directory: &Path) -> Result<String, String> {
    let vault_id = read_vault_manifest(path)?.vault_id;
    let files = SyncFiles::new(directory.to_path_buf(), &vault_id)?;
    let database = database_path(path);
    if !path_exists(&database)? {
        return if keeps_writers(&files)? {
            Err(format!("the database of vault {vault_id} is missing"))
        } else {
            Ok(vault_id)
        };
    }
    let registry = DatabasePoolRegistry::default();
    let released = database_releases(&registry, &database, &files).await;
    registry.close_all().await?;
    released
        .map(|()| vault_id.clone())
        .map_err(|reason| format!("vault {vault_id}: {reason}"))
}

async fn database_releases(
    registry: &DatabasePoolRegistry,
    database: &Path,
    files: &SyncFiles,
) -> Result<(), String> {
    let pool = registry.connect_path_read_only(database).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open the vault database: {error}"))?;
    release_identity(&Engine::vault(), &mut conn, files).await
}

fn path_exists(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|error| format!("look for {}: {error}", path.display()))
}

/// Ids of the vaults with a folder of sync files under `directory`.
fn stored_vaults(directory: &Path) -> Result<Vec<String>, String> {
    let list_error = |error: std::io::Error| format!("list sync files: {error}");
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(list_error(error)),
    };
    let mut vaults = Vec::new();
    for entry in entries {
        let entry = entry.map_err(list_error)?;
        // Key files lie beside the vault folders.
        if entry.file_type().map_err(list_error)?.is_file() {
            continue;
        }
        vaults.push(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "a folder of sync files has an unreadable name".to_string())?,
        );
    }
    Ok(vaults)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::process_managers::ProcessManagers;
    use crate::vault::test_support::TestDirectory;
    use ganbaru_sync_contracts::SpaceId;
    use ganbaru_sync_network::key_wrap::{TestKeyWrapper, network_key_alias};
    use std::path::PathBuf;

    const VAULT_ID: &str = "vault-1";

    fn release(config_dir: &Path) -> Result<(), String> {
        identity_replacement_guard(config_dir)("d-any")
    }

    async fn vault(config_dir: &Path) -> PathBuf {
        let path = config_dir.join("vault");
        let database =
            crate::vault::test_support::activate_test_vault(config_dir, &path, VAULT_ID, "d-any")
                .expect("vault");
        let registry = DatabasePoolRegistry::default();
        registry
            .connect_path(&database)
            .await
            .expect("create database");
        registry.close_all().await.expect("close database");
        path
    }

    async fn insert_space(config_dir: &Path, kind: &str) {
        let registry = DatabasePoolRegistry::default();
        let pool = registry
            .connect_path(config_dir.join("vault").join(super::super::APP_SQLITE_FILE))
            .await
            .expect("open vault");
        let parent = (kind == "shared").then(|| vec![9_u8; 16]);
        sqlx::query(
            "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms, charter) \
             VALUES (?, ?, ?, ?, 1, x'01')",
        )
        .bind(if kind == "shared" {
            vec![8_u8; 16]
        } else {
            SpaceId::personal(VAULT_ID).as_bytes().to_vec()
        })
        .bind(VAULT_ID)
        .bind(kind)
        .bind(parent)
        .execute(&pool)
        .await
        .expect("insert space");
        drop(pool);
        registry.close_all().await.expect("close vault");
    }

    fn writer_record(config_dir: &Path, vault_id: &str) -> PathBuf {
        let files = SyncFiles::new(config_dir.join(SYNC_DIRECTORY), vault_id).expect("files");
        let record = files.space(&SpaceId::personal(vault_id)).record_path();
        std::fs::create_dir_all(record.parent().expect("record folder")).expect("create folder");
        std::fs::write(&record, b"{}").expect("write record");
        record
    }

    #[test]
    fn a_device_without_vaults_may_replace_its_identity() {
        let config = TestDirectory::new("identity-guard-none");
        release(config.path()).expect("nothing to lose");
    }

    #[tokio::test]
    async fn a_vault_that_never_synced_releases_the_identity() {
        let config = TestDirectory::new("identity-guard-lone");
        vault(config.path()).await;
        release(config.path()).expect("the vault takes part in no space");
    }

    #[tokio::test]
    async fn an_unenrolled_device_with_a_shared_space_keeps_its_id_after_losing_its_key() {
        let config = TestDirectory::new("identity-guard-shared");
        let wrapper = Arc::new(TestKeyWrapper::default());
        let managers = ProcessManagers::with_key_wrapper(wrapper.clone());
        managers.load_pairing(config.path()).expect("load pairing");
        let (device_id, _) = managers.pairing().identity().expect("identity");
        vault(config.path()).await;
        insert_space(config.path(), "shared").await;
        ganbaru_sync_network::key_wrap::KeyWrapper::forget(
            wrapper.as_ref(),
            &network_key_alias(&device_id),
        )
        .expect("lose the sync network key");

        let managers = ProcessManagers::with_key_wrapper(wrapper);
        managers
            .load_pairing(config.path())
            .expect("reload pairing");
        assert_eq!(
            managers.pairing().device_id().expect("device id"),
            device_id
        );
        assert!(managers.pairing().identity_lost().expect("identity state"));
        assert!(managers.pairing().identity().is_err());
    }

    #[tokio::test]
    async fn an_anchor_reached_only_through_a_relay_keeps_its_id() {
        // Nothing about a relay shows in the pairing state; the vault's space alone decides.
        let config = TestDirectory::new("identity-guard-relay");
        vault(config.path()).await;
        insert_space(config.path(), "personal").await;
        release(config.path()).expect_err("the space cannot be told to be lone");
    }

    #[tokio::test]
    async fn an_unreadable_vault_keeps_the_identity() {
        let config = TestDirectory::new("identity-guard-unreadable");
        let path = vault(config.path()).await;
        std::fs::write(database_path(&path), b"not a database").expect("damage database");
        release(config.path()).expect_err("the database is unreadable");
        std::fs::remove_dir_all(&path).expect("remove vault");
        release(config.path()).expect_err("the active vault is gone");
    }

    #[test]
    fn a_missing_vault_with_a_kept_writer_keeps_the_identity() {
        let config = TestDirectory::new("identity-guard-missing");
        let record = writer_record(config.path(), "vault-2");
        release(config.path()).expect_err("the vault may take part in a space");
        std::fs::remove_file(record).expect("remove record");
        release(config.path()).expect("nothing is kept for the vault");
    }
}
