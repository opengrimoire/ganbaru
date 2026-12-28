use super::*;
use crate::vault::test_support::{activate_test_vault, unique_path};

/// A config directory whose active vault is `vault_id`, and a handle on it.
fn active_vault(vault_id: &str) -> (PathBuf, VaultAccess) {
    let config_dir = unique_path("vault-access");
    activate(&config_dir, vault_id);
    let access = access(&config_dir);
    (config_dir, access)
}

fn activate(config_dir: &Path, vault_id: &str) {
    activate_test_vault(config_dir, &config_dir.join(vault_id), vault_id, "device")
        .expect("activate the vault");
}

fn access(config_dir: &Path) -> VaultAccess {
    VaultAccess::new(
        config_dir,
        DatabaseState::default(),
        VaultWriteFence::default(),
        Handle::current(),
    )
}

async fn close(config_dir: &Path, access: &VaultAccess) {
    access.pools.close_all().await.expect("close the pools");
    std::fs::remove_dir_all(config_dir).expect("remove the config directory");
}

async fn database_files(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name = 'main'")
        .fetch_all(pool)
        .await
        .expect("read the open database")
}

#[tokio::test]
async fn a_named_database_is_checked_before_it_opens() {
    let (config_dir, access) = active_vault("vault-a");

    for url in ["", "sqlite:other.sqlite", "sqlite:../ganbaru.sqlite"] {
        assert!(access.authorize(url).is_err(), "{url}");
    }
    // The test process selected the vault, so a benchmark URL is refused.
    assert!(access.authorize("sqlite:benchmark.sqlite").is_err());

    let database = access
        .authorize("sqlite:ganbaru.sqlite")
        .expect("authorize the vault");
    let pool = access.open(database).await.expect("open the vault");
    let files = database_files(&pool).await;
    assert_eq!(files.len(), 1);
    assert!(Path::new(&files[0]).ends_with("vault-a/ganbaru.sqlite"));

    drop(pool);
    close(&config_dir, &access).await;
}

#[tokio::test]
async fn an_app_without_a_vault_opens_nothing() {
    let config_dir = unique_path("vault-access-empty");
    std::fs::create_dir_all(&config_dir).expect("create the config directory");
    let access = access(&config_dir);

    assert!(access.connect().await.is_err());
    assert!(access.vault_id().is_err());
    assert!(access.writable_vault_path().is_err());

    close(&config_dir, &access).await;
}

#[tokio::test]
async fn a_handle_follows_a_vault_change() {
    let (config_dir, access) = active_vault("vault-a");
    let service = access.clone();
    assert_eq!(service.vault_id().unwrap(), "vault-a");
    drop(service.connect().await.expect("open the first vault"));

    access.pools.close_all().await.expect("close the pools");
    activate(&config_dir, "vault-b");

    assert_eq!(service.vault_id().unwrap(), "vault-b");
    let active = service
        .connect_active()
        .await
        .expect("open the second vault");
    let files = database_files(&active.pool).await;
    assert!(Path::new(&files[0]).ends_with("vault-b/ganbaru.sqlite"));

    drop(active);
    close(&config_dir, &access).await;
}

#[tokio::test]
async fn a_raised_fence_refuses_managed_writes_of_every_clone() {
    let (config_dir, access) = active_vault("vault-a");
    let service = access.clone();
    let fence = access
        .write_fence()
        .fence_managed_writes()
        .expect("raise the fence");

    assert!(service.writable_vault_path().is_err());
    assert!(service.vault_path().is_ok());

    drop(fence);
    assert!(service.writable_vault_path().is_ok());
    close(&config_dir, &access).await;
}
