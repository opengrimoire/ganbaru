use super::{TestDirectory, acquire, add_note, block_on, context, create_vault};
use crate::backup::{
    ArchiveGate, BackupFileError, BackupSealKeys, DATABASE_FILE, VAULT_MANIFEST_FILE,
    collect_archive_entries, create_backup_archive, create_encrypted_backup,
    create_snapshot_archive, decrypt_backup, is_bundle_layout_entry, is_database_sidecar,
    read_backup_header, seal_archive, sweep_backup_staging, vacuum_database,
    validate_vault_database, write_archive_entries,
};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync_contracts::backup::{BACKUP_CHUNK_BYTES, BackupError};
use ganbaru_sync_contracts::{EncryptionKeyPair, SpaceId, SpaceKey};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::Zeroizing;
use zip::ZipArchive;

/// The device-local lock file a running vault holds.
const VAULT_LOCK_FILE: &str = "vault.lock";

/// Names of the entries of the archive at `path`.
fn archive_names(path: &Path) -> Vec<String> {
    let archive =
        ZipArchive::new(std::fs::File::open(path).expect("open archive")).expect("read archive");
    let mut names: Vec<String> = archive
        .file_names()
        .map(|name| name.expect("archive entry name").into_owned())
        .collect();
    names.sort();
    names
}

/// Extracts the database of the archive at `path` to `destination`.
fn extract_database(path: &Path, destination: &Path) {
    let mut archive =
        ZipArchive::new(std::fs::File::open(path).expect("open archive")).expect("read archive");
    let mut bytes = Vec::new();
    archive
        .by_name(DATABASE_FILE)
        .expect("archived database")
        .read_to_end(&mut bytes)
        .expect("read archived database");
    std::fs::write(destination, bytes).expect("write extracted database");
}

/// Note ids the database at `path` holds.
async fn note_ids(path: &Path) -> Vec<String> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(path).read_only(true))
        .await
        .expect("open extracted database");
    let ids = sqlx::query_scalar("SELECT id FROM quick_notes ORDER BY id")
        .fetch_all(&pool)
        .await
        .expect("read notes");
    pool.close().await;
    ids
}

/// Writes a vault layout around the database at `root`: the marker, a project working
/// document, the vault lock, and folders outside the bundle layout.
fn write_layout(root: &Path) {
    std::fs::create_dir_all(root.join("projects/alpha")).expect("create project");
    std::fs::create_dir_all(root.join("notes")).expect("create foreign notes folder");
    std::fs::create_dir_all(root.join(".git")).expect("create foreign folder");
    std::fs::write(root.join(VAULT_MANIFEST_FILE), b"{}").expect("write marker");
    std::fs::write(root.join("projects/alpha/plan.md"), b"plan").expect("write document");
    std::fs::write(root.join("notes/page.md"), b"note").expect("write foreign note");
    std::fs::write(root.join(".git/HEAD"), b"ref").expect("write foreign file");
    std::fs::write(root.join(VAULT_LOCK_FILE), b"").expect("write lock");
}

#[test]
fn backup_layout_recognizes_database_sidecars_and_bundle_entries() {
    for sidecar in ["-wal", "-shm", "-journal"] {
        assert!(is_database_sidecar(Path::new(&format!(
            "{DATABASE_FILE}{sidecar}"
        ))));
    }
    assert!(!is_database_sidecar(Path::new(DATABASE_FILE)));
    assert!(!is_database_sidecar(Path::new("ganbaru.sqlite.bak")));

    for (entry, directory, expected) in [
        (DATABASE_FILE, false, true),
        (VAULT_MANIFEST_FILE, false, true),
        ("assets", true, true),
        ("assets/profile/a.png", false, true),
        ("projects/one", true, true),
        ("projects/stray.txt", false, false),
        (VAULT_LOCK_FILE, false, false),
        ("config.json", false, false),
        ("ganbaru.sqlite-wal", false, false),
        (".git", true, false),
    ] {
        assert_eq!(
            is_bundle_layout_entry(Path::new(entry), directory),
            expected,
            "{entry}"
        );
    }
}

