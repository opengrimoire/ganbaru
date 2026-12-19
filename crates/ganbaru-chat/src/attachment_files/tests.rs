use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nattachment";

struct TestVault(PathBuf);

impl TestVault {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("test clock should be valid")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ganbaru-chat-attachment-files-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("test vault should be created");
        Self(fs::canonicalize(path).expect("test vault should canonicalize"))
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn exists(&self, relative: &str) -> bool {
        self.0.join(relative).exists()
    }

    fn files(&self) -> Vec<String> {
        let directory = self.0.join(ATTACHMENT_DIRECTORY);
        let mut names: Vec<String> = fs::read_dir(directory)
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

impl Drop for TestVault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn file_names_follow_the_sync_asset_naming() {
    let sha = digest(PNG);
    assert_eq!(
        relative_path(&sha, "image/png"),
        format!("assets/chat/attachments/{sha}.png")
    );
    assert_eq!(extension("image/jpeg"), "jpg");
    assert_eq!(extension("text/plain"), "txt");
    assert_eq!(extension("application/x-unknown"), "bin");
    assert!(is_sha256_hex(&sha));
    assert!(!is_sha256_hex(&sha.to_uppercase()));
    assert!(!is_sha256_hex(&sha[1..]));
}

#[test]
fn resolve_refuses_paths_outside_the_attachment_directory() {
    let vault = TestVault::new();
    for path in [
        "assets/chat/browser-artifacts/a.png",
        "assets/chat/attachments/../profile/a.png",
        "/assets/chat/attachments/a.png",
        "assets/chat/attachments",
    ] {
        assert!(resolve(&vault.0, path).is_err(), "{path} should be refused");
    }
    assert!(resolve(&vault.0, "assets/chat/attachments/a.png").is_ok());
}

#[test]
fn store_writes_one_digest_named_file_and_keeps_a_matching_one() {
    let vault = TestVault::new();
    let sha = digest(PNG);
    let first = store(&vault.0, &sha, "image/png", PNG).unwrap();
    assert_eq!(first, relative_path(&sha, "image/png"));
    let second = store(&vault.0, &sha, "image/png", PNG).unwrap();
    assert_eq!(second, first);
    assert_eq!(vault.files(), vec![format!("{sha}.png")]);
    assert_eq!(fs::read(vault.0.join(&first)).unwrap(), PNG);
}

#[test]
fn store_replaces_a_damaged_file_and_refuses_a_wrong_digest() {
    let vault = TestVault::new();
    let sha = digest(PNG);
    let relative = relative_path(&sha, "image/png");
    vault.write(&relative, b"damaged");
    store(&vault.0, &sha, "image/png", PNG).unwrap();
    assert_eq!(fs::read(vault.0.join(&relative)).unwrap(), PNG);

    let error = store(&vault.0, &digest(b"other"), "image/png", PNG).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn store_writes_nothing_for_empty_bytes() {
    let vault = TestVault::new();
    let sha = digest(b"");
    let relative = store(&vault.0, &sha, "text/plain", b"").unwrap();
    assert_eq!(relative, relative_path(&sha, "text/plain"));
    assert!(!vault.exists(&relative));
}

#[test]
fn received_files_must_carry_the_signature_of_their_content_type() {
    let vault = TestVault::new();
    vault.write("staged/image", PNG);
    vault.write("staged/text", b"note");
    vault.write("staged/binary", b"no\0text");
    let staged = |name: &str| vault.0.join("staged").join(name);

    assert_eq!(check_received_file("image/png", &staged("image")), Ok(()));
    assert!(check_received_file("image/gif", &staged("image")).is_err());
    assert_eq!(check_received_file("text/plain", &staged("text")), Ok(()));
    assert!(check_received_file("text/plain", &staged("binary")).is_err());
    assert!(check_received_file("application/pdf", &staged("text")).is_err());
    assert!(check_received_file("image/png", &staged("missing")).is_err());
}

#[test]
fn every_attachment_type_has_an_extension_and_a_signature_kind() {
    for content_type in IMAGE_CONTENT_TYPES.iter().chain([&TEXT_CONTENT_TYPE]) {
        assert_ne!(extension(content_type), UNKNOWN_EXTENSION);
        assert_ne!(signature_kind(content_type), "unknown");
    }
    assert_eq!(ATTACHMENT_EXTENSIONS.len(), IMAGE_CONTENT_TYPES.len() + 1);
    assert!(content_type_matches(
        "image/jpeg",
        &[0xff, 0xd8, 0xff, 0xe0]
    ));
    assert!(content_type_matches("image/webp", b"RIFF\0\0\0\0WEBPVP8 "));
    assert!(!content_type_matches("image/webp", b"RIFF\0\0\0\0WAVE"));
}
