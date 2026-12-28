use super::*;
use crate::db::DatabaseState;
use crate::vault::test_support::{activate_test_vault, unique_path};
use crate::vault::write_fence::VaultWriteFence;
use base64::{Engine as _, engine::general_purpose};

/// A one pixel PNG.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn pixel() -> Vec<u8> {
    general_purpose::STANDARD
        .decode(PIXEL)
        .expect("decode the pixel")
}

/// The file reference the frontend sends back for an imported image.
fn image_file(image: &QuickNoteImage) -> QuickNoteImageFile {
    serde_json::from_value(serde_json::to_value(image).expect("encode the image"))
        .expect("decode the file reference")
}

fn vault() -> (PathBuf, VaultAccess) {
    let config_dir = unique_path("quick-notes-service");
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

#[tokio::test]
async fn an_imported_image_reads_back_and_copies_out() {
    let (config_dir, vault) = vault();
    let image = import_image(&vault, pixel()).await.expect("import");
    let file = image_file(&image);

    assert_eq!(read_image(&vault, file.clone()).await.unwrap(), pixel());

    let copy = config_dir.join("copy.png");
    let vault_root = vault.vault_path().unwrap();
    save_image_copy(vault.runtime(), vault_root, file, copy.clone())
        .await
        .expect("copy");
    assert_eq!(std::fs::read(copy).unwrap(), pixel());
    std::fs::remove_dir_all(config_dir).unwrap();
}

#[tokio::test]
async fn picked_files_report_what_was_refused_and_skipped() {
    let (config_dir, vault) = vault();
    let image = config_dir.join("image.png");
    std::fs::write(&image, pixel()).unwrap();
    let text = config_dir.join("text.png");
    std::fs::write(&text, "not an image").unwrap();

    let pick = import_image_files(&vault, vec![text, image.clone(), image], 2)
        .await
        .expect("import the files");

    assert_eq!(pick.images.len(), 1);
    assert_eq!(pick.rejected.len(), 1);
    assert_eq!(pick.rejected[0].file_name, "text.png");
    assert_eq!(pick.skipped, 1);
    std::fs::remove_dir_all(config_dir).unwrap();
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

    store_image(vault.runtime(), vault_root, pixel())
        .await
        .expect("store the image");

    replacement.await.unwrap().expect("replace the vault");
    std::fs::remove_dir_all(config_dir).unwrap();
}

#[tokio::test]
async fn a_vault_being_replaced_takes_no_files() {
    let (config_dir, vault) = vault();
    let fence = vault.write_fence().fence_managed_writes().unwrap();

    assert!(matches!(
        import_image(&vault, pixel()).await,
        Err(QuickNoteImageError::Failed(_))
    ));
    assert!(matches!(
        import_recording(&vault, vec![0; 16]).await,
        Err(QuickNoteRecordingError::Failed(_))
    ));

    drop(fence);
    std::fs::remove_dir_all(config_dir).unwrap();
}