/// Providers and Git search the ancestors of a project folder that is not a repository root, so
/// a bundle must not place a hidden folder beside the project folders inside `projects`.
#[test]
fn bundle_layout_refuses_configuration_above_project_folders() {
    for (entry, directory) in [
        ("projects/.opencode", true),
        ("projects/.opencode/plugins/marker.ts", false),
        ("projects/.opencode/opencode.json", false),
        ("projects/.grok/config.toml", false),
        ("projects/.cursor/hooks.json", false),
        ("projects/.claude/settings.json", false),
        ("projects/.agents/skills/marker/SKILL.md", false),
        ("projects/.git", true),
        ("projects/.git/config", false),
    ] {
        assert!(
            !is_bundle_layout_entry(Path::new(entry), directory),
            "{entry} sits above every project folder"
        );
    }
    for (entry, directory) in [
        ("projects/9b2f6c1e-4d3a-4f6b-8c2d-1a2b3c4d5e6f", true),
        ("projects/project-a/.opencode/plugins/marker.ts", false),
        ("projects/project-a/.git/config", false),
        ("projects/project-a/sub/.cursor/hooks.json", false),
    ] {
        assert!(
            is_bundle_layout_entry(Path::new(entry), directory),
            "{entry} belongs to a project folder"
        );
    }
}

#[test]
fn backup_vacuum_writes_a_readable_consistent_snapshot() {
    block_on(async {
        let directory = TestDirectory::new("backup-vacuum");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &directory.path().join(DATABASE_FILE)).await;
        add_note(&mut *acquire(&pool).await, "kept").await;
        let snapshot = directory.path().join("snapshot.sqlite");

        vacuum_database(&pool, &snapshot).await.expect("vacuum");
        add_note(&mut *acquire(&pool).await, "later").await;

        assert_eq!(note_ids(&snapshot).await, vec!["kept".to_string()]);
    });
}

#[test]
fn backup_archive_carries_the_snapshot_database_and_the_bundle_layout_only() {
    block_on(async {
        let directory = TestDirectory::new("backup-archive");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        add_note(&mut *acquire(&pool).await, "backed-up").await;
        for class in ["tracks", "artwork"] {
            let folder = root.join("assets/music").join(class);
            std::fs::create_dir_all(&folder).expect("create asset folder");
            std::fs::write(folder.join("file.bin"), b"asset").expect("write asset");
        }
        write_layout(&root);
        let archive = directory.path().join("vault.ganbaru-backup");

        create_backup_archive(
            &ArchiveGate::default(),
            &pool,
            &root,
            &directory.path().join("snapshot.sqlite"),
            &archive,
        )
        .await
        .expect("create backup archive");

        let names = archive_names(&archive);
        for expected in [
            DATABASE_FILE,
            VAULT_MANIFEST_FILE,
            "projects/alpha/plan.md",
            "assets/music/artwork/file.bin",
        ] {
            assert!(names.iter().any(|name| name == expected), "{expected}");
        }
        for excluded in [
            VAULT_LOCK_FILE,
            ".git/HEAD",
            "notes/page.md",
            "ganbaru.sqlite-wal",
            "assets/music/tracks/file.bin",
        ] {
            assert!(!names.iter().any(|name| name == excluded), "{excluded}");
        }
        let extracted = directory.path().join("extracted.sqlite");
        extract_database(&archive, &extracted);
        assert_eq!(note_ids(&extracted).await, vec!["backed-up".to_string()]);
    });
}

