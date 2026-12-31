//! Quick note files hold the vault they are stored in, and a vault being replaced takes none.

use std::path::PathBuf;

use base64::{Engine as _, engine::general_purpose};
use ganbaru_quick_notes::vault_files::store_image;
use tokio::runtime::Handle;

use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::test_support::{activate_test_vault, unique_path};
use ganbaru_vault::write_fence::VaultWriteFence;

/// A one pixel PNG.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn vault() -> (PathBuf, VaultAccess) {
    let config_dir = unique_path("quick-notes-files");
    activate_test_vault(&config_dir, &config_dir.join("vault"), "vault", "device")
        .expect("activate the vault");
    let access = VaultAccess::new(
        &config_dir,
        DatabaseState::default(),
        VaultWriteFence::default(),
        Handle::current(),
    );
    (config_dir, access)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replacement_waits_for_an_image_whose_vault_is_already_held() {
    let (config_dir, vault) = vault();
    let vault_root = vault.writable_vault_path().unwrap();
    let fence = vault.write_fence().clone();
    let replacement = tokio::task::spawn_blocking(move || fence.fence_managed_writes().map(drop));
    while vault.writable_vault_path().is_ok() {
        tokio::task::yield_now().await;
    }

    let pixel = general_purpose::STANDARD
        .decode(PIXEL)
        .expect("decode the pixel");
    store_image(vault.runtime(), vault_root, pixel)
        .await
        .expect("store the image");

    replacement.await.unwrap().expect("replace the vault");
    std::fs::remove_dir_all(config_dir).unwrap();
}

#[tokio::test]
async fn a_vault_being_replaced_takes_no_files() {
    let (config_dir, vault) = vault();
    let fence = vault.write_fence().fence_managed_writes().unwrap();

    assert!(vault.writable_vault_path().is_err());

    drop(fence);
    std::fs::remove_dir_all(config_dir).unwrap();
}
