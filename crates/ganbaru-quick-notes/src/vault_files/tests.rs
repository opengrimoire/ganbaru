use super::*;

/// A one pixel PNG.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f,
    0x0f, 0x00, 0x02, 0x87, 0x01, 0x80, 0xeb, 0x47, 0xba, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn temporary_folder(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_nanos();
    let folder =
        std::env::temp_dir().join(format!("ganbaru-{name}-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(folder.join("vault")).expect("create the folder");
    folder
}

/// The file reference the frontend sends back for an imported image.
fn image_file(image: &QuickNoteImage) -> QuickNoteImageFile {
    serde_json::from_value(serde_json::to_value(image).expect("encode the image"))
        .expect("decode the file reference")
}

#[tokio::test]
async fn an_imported_image_reads_back_and_copies_out() {
    let folder = temporary_folder("quick-notes-image");
    let vault_root = folder.join("vault");
    let runtime = Handle::current();
    let image = store_image(&runtime, vault_root.clone(), PIXEL.to_vec())
        .await
        .expect("import");
    let file = image_file(&image);

    assert_eq!(
        read_image(&runtime, vault_root.clone(), file.clone())
            .await
            .unwrap(),
        PIXEL
    );

    let copy = folder.join("copy.png");
    save_image_copy(&runtime, vault_root, file, copy.clone())
        .await
        .expect("copy");
    assert_eq!(std::fs::read(copy).unwrap(), PIXEL);
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn picked_files_report_what_was_refused_and_skipped() {
    let folder = temporary_folder("quick-notes-pick");
    let vault_root = folder.join("vault");
    let image = folder.join("image.png");
    std::fs::write(&image, PIXEL).unwrap();
    let text = folder.join("text.png");
    std::fs::write(&text, "not an image").unwrap();

    let pick = import_image_files(
        &Handle::current(),
        || Ok(vault_root),
        vec![text, image.clone(), image],
        2,
    )
    .await
    .expect("import the files");

    assert_eq!(pick.images.len(), 1);
    assert_eq!(pick.rejected.len(), 1);
    assert_eq!(pick.rejected[0].file_name, "text.png");
    assert_eq!(pick.skipped, 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn an_empty_pick_never_asks_for_the_vault() {
    let pick = import_image_files(
        &Handle::current(),
        || -> Result<PathBuf, String> { panic!("no file needs the vault") },
        Vec::new(),
        4,
    )
    .await
    .expect("an empty pick");

    assert!(pick.images.is_empty());
    assert_eq!(pick.skipped, 0);
}