#[test]
fn backup_snapshot_archive_leaves_installation_sync_state_behind() {
    block_on(async {
        let directory = TestDirectory::new("backup-snapshot");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        context(&mut *acquire(&pool).await).await;
        add_note(&mut *acquire(&pool).await, "handed-off").await;
        let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .expect("count pending captures");
        assert!(pending > 0, "the live vault holds an unsealed capture");
        registry.close_all().await.expect("close vault");
        write_layout(&root);
        let archive = directory.path().join("snapshot.ganbaru-backup");

        create_snapshot_archive(
            &ArchiveGate::default(),
            &root,
            &directory.path().join("snapshot.sqlite"),
            &archive,
        )
        .await
        .expect("create snapshot archive");

        let names = archive_names(&archive);
        assert!(names.iter().any(|name| name == DATABASE_FILE));
        assert!(!names.iter().any(|name| name == VAULT_LOCK_FILE));
        let extracted = directory.path().join("extracted.sqlite");
        extract_database(&archive, &extracted);
        assert_eq!(note_ids(&extracted).await, vec!["handed-off".to_string()]);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().filename(&extracted))
            .await
            .expect("open extracted database");
        let captured: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .expect("count captured changes");
        pool.close().await;
        assert_eq!(captured, 0, "the snapshot holds no local capture queue");
    });
}

/// Text repeated from `marker` until it reaches `bytes`, so it spans several database pages.
fn spanning_text(marker: &str, bytes: usize) -> String {
    marker.repeat(bytes.div_ceil(marker.len()))
}

#[test]
fn a_snapshot_archive_keeps_no_page_of_a_cleared_row() {
    const ACTIVITY_MARKER: &str = "cleared-chat-activity-detail-marker;";
    const LOCAL_COLUMN_MARKER: &str = "cleared-calendar-last-synced-marker;";
    block_on(async {
        let directory = TestDirectory::new("backup-free-pages");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        let mut conn = acquire(&pool).await;
        // The activity row stands alone, so its thread and turn references stay unchecked.
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .expect("relax foreign keys");
        sqlx::query(
            "INSERT INTO chat_activities
                (id, thread_id, sequence_anchor, item_kind, status, title, detail,
                 source_event_type, created_at, updated_at)
             VALUES ('activity', 'thread', 0, 'command', 'completed', 'Activity', ?,
                 'item', '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
        )
        .bind(spanning_text(ACTIVITY_MARKER, 256 * 1024))
        .execute(&mut *conn)
        .await
        .expect("insert chat activity");
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .expect("restore foreign keys");
        sqlx::query("INSERT INTO calendars (id, name, last_synced) VALUES ('calendar', 'Work', ?)")
            .bind(spanning_text(LOCAL_COLUMN_MARKER, 64 * 1024))
            .execute(&mut *conn)
            .await
            .expect("insert calendar");
        drop(conn);
        registry.close_all().await.expect("close vault");
        write_layout(&root);
        let archive = directory.path().join("snapshot.ganbaru-backup");

        create_snapshot_archive(
            &ArchiveGate::default(),
            &root,
            &directory.path().join("snapshot.sqlite"),
            &archive,
        )
        .await
        .expect("create snapshot archive");

        let extracted = directory.path().join("extracted.sqlite");
        extract_database(&archive, &extracted);
        let bytes = std::fs::read(&extracted).expect("read extracted database");
        for marker in [ACTIVITY_MARKER, LOCAL_COLUMN_MARKER] {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|window| window == marker.as_bytes()),
                "the archived database still holds {marker}"
            );
        }
        validate_vault_database(&extracted)
            .await
            .expect("the archived database matches the current schema");
    });
}

#[test]
fn encrypted_backup_holds_the_asset_sweep_gate_until_it_finishes() {
    block_on(async {
        let directory = TestDirectory::new("backup-gate");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        write_layout(&root);
        registry.close_all().await.expect("close vault");
        drop(pool);
        let backup = directory.path().join("vault.ganbaru-backup");
        let staging = directory.path().join("staging");
        let keys = seal_keys(None);
        let gate = ArchiveGate::default();
        let create = |destination: PathBuf| {
            let (gate, root, staging, keys) = (&gate, &root, &staging, &keys);
            async move { create_encrypted_backup(gate, root, staging, keys, &destination).await }
        };

        let sweep = gate.lock().await;
        assert!(
            tokio::time::timeout(Duration::from_millis(200), create(backup.clone()))
                .await
                .is_err(),
            "the backup waits while the sweep holds the gate"
        );
        assert!(!backup.exists());
        drop(sweep);

        let failed = create(directory.path().join("missing/vault.ganbaru-backup")).await;
        assert!(matches!(failed, Err(BackupFileError::Io(_))), "{failed:?}");
        assert!(
            tokio::time::timeout(Duration::from_millis(200), gate.lock())
                .await
                .is_ok(),
            "a failed backup releases the gate"
        );
        assert_eq!(
            staged_entries(&staging),
            0,
            "a failed backup leaves no staging"
        );

        create(backup.clone()).await.expect("create backup");
        assert!(backup.exists());
        assert_eq!(
            staged_entries(&staging),
            0,
            "the plaintext archive is removed"
        );
    });
}

/// The space every encrypted backup test seals to.
fn test_space() -> SpaceId {
    SpaceId::personal("vault-backup-test")
}

/// The fixed recovery key pair standing in for a recovery kit.
fn kit() -> EncryptionKeyPair {
    EncryptionKeyPair::from_secret(Zeroizing::new([7u8; 32])).expect("kit key")
}

/// Seal keys for the test space, with `epoch_key` when the vault is enrolled.
fn seal_keys(epoch_key: Option<SpaceKey>) -> BackupSealKeys {
    BackupSealKeys {
        space: test_space(),
        epoch_key,
        recovery: kit().public_key(),
    }
}

/// Entries left in the staging directory `path`, zero when it does not exist.
fn staged_entries(path: &Path) -> usize {
    std::fs::read_dir(path).map_or(0, |entries| entries.count())
}

/// Bytes deflate cannot shrink, so an archive of them spans several chunks.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_be_bytes()[0]
        })
        .collect()
}

/// Seals `plaintext` as an archive with `keys` and returns the backup bytes.
fn sealed(directory: &TestDirectory, plaintext: &[u8], keys: &BackupSealKeys) -> Vec<u8> {
    let archive = directory.path().join("plain.zip");
    let backup = directory.path().join("sealed.ganbaru-backup");
    std::fs::write(&archive, plaintext).expect("write plaintext");
    seal_archive(&archive, keys, &backup).expect("seal archive");
    std::fs::read(backup).expect("read backup")
}

/// Decrypts the backup `bytes` with the kit, returning the plaintext or the refusal. The
/// restored archive must not survive a refusal.
fn open_with_kit(directory: &TestDirectory, bytes: &[u8]) -> Result<Vec<u8>, BackupFileError> {
    let source = directory.path().join("opened.ganbaru-backup");
    let archive = directory.path().join("opened.zip");
    let _ = std::fs::remove_file(&archive);
    std::fs::write(&source, bytes).expect("write backup");
    let result = decrypt_backup(
        &source,
        |header| header.open_with_recovery(&kit()),
        &archive,
    );
    match result {
        Ok(_) => Ok(std::fs::read(&archive).expect("read restored archive")),
        Err(error) => {
            assert!(!archive.exists(), "a refused backup leaves no plaintext");
            Err(error)
        }
    }
}

#[test]
fn encrypted_backup_files_round_trip_at_chunk_boundaries() {
    let directory = TestDirectory::new("backup-boundaries");
    let keys = seal_keys(Some(SpaceKey::generate(3).expect("epoch key")));
    for length in [
        0,
        1,
        BACKUP_CHUNK_BYTES - 1,
        BACKUP_CHUNK_BYTES,
        BACKUP_CHUNK_BYTES + 1,
        3 * BACKUP_CHUNK_BYTES,
    ] {
        let plaintext = noise(length);
        let bytes = sealed(&directory, &plaintext, &keys);
        let chunks = length.div_ceil(BACKUP_CHUNK_BYTES).max(1);
        let header = 25 + 72 + 96;
        assert_eq!(
            bytes.len(),
            header + chunks * (4 + 24 + 16) + length,
            "{length}"
        );
        assert_eq!(open_with_kit(&directory, &bytes).expect("open"), plaintext);
    }
}

#[test]
fn encrypted_backup_files_refuse_damage_at_the_file_level() {
    let directory = TestDirectory::new("backup-damage");
    let keys = seal_keys(Some(SpaceKey::generate(1).expect("epoch key")));
    let plaintext = noise(2 * BACKUP_CHUNK_BYTES + 10);
    let bytes = sealed(&directory, &plaintext, &keys);
    let header = 25 + 72 + 96;
    let frame = 4 + 24 + BACKUP_CHUNK_BYTES + 16;
    let refusal = |bytes: &[u8]| open_with_kit(&directory, bytes).expect_err("refused");

    assert_eq!(
        refusal(b"PK\x03\x04 a plaintext zip"),
        BackupFileError::Format(BackupError::NotBackup)
    );
    assert_eq!(
        refusal(b"GB"),
        BackupFileError::Format(BackupError::Truncated)
    );
    for cut in [
        10,
        header - 1,
        header,
        header + 2,
        header + 30,
        header + frame - 1,
    ] {
        assert_eq!(
            refusal(&bytes[..cut]),
            BackupFileError::Format(BackupError::Truncated),
            "{cut}"
        );
    }
    for cut in [header + frame, header + 2 * frame] {
        assert_eq!(
            refusal(&bytes[..cut]),
            BackupFileError::Format(BackupError::Authentication),
            "{cut}"
        );
    }
    let mut extended = bytes.clone();
    extended.extend_from_slice(&bytes[header..header + frame]);
    assert!(matches!(refusal(&extended), BackupFileError::Format(_)));
    let mut swapped = bytes[..header].to_vec();
    swapped.extend_from_slice(&bytes[header + frame..header + 2 * frame]);
    swapped.extend_from_slice(&bytes[header..header + frame]);
    swapped.extend_from_slice(&bytes[header + 2 * frame..]);
    assert_eq!(
        refusal(&swapped),
        BackupFileError::Format(BackupError::Authentication)
    );
    let mut flipped = bytes.clone();
    flipped[header + frame + 100] ^= 1;
    assert_eq!(
        refusal(&flipped),
        BackupFileError::Format(BackupError::Authentication)
    );
    let mut oversized = bytes.clone();
    oversized[header..header + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        refusal(&oversized),
        BackupFileError::Format(BackupError::Malformed)
    );
    let other = sealed(&directory, &plaintext, &keys);
    let mut foreign = other[..header].to_vec();
    foreign.extend_from_slice(&bytes[header..]);
    assert_eq!(
        refusal(&foreign),
        BackupFileError::Format(BackupError::Authentication)
    );
}

#[test]
fn encrypted_backup_files_open_with_the_epoch_key_or_the_kit_only() {
    let directory = TestDirectory::new("backup-keys");
    let epoch_key = SpaceKey::generate(2).expect("epoch key");
    let plaintext = noise(4096);
    let enrolled = sealed(&directory, &plaintext, &seal_keys(Some(epoch_key.clone())));
    let source = directory.path().join("enrolled.ganbaru-backup");
    std::fs::write(&source, &enrolled).expect("write backup");
    let header = read_backup_header(&source).expect("read header");
    assert_eq!((header.space, header.epoch), (test_space(), 2));

    let archive = directory.path().join("epoch.zip");
    decrypt_backup(
        &source,
        |header| header.open_with_epoch_key(&epoch_key),
        &archive,
    )
    .expect("open with the epoch key");
    assert_eq!(std::fs::read(&archive).expect("read archive"), plaintext);
    let other = SpaceKey::generate(2).expect("other key");
    let refused = directory.path().join("refused.zip");
    assert_eq!(
        decrypt_backup(
            &source,
            |header| header.open_with_epoch_key(&other),
            &refused
        ),
        Err(BackupFileError::Format(BackupError::Key))
    );
    let wrong_kit = EncryptionKeyPair::generate().expect("other kit");
    assert_eq!(
        decrypt_backup(
            &source,
            |header| header.open_with_recovery(&wrong_kit),
            &refused
        ),
        Err(BackupFileError::Format(BackupError::Key))
    );
    assert!(!refused.exists());

    let removed = sealed(&directory, &plaintext, &seal_keys(None));
    std::fs::write(&source, &removed).expect("write backup");
    assert_eq!(read_backup_header(&source).expect("header").epoch, 0);
    assert_eq!(
        decrypt_backup(
            &source,
            |header| header.open_with_epoch_key(&epoch_key),
            &refused
        ),
        Err(BackupFileError::Format(BackupError::Epoch))
    );
    assert_eq!(
        open_with_kit(&directory, &removed).expect("open"),
        plaintext
    );
}

#[test]
fn encrypted_backup_carries_the_snapshot_archive_of_the_vault() {
    block_on(async {
        let directory = TestDirectory::new("backup-encrypted");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        context(&mut *acquire(&pool).await).await;
        add_note(&mut *acquire(&pool).await, "sealed").await;
        registry.close_all().await.expect("close vault");
        write_layout(&root);
        std::fs::create_dir_all(root.join("assets/notes/files")).expect("create assets");
        std::fs::write(
            root.join("assets/notes/files/large.bin"),
            noise(2 * BACKUP_CHUNK_BYTES),
        )
        .expect("write asset");
        let backup = directory.path().join("vault.ganbaru-backup");
        let staging = directory.path().join("staging");

        let written = create_encrypted_backup(
            &ArchiveGate::default(),
            &root,
            &staging,
            &seal_keys(None),
            &backup,
        )
        .await
        .expect("create encrypted backup");

        assert_eq!(
            written,
            std::fs::metadata(&backup).expect("backup metadata").len()
        );
        assert_eq!(staged_entries(&staging), 0);
        let archive = directory.path().join("restored.zip");
        decrypt_backup(
            &backup,
            |header| header.open_with_recovery(&kit()),
            &archive,
        )
        .expect("decrypt backup");
        let names = archive_names(&archive);
        for expected in [
            DATABASE_FILE,
            "projects/alpha/plan.md",
            "assets/notes/files/large.bin",
        ] {
            assert!(names.iter().any(|name| name == expected), "{expected}");
        }
        assert!(!names.iter().any(|name| name == VAULT_LOCK_FILE));
        let extracted = directory.path().join("extracted.sqlite");
        extract_database(&archive, &extracted);
        assert_eq!(note_ids(&extracted).await, vec!["sealed".to_string()]);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().filename(&extracted))
            .await
            .expect("open extracted database");
        let captured: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .expect("count captured changes");
        pool.close().await;
        assert_eq!(captured, 0, "the backup holds no local capture queue");
    });
}

#[test]
fn an_exported_replaced_backup_is_sealed() {
    block_on(async {
        let directory = TestDirectory::new("backup-replaced-export");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        add_note(&mut *acquire(&pool).await, "replaced").await;
        write_layout(&root);
        let archive = directory.path().join("replaced.ganbaru-backup");
        create_backup_archive(
            &ArchiveGate::default(),
            &pool,
            &root,
            &directory.path().join("snapshot.sqlite"),
            &archive,
        )
        .await
        .expect("create backup archive");
        registry.close_all().await.expect("close vault");
        let exported = directory.path().join("exported.ganbaru-backup");
        let keys = BackupSealKeys {
            space: SpaceId::personal("replaced-vault"),
            epoch_key: None,
            recovery: kit().public_key(),
        };

        seal_archive(&archive, &keys, &exported).expect("seal the private archive");

        let bytes = std::fs::read(&exported).expect("read export");
        assert!(bytes.starts_with(b"GBBK"));
        for plaintext in [&b"PK\x03\x04"[..], DATABASE_FILE.as_bytes()] {
            assert!(
                !bytes
                    .windows(plaintext.len())
                    .any(|window| window == plaintext),
                "the export carries {:?} in the clear",
                String::from_utf8_lossy(plaintext)
            );
        }
        let header = read_backup_header(&exported).expect("read header");
        assert_eq!(header.space, keys.space);
        assert_eq!(header.epoch, 0);
        assert_eq!(
            open_with_kit(&directory, &bytes).expect("the kit opens the export"),
            std::fs::read(&archive).expect("read archive")
        );
    });
}

#[test]
fn selected_recovery_key_prefers_the_log() {
    use super::{DEVICE_ID, NOW_MS, VAULT_ID, anchor_keys, device};
    use crate::authority;
    use crate::backup::seal_keys::selected_recovery_key;
    use crate::keys::SpaceKeys;
    use crate::outbox::Outbox;
    use crate::writer::{MemoryKeyStore, SuccessorPlan, create_writer};
    use ganbaru_sync::{Engine, local};
    use ganbaru_sync_contracts::RecoverySeed;
    use std::sync::Arc;

    block_on(async {
        let directory = TestDirectory::new("selected-recovery-key");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let store = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        assert_eq!(
            selected_recovery_key(&mut conn, VAULT_ID)
                .await
                .expect("read"),
            None,
            "no published key and no stored kit"
        );
        let stored = RecoverySeed::from_bytes([0x77; 32])
            .public_keys()
            .expect("stored kit");
        local::store_recovery_kit_keys(&mut conn, &stored, NOW_MS)
            .await
            .expect("store kit");
        assert_eq!(
            selected_recovery_key(&mut conn, VAULT_ID)
                .await
                .expect("read"),
            Some(stored.encryption),
            "a log that published no recovery key falls back to the stored one"
        );

        let mut writer = create_writer(
            &files,
            &store,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        let keys = Arc::new(SpaceKeys::new(
            device(),
            EncryptionKeyPair::generate().expect("encryption key"),
        ));
        writer.attach_keys(keys.clone());
        let mut outbox = Outbox::load(&files.outbox_path()).expect("load outbox");
        authority::publish_device_key(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            keys.as_ref(),
            &mut outbox,
            NOW_MS,
        )
        .await
        .expect("publish");
        let kit = anchor_keys().recovery;
        authority::start_key_epochs(
            &engine,
            &mut conn,
            &ctx,
            &anchor_keys().admin,
            &mut writer.local(),
            &kit,
            NOW_MS,
        )
        .await
        .expect("start key epochs")
        .expect("started");
        assert_ne!(kit.encryption, stored.encryption);
        assert_eq!(
            selected_recovery_key(&mut conn, VAULT_ID)
                .await
                .expect("read"),
            Some(kit.encryption),
            "the key the selected log published wins over the stored row"
        );
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

/// Plants the plaintext staging an encrypted backup killed mid-run leaves below `staging`.
fn plant_interrupted_staging(staging: &Path, name: &str) -> PathBuf {
    let leftover = staging.join(name);
    std::fs::create_dir_all(&leftover).expect("create leftover staging");
    std::fs::write(leftover.join("snapshot.sqlite"), b"plaintext snapshot")
        .expect("write leftover snapshot");
    std::fs::write(leftover.join("archive.zip"), b"plaintext archive")
        .expect("write leftover archive");
    leftover
}

#[test]
fn sweep_backup_staging_removes_only_interrupted_staging() {
    let directory = TestDirectory::new("backup-sweep");
    let staging = directory.path().join("staging");
    let leftover = plant_interrupted_staging(&staging, ".ganbaru-backup-killed");
    let unrelated = staging.join("restore-pending");
    std::fs::create_dir_all(&unrelated).expect("create unrelated folder");
    std::fs::write(unrelated.join("archive.zip"), b"kept").expect("write unrelated file");
    #[cfg(unix)]
    let outside = {
        let outside = directory.path().join("outside");
        std::fs::create_dir_all(&outside).expect("create symlink target");
        std::fs::write(outside.join("kept"), b"kept").expect("write symlink target file");
        std::os::unix::fs::symlink(&outside, staging.join(".ganbaru-backup-link"))
            .expect("create symlink");
        outside
    };

    sweep_backup_staging(&staging).expect("sweep staging");

    assert!(!leftover.exists(), "the interrupted staging is removed");
    assert!(unrelated.join("archive.zip").exists(), "other folders stay");
    #[cfg(unix)]
    {
        assert!(
            std::fs::symlink_metadata(staging.join(".ganbaru-backup-link")).is_ok(),
            "a symlink is not followed or removed"
        );
        assert!(outside.join("kept").exists(), "the symlink target stays");
    }
    sweep_backup_staging(&directory.path().join("missing")).expect("a missing root is fine");
}

#[test]
fn create_encrypted_backup_sweeps_a_killed_run() {
    block_on(async {
        let directory = TestDirectory::new("backup-sweep-killed");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        registry.close_all().await.expect("close vault");
        drop(pool);
        write_layout(&root);
        let staging = directory.path().join("staging");
        let leftover = plant_interrupted_staging(&staging, ".ganbaru-backup-x");

        create_encrypted_backup(
            &ArchiveGate::default(),
            &root,
            &staging,
            &seal_keys(None),
            &directory.path().join("vault.ganbaru-backup"),
        )
        .await
        .expect("create encrypted backup");

        assert!(!leftover.exists(), "the killed run's staging is removed");
        assert_eq!(staged_entries(&staging), 0);
    });
}

#[test]
fn an_archive_leaves_out_files_removed_after_they_were_listed() {
    let directory = TestDirectory::new("backup-vanished");
    let root = directory.path().join("vault");
    std::fs::create_dir_all(&root).expect("create vault root");
    write_layout(&root);
    std::fs::write(root.join("projects/alpha/draft.md"), b"draft").expect("write draft");
    let snapshot = directory.path().join("snapshot.sqlite");
    std::fs::write(&snapshot, b"database").expect("write snapshot");
    std::fs::write(root.join(DATABASE_FILE), b"live").expect("write database");
    let mut entries = Vec::new();
    let mut total_bytes = 0;
    collect_archive_entries(&root, &root, &mut entries, &mut total_bytes).expect("list vault");
    std::fs::remove_file(root.join("projects/alpha/draft.md")).expect("remove draft");
    let archive = directory.path().join("archive.zip");

    write_archive_entries(entries, &snapshot, &archive).expect("write archive");

    let names = archive_names(&archive);
    assert!(names.iter().any(|name| name == "projects/alpha/plan.md"));
    assert!(names.iter().any(|name| name == DATABASE_FILE));
    assert!(!names.iter().any(|name| name == "projects/alpha/draft.md"));
}

#[test]
fn listing_skips_a_folder_removed_below_the_vault_but_not_a_missing_vault() {
    let directory = TestDirectory::new("backup-vanished-folder");
    let root = directory.path().join("vault");
    std::fs::create_dir_all(&root).expect("create vault root");
    let mut entries = Vec::new();
    let mut total_bytes = 0;

    collect_archive_entries(
        &root,
        &root.join("projects/gone"),
        &mut entries,
        &mut total_bytes,
    )
    .expect("a vanished folder lists nothing");
    assert!(entries.is_empty());
    let missing = directory.path().join("missing");
    assert!(
        collect_archive_entries(&missing, &missing, &mut entries, &mut total_bytes).is_err(),
        "the vault root must be readable"
    );
}

#[test]
fn encrypted_backup_reads_a_vault_whose_database_stays_open() {
    block_on(async {
        let directory = TestDirectory::new("backup-live");
        let root = directory.path().join("vault");
        std::fs::create_dir_all(&root).expect("create vault root");
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &root.join(DATABASE_FILE)).await;
        context(&mut *acquire(&pool).await).await;
        add_note(&mut *acquire(&pool).await, "live").await;
        write_layout(&root);
        let backup = directory.path().join("vault.ganbaru-backup");

        create_encrypted_backup(
            &ArchiveGate::default(),
            &root,
            &directory.path().join("staging"),
            &seal_keys(None),
            &backup,
        )
        .await
        .expect("create encrypted backup");
        add_note(&mut *acquire(&pool).await, "after").await;
        registry.close_all().await.expect("close vault");

        let archive = directory.path().join("restored.zip");
        decrypt_backup(
            &backup,
            |header| header.open_with_recovery(&kit()),
            &archive,
        )
        .expect("decrypt backup");
        let extracted = directory.path().join("extracted.sqlite");
        extract_database(&archive, &extracted);
        assert_eq!(note_ids(&extracted).await, vec!["live".to_string()]);
    });
}
