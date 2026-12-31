use super::{TestDirectory, acquire, add_note, block_on, create_vault};
use crate::assets::{
    AssetOriginal, AssetOriginals, AssetStore, AssetStoreError, AssetSweep, ContentAddressedStore,
    FileStamp, InFlightAssets, STALE_STAGING_AGE, collect_unreferenced_assets,
};
use crate::backup::ArchiveGate;
use crate::carry_forward::carry_assets;
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::Engine;
use ganbaru_sync::assets::{AssetClass, AssetRef, MAX_ASSET_BYTES};
use ganbaru_sync::domains::quick_notes::{NoteImage, encode_images};
use ganbaru_sync::manifest::vault::chat::ATTACHMENTS_CLASS;
use ganbaru_sync::manifest::vault::music::TRACK_CLASS;
use ganbaru_sync::manifest::vault::notes::FILES_CLASS;
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_sync::manifest::vault::quick_notes::{IMAGES_CLASS, NOTES_TABLE, note_group};
use ganbaru_sync_contracts::{Field, Value};
use ganbaru_sync_network::protocol::SYNC_ASSET_CHUNK_BYTES;
use sha2::{Digest as _, Sha256};
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// A class at the largest asset bound, larger than the bound of every class the vault registers.
static LARGE_CLASS: AssetClass = AssetClass {
    name: "test/large",
    max_bytes: MAX_ASSET_BYTES,
    bulk: false,
};

/// Deterministic bytes that vary with `seed`.
fn bytes(len: usize, seed: u8) -> Vec<u8> {
    let mut state = u32::from(seed).wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn reference(class: &'static AssetClass, bytes: &[u8]) -> AssetRef {
    AssetRef::new(
        class,
        digest(bytes),
        "application/octet-stream".to_string(),
        u32::try_from(bytes.len()).expect("asset size"),
    )
    .expect("asset reference")
}

/// Names of every entry in the directory of `class`, temporary files included.
fn entries(root: &Path, class: &AssetClass) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(class.directory(root)) {
        Ok(entries) => entries
            .map(|entry| {
                entry
                    .expect("asset entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("list assets: {error}"),
    };
    names.sort();
    names
}

/// Streams `bytes` into the store chunk by chunk and commits them as `asset`.
fn receive(
    store: &ContentAddressedStore,
    asset: &AssetRef,
    bytes: &[u8],
) -> Result<(), AssetStoreError> {
    let mut staged = store.stage(asset)?;
    for chunk in bytes.chunks(SYNC_ASSET_CHUNK_BYTES) {
        staged.write(chunk)?;
    }
    store.commit(staged)
}

#[test]
fn assets_larger_than_the_old_bound_stream_into_place() {
    let directory = TestDirectory::new("assets-stream");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let large = bytes(33 * 1024 * 1024 + 7, 1);
    let asset = reference(&LARGE_CLASS, &large);

    let mut staged = store.stage(&asset).expect("stage");
    for chunk in large.chunks(SYNC_ASSET_CHUNK_BYTES).take(3) {
        staged.write(chunk).expect("write chunk");
    }
    assert!(!staged.is_complete());
    assert!(!store.holds(&asset).expect("holds"));
    assert_eq!(entries(directory.path(), &LARGE_CLASS).len(), 1);
    drop(staged);
    assert_eq!(
        entries(directory.path(), &LARGE_CLASS),
        Vec::<String>::new()
    );

    receive(&store, &asset, &large).expect("receive");
    assert!(store.holds(&asset).expect("holds"));
    assert_eq!(
        std::fs::read(asset.path(directory.path())).expect("read"),
        large
    );
    assert_eq!(
        entries(directory.path(), &LARGE_CLASS),
        vec![asset.file_name()]
    );
    let tail = store
        .read_chunk(&asset, asset.byte_size() - 7, SYNC_ASSET_CHUNK_BYTES)
        .expect("read tail");
    assert_eq!(tail, large[large.len() - 7..]);
}

/// A Chat attachment at the class bound streams into place under its digest name, and a larger
/// one has no reference that could ask for it.
#[test]
fn chat_attachments_stream_up_to_their_bound_and_refuse_larger_files() {
    let directory = TestDirectory::new("assets-chat-attachment");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let bound = ATTACHMENTS_CLASS.max_bytes;
    assert_eq!(bound, 50 * 1024 * 1024);
    let text = vec![b'a'; bound as usize];
    let asset = AssetRef::new(
        &ATTACHMENTS_CLASS,
        digest(&text),
        "text/plain".to_string(),
        bound,
    )
    .expect("attachment at the bound");
    receive(&store, &asset, &text).expect("receive attachment");
    assert_eq!(
        entries(directory.path(), &ATTACHMENTS_CLASS),
        vec![format!("{}.txt", digest(&text))]
    );
    assert!(store.holds(&asset).expect("holds"));
    assert!(
        AssetRef::new(
            &ATTACHMENTS_CLASS,
            digest(&text),
            "text/plain".to_string(),
            bound + 1,
        )
        .is_err()
    );
}

#[test]
fn assets_whose_bytes_do_not_match_leave_nothing_behind() {
    let directory = TestDirectory::new("assets-mismatch");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let original = bytes(SYNC_ASSET_CHUNK_BYTES * 2 + 3, 2);
    let asset = reference(&LARGE_CLASS, &original);

    let mut corrupt = original.clone();
    corrupt[SYNC_ASSET_CHUNK_BYTES] ^= 0xff;
    assert!(matches!(
        receive(&store, &asset, &corrupt),
        Err(AssetStoreError::Mismatch(_))
    ));
    let mut longer = original.clone();
    longer.push(0);
    assert!(matches!(
        receive(&store, &asset, &longer),
        Err(AssetStoreError::Mismatch(_))
    ));
    let mut staged = store.stage(&asset).expect("stage");
    assert!(matches!(
        staged.write(&[]),
        Err(AssetStoreError::Mismatch(_))
    ));
    drop(staged);
    let short = store.stage(&asset).expect("stage");
    assert!(matches!(
        store.commit(short),
        Err(AssetStoreError::Mismatch(_))
    ));

    assert!(!store.holds(&asset).expect("holds"));
    assert_eq!(
        entries(directory.path(), &LARGE_CLASS),
        Vec::<String>::new()
    );
}

#[test]
fn assets_already_held_are_kept_and_class_checks_refuse_the_rest() {
    let directory = TestDirectory::new("assets-held");
    let store = ContentAddressedStore::new(directory.path().to_path_buf()).with_check(
        &LARGE_CLASS,
        |_, path| {
            let len = std::fs::metadata(path)
                .map_err(|error| error.to_string())?
                .len();
            if len % 2 == 0 {
                Ok(())
            } else {
                Err("the test class holds only even sizes".to_string())
            }
        },
    );
    let even = bytes(64, 3);
    let asset = reference(&LARGE_CLASS, &even);
    receive(&store, &asset, &even).expect("receive");
    let modified = std::fs::metadata(asset.path(directory.path()))
        .expect("metadata")
        .modified()
        .expect("modified");
    receive(&store, &asset, &even).expect("receive held asset");
    assert_eq!(
        std::fs::metadata(asset.path(directory.path()))
            .expect("metadata")
            .modified()
            .expect("modified"),
        modified
    );

    let odd = bytes(65, 4);
    let refused = reference(&LARGE_CLASS, &odd);
    assert_eq!(
        receive(&store, &refused, &odd),
        Err(AssetStoreError::Mismatch(
            "the test class holds only even sizes".to_string()
        ))
    );
    assert_eq!(
        entries(directory.path(), &LARGE_CLASS),
        vec![asset.file_name()]
    );
}

#[test]
fn a_damaged_held_file_of_the_same_size_is_replaced_by_verified_bytes() {
    let directory = TestDirectory::new("assets-damaged");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let original = bytes(SYNC_ASSET_CHUNK_BYTES + 5, 6);
    let asset = reference(&LARGE_CLASS, &original);
    let mut damaged = original.clone();
    damaged[3] ^= 0xff;
    store_file(directory.path(), &LARGE_CLASS, &asset.file_name(), &damaged);
    // The cheap check sees only the size, so the damaged file still counts as held.
    assert!(store.holds(&asset).expect("holds"));

    receive(&store, &asset, &original).expect("receive");
    assert_eq!(
        std::fs::read(asset.path(directory.path())).expect("read"),
        original
    );
    assert_eq!(
        entries(directory.path(), &LARGE_CLASS),
        vec![asset.file_name()]
    );
}

/// Sets the modification time of the entry at `path`.
fn age(path: &Path, modified: SystemTime) {
    std::fs::File::open(path)
        .and_then(|file| file.set_modified(modified))
        .expect("age entry");
}

#[test]
fn stale_staged_files_are_swept_and_every_other_entry_stays() {
    let directory = TestDirectory::new("assets-sweep");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let held = bytes(40, 10);
    let asset = reference(&LARGE_CLASS, &held);
    receive(&store, &asset, &held).expect("receive");
    let class_directory = LARGE_CLASS.directory(directory.path());

    let staged = |nonce: char| {
        format!(
            ".{}.{}.tmp",
            asset.file_name(),
            nonce.to_string().repeat(32)
        )
    };
    let abandoned = staged('a');
    let fresh = staged('b');
    let lookalike = format!("{}.{}.tmp", asset.file_name(), "c".repeat(32));
    let staged_directory = format!(".dir.png.{}.tmp", "d".repeat(32));
    for name in [&abandoned, &fresh, &lookalike, &"notes.tmp".to_string()] {
        store_file(directory.path(), &LARGE_CLASS, name, &held[..8]);
    }
    std::fs::create_dir(class_directory.join(&staged_directory)).expect("create directory");
    let old = SystemTime::now() - STALE_STAGING_AGE - Duration::from_secs(1);
    for name in [
        &abandoned,
        &lookalike,
        &"notes.tmp".to_string(),
        &staged_directory,
    ] {
        age(&class_directory.join(name), old);
    }

    assert_eq!(
        store.remove_stale_staging([&LARGE_CLASS, &IMAGES_CLASS], STALE_STAGING_AGE),
        Ok(1)
    );
    let mut expected = vec![
        asset.file_name(),
        fresh,
        lookalike,
        "notes.tmp".to_string(),
        staged_directory,
    ];
    expected.sort();
    assert_eq!(entries(directory.path(), &LARGE_CLASS), expected);
    assert_eq!(
        store.remove_stale_staging([&LARGE_CLASS], STALE_STAGING_AGE),
        Ok(0)
    );
}

/// Writes `bytes` as an asset file of `class` named by their digest.
fn store_file(root: &Path, class: &AssetClass, name: &str, bytes: &[u8]) {
    let directory = class.directory(root);
    std::fs::create_dir_all(&directory).expect("create class directory");
    std::fs::write(directory.join(name), bytes).expect("write asset");
}

#[test]
fn replacements_keep_the_verified_assets_only_this_device_holds() {
    let current = TestDirectory::new("carry-current");
    let replacement = TestDirectory::new("carry-replacement");
    let manifest = Engine::vault().manifest();
    let shared = bytes(100, 5);
    let local = bytes(100, 6);
    let damaged = bytes(100, 7);
    let oversized = bytes(IMAGES_CLASS.max_bytes as usize + 1, 8);
    for (contents, written) in [
        (&shared, &shared),
        (&local, &local),
        (&damaged, &bytes(100, 9)),
        (&oversized, &oversized),
    ] {
        let name = format!("{}.png", digest(contents));
        store_file(current.path(), &IMAGES_CLASS, &name, written);
    }
    store_file(current.path(), &IMAGES_CLASS, "notes.txt", b"x");
    store_file(
        current.path(),
        &IMAGES_CLASS,
        &format!("{}.jpeg", digest(&shared)),
        &shared,
    );
    let shared_name = format!("{}.png", digest(&shared));
    store_file(replacement.path(), &IMAGES_CLASS, &shared_name, &shared);

    assert_eq!(
        carry_assets(manifest, current.path(), replacement.path()),
        Ok(1)
    );
    let local_name = format!("{}.png", digest(&local));
    assert_eq!(entries(replacement.path(), &IMAGES_CLASS), {
        let mut expected = vec![shared_name, local_name.clone()];
        expected.sort();
        expected
    });
    assert_eq!(
        std::fs::read(IMAGES_CLASS.directory(replacement.path()).join(&local_name))
            .expect("read carried asset"),
        local
    );
    assert_eq!(
        carry_assets(manifest, current.path(), replacement.path()),
        Ok(0)
    );

    let empty = TestDirectory::new("carry-empty");
    assert_eq!(
        carry_assets(manifest, empty.path(), replacement.path()),
        Ok(0)
    );
}

/// Grace the collection tests sweep with; files they age are older than it.
const SWEEP_GRACE: Duration = Duration::from_secs(60 * 60);

/// A vault database under a test directory, whose root holds the asset class directories.
struct SweepVault {
    directory: TestDirectory,
    _registry: DatabasePoolRegistry,
    pool: SqlitePool,
}

impl SweepVault {
    async fn new(label: &str) -> Self {
        let directory = TestDirectory::new(label);
        let registry = DatabasePoolRegistry::default();
        let pool = create_vault(&registry, &directory.path().join("ganbaru.sqlite")).await;
        Self {
            directory,
            _registry: registry,
            pool,
        }
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    /// Writes `contents` as a PNG asset of `class`, last modified before the sweep grace, and
    /// returns its file name.
    fn aged_file(&self, class: &AssetClass, contents: &[u8]) -> String {
        let name = format!("{}.png", digest(contents));
        self.aged_entry(class, &name, contents);
        name
    }

    /// Writes an entry named `name` in the directory of `class`, last modified before the
    /// sweep grace.
    fn aged_entry(&self, class: &AssetClass, name: &str, contents: &[u8]) {
        store_file(self.root(), class, name, contents);
        age(
            &class.directory(self.root()).join(name),
            SystemTime::now() - SWEEP_GRACE * 2,
        );
    }

    /// Adds a note whose image list references `contents`.
    async fn reference_note_image(&self, note_id: &str, contents: &[u8]) {
        let mut conn = acquire(&self.pool).await;
        add_note(&mut conn, note_id).await;
        sqlx::query(
            "INSERT INTO quick_note_images
                 (note_id, sort_order, sha256, content_type, byte_size, width, height)
             VALUES (?, 0, ?, 'image/png', ?, 4, 4)",
        )
        .bind(note_id)
        .bind(digest(contents))
        .bind(i64::try_from(contents.len()).expect("image size"))
        .execute(&mut *conn)
        .await
        .expect("insert note image");
    }

    /// Keeps a late change of a removed device whose image list references `contents`, decided
    /// by `resolution` or still undecided.
    async fn late_note_image(&self, row: &str, contents: &[u8], resolution: Option<&str>) {
        let value = note_image_value(contents).encode();
        let mut groups = vec![note_group::IMAGES.get()];
        groups.extend_from_slice(&[0; 8 + 16 + 8]);
        groups.extend_from_slice(&u32::try_from(value.len()).expect("length").to_be_bytes());
        groups.extend_from_slice(&value);
        sqlx::query(
            "INSERT INTO sync_late_changes
                 (space_id, removal_revision, table_id, row_key, change, groups, resolution,
                  resolved_revision)
             VALUES ((SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 1, ?, ?, 'values',
                 ?, ?, CASE WHEN ?4 IS NULL THEN NULL ELSE 2 END)",
        )
        .bind(i64::from(NOTES_TABLE.0))
        .bind(row)
        .bind(groups)
        .bind(resolution)
        .execute(&self.pool)
        .await
        .expect("insert late change");
    }

    /// Keeps a displaced version whose image list references `contents`.
    async fn displace_note_image(&self, contents: &[u8]) {
        sqlx::query(
            "INSERT INTO sync_displaced_versions
                 (table_id, row_key, group_id, writer_id, seq, clock, value_hash, value,
                  displaced_by_writer, displaced_by_seq)
             VALUES (?, 'displaced', ?, zeroblob(16), 1, 0, zeroblob(32), ?, zeroblob(16), 2)",
        )
        .bind(i64::from(NOTES_TABLE.0))
        .bind(i64::from(note_group::IMAGES.get()))
        .bind(note_image_value(contents).encode())
        .execute(&self.pool)
        .await
        .expect("insert displaced version");
    }

    /// Keeps a retained version of a deleted note whose image list references `contents`, as
    /// an open conflict or recovery offer does.
    async fn retain_note_image(&self, contents: &[u8]) {
        let value = note_image_value(contents);
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
             VALUES (zeroblob(16), 'vault', 0)",
        )
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, 'gone', (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 'tombstoned')",
        )
        .bind(i64::from(NOTES_TABLE.0))
        .execute(&self.pool)
        .await
        .expect("insert tombstone");
        sqlx::query(
            "INSERT INTO sync_register_versions
                 (table_id, row_key, group_id, writer_id, seq, clock, value_hash, value)
             VALUES (?, 'gone', ?, zeroblob(16), 1, 0, zeroblob(32), ?)",
        )
        .bind(i64::from(NOTES_TABLE.0))
        .bind(i64::from(note_group::IMAGES.get()))
        .bind(value.encode())
        .execute(&self.pool)
        .await
        .expect("insert retained version");
    }

    /// Sets the profile picture preference to `contents`.
    async fn set_profile_image(&self, contents: &[u8]) {
        let value = format!(
            r#"{{"path":"profile/{}.png","byteSize":{}}}"#,
            digest(contents),
            contents.len()
        );
        sqlx::query(
            "INSERT INTO vault_preferences (key, value, updated_at)
             VALUES ('profile.image', ?, '2026-01-01T00:00:00.000Z')
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        )
        .bind(value)
        .execute(&self.pool)
        .await
        .expect("set profile image");
    }

    /// Runs one sweep over the classes `admit` accepts.
    async fn sweep(
        &self,
        in_flight: &Arc<InFlightAssets>,
        now: SystemTime,
        admit: impl FnMut(&'static AssetClass) -> Option<()>,
    ) -> Result<usize, String> {
        let engine = Engine::vault();
        collect_unreferenced_assets(
            &ArchiveGate::default(),
            AssetSweep {
                engine: &engine,
                pool: &self.pool,
                vault_root: self.root(),
                in_flight,
                grace: SWEEP_GRACE,
                now,
            },
            admit,
        )
        .await
    }
}

/// The image group value of a note whose only image is `contents`.
fn note_image_value(contents: &[u8]) -> Value {
    let image = NoteImage {
        sha256: digest(contents),
        content_type: "image/png".to_string(),
        byte_size: u32::try_from(contents.len()).expect("image size"),
        width: 4,
        height: 4,
    };
    let encoded = encode_images(&[image]).expect("encode images");
    Value::new(vec![Field::Blob(encoded)]).expect("image value")
}

fn admit_all(_: &'static AssetClass) -> Option<()> {
    Some(())
}

#[test]
fn assets_sweep_removes_unreferenced_files_of_every_class_and_keeps_referenced_ones() {
    block_on(async {
        let vault = SweepVault::new("assets-collect").await;
        let [live, retained, orphan, profile, replaced, unregistered] =
            [20, 21, 22, 23, 24, 25].map(|seed| bytes(64, seed));
        let [late, discarded, displaced] = [26, 27, 28].map(|seed| bytes(64, seed));
        let live_name = vault.aged_file(&IMAGES_CLASS, &live);
        let retained_name = vault.aged_file(&IMAGES_CLASS, &retained);
        let orphan_name = vault.aged_file(&IMAGES_CLASS, &orphan);
        let late_name = vault.aged_file(&IMAGES_CLASS, &late);
        vault.aged_file(&IMAGES_CLASS, &discarded);
        let displaced_name = vault.aged_file(&IMAGES_CLASS, &displaced);
        let profile_name = vault.aged_file(&PROFILE_CLASS, &profile);
        vault.aged_file(&PROFILE_CLASS, &replaced);
        let unregistered_name = vault.aged_file(&LARGE_CLASS, &unregistered);
        let staged = format!(".{orphan_name}.{}.tmp", "a".repeat(32));
        for name in [staged.as_str(), "notes.txt"] {
            vault.aged_entry(&IMAGES_CLASS, name, b"partial");
        }
        vault.reference_note_image("note", &live).await;
        vault.retain_note_image(&retained).await;
        vault.late_note_image("late", &late, None).await;
        vault
            .late_note_image("discarded", &discarded, Some("discard"))
            .await;
        vault.displace_note_image(&displaced).await;
        vault.set_profile_image(&replaced).await;
        vault.set_profile_image(&profile).await;

        let in_flight = Arc::new(InFlightAssets::default());
        assert_eq!(
            vault.sweep(&in_flight, SystemTime::now(), admit_all).await,
            Ok(3),
            "the orphaned and discarded note images and the replaced profile picture go"
        );
        let mut images = vec![
            live_name,
            retained_name,
            late_name,
            displaced_name,
            staged,
            "notes.txt".to_string(),
        ];
        images.sort();
        assert_eq!(entries(vault.root(), &IMAGES_CLASS), images);
        assert_eq!(entries(vault.root(), &PROFILE_CLASS), vec![profile_name]);
        assert_eq!(
            entries(vault.root(), &LARGE_CLASS),
            vec![unregistered_name],
            "a directory no manifest class names stays"
        );
        assert_eq!(
            vault.sweep(&in_flight, SystemTime::now(), admit_all).await,
            Ok(0)
        );
    });
}

#[test]
fn assets_sweep_spares_recent_touched_and_refused_files() {
    block_on(async {
        let vault = SweepVault::new("assets-spare").await;
        let [touched, recent, refused] = [30, 31, 32].map(|seed| bytes(64, seed));
        let touched_name = vault.aged_file(&IMAGES_CLASS, &touched);
        let recent_name = format!("{}.png", digest(&recent));
        store_file(vault.root(), &IMAGES_CLASS, &recent_name, &recent);
        let refused_name = vault.aged_file(&PROFILE_CLASS, &refused);
        let in_flight = Arc::new(InFlightAssets::default());
        in_flight.touch(&reference(&IMAGES_CLASS, &touched));
        let refuse_profiles =
            |class: &'static AssetClass| (class.name != PROFILE_CLASS.name).then_some(());

        let now = SystemTime::now();
        assert_eq!(vault.sweep(&in_flight, now, refuse_profiles).await, Ok(0));
        let mut images = vec![touched_name, recent_name];
        images.sort();
        assert_eq!(entries(vault.root(), &IMAGES_CLASS), images);
        assert_eq!(entries(vault.root(), &PROFILE_CLASS), vec![refused_name]);

        assert_eq!(
            vault.sweep(&in_flight, now, admit_all).await,
            Ok(1),
            "an admitted class loses its aged orphan"
        );
        assert!(entries(vault.root(), &PROFILE_CLASS).is_empty());

        let untouched = Arc::new(InFlightAssets::default());
        assert_eq!(
            vault
                .sweep(&untouched, now + SWEEP_GRACE * 2, admit_all)
                .await,
            Ok(2),
            "past the grace, files no transfer touched go"
        );
        assert!(entries(vault.root(), &IMAGES_CLASS).is_empty());
    });
}

#[test]
fn asset_stage_and_commit_keep_their_grace() {
    block_on(async {
        let vault = SweepVault::new("assets-received-grace").await;
        let in_flight = Arc::new(InFlightAssets::default());
        let store = ContentAddressedStore::new(vault.root().to_path_buf())
            .with_in_flight(Arc::clone(&in_flight));
        let received = bytes(64, 33);
        let asset = reference(&IMAGES_CLASS, &received);
        receive(&store, &asset, &received).expect("receive");

        // The operation that references the upload has not arrived when the sweep runs.
        let later = SystemTime::now() + SWEEP_GRACE * 2;
        assert_eq!(vault.sweep(&in_flight, later, admit_all).await, Ok(0));
        assert_eq!(
            entries(vault.root(), &IMAGES_CLASS),
            vec![asset.file_name()]
        );
        let untouched = Arc::new(InFlightAssets::default());
        assert_eq!(vault.sweep(&untouched, later, admit_all).await, Ok(1));
        assert!(entries(vault.root(), &IMAGES_CLASS).is_empty());
    });
}

#[test]
fn assets_sweep_waits_for_an_archive_in_progress() {
    block_on(async {
        let vault = SweepVault::new("assets-gate").await;
        vault.aged_file(&IMAGES_CLASS, &bytes(64, 40));
        let gate = ArchiveGate::default();
        let in_flight = Arc::new(InFlightAssets::default());
        let engine = Engine::vault();
        let sweep = || {
            collect_unreferenced_assets(
                &gate,
                AssetSweep {
                    engine: &engine,
                    pool: &vault.pool,
                    vault_root: vault.root(),
                    in_flight: &in_flight,
                    grace: SWEEP_GRACE,
                    now: SystemTime::now(),
                },
                admit_all,
            )
        };

        let archive = gate.lock().await;
        assert!(
            tokio::time::timeout(Duration::from_millis(200), sweep())
                .await
                .is_err(),
            "the sweep waits while an archive holds the gate"
        );
        assert_eq!(entries(vault.root(), &IMAGES_CLASS).len(), 1);
        drop(archive);
        assert_eq!(sweep().await, Ok(1));
    });
}

#[test]
fn notes_files_at_the_class_bound_stream_into_place_and_larger_ones_are_refused() {
    let directory = TestDirectory::new("assets-notes-files");
    let store = ContentAddressedStore::new(directory.path().to_path_buf());
    let largest = bytes(FILES_CLASS.max_bytes as usize, 50);
    let asset = reference(&FILES_CLASS, &largest);
    receive(&store, &asset, &largest).expect("receive");
    assert!(store.holds(&asset).expect("holds"));
    assert_eq!(
        entries(directory.path(), &FILES_CLASS),
        vec![asset.file_name()]
    );
    assert_eq!(
        std::fs::metadata(asset.path(directory.path()))
            .expect("metadata")
            .len(),
        u64::from(FILES_CLASS.max_bytes)
    );
    assert!(
        AssetRef::new(
            &FILES_CLASS,
            digest(&largest),
            "application/octet-stream".to_string(),
            FILES_CLASS.max_bytes + 1,
        )
        .is_err(),
        "a reference above the class bound is refused before any transfer"
    );
}

/// SQL adding a page with one file block naming the Notes file `contents` as a PDF.
fn notes_file_block_sql(contents: &[u8]) -> String {
    notes_file_block_named_sql(contents, "pdf")
}

/// SQL adding a page with one file block naming the Notes file `contents` as a PDF stored
/// under the extension `extension`.
fn notes_file_block_named_sql(contents: &[u8], extension: &str) -> String {
    let sha = digest(contents);
    let size = contents.len();
    format!(
        "INSERT INTO notes_pages (id, parent_type, title, created_time, last_edited_time)
         VALUES ('page', 'workspace', 'Files', '2027-01-01T00:00:00.000Z',
                 '2027-01-01T00:00:00.000Z');
         INSERT INTO notes_blocks
             (id, page_id, parent_type, parent_page_id, type, attrs, order_key, created_time,
              last_edited_time)
         VALUES ('block', 'page', 'page_id', 'page', 'file',
                 '{{\"type\":\"file\",\"file\":{{\"content_type\":\"application/pdf\",
                   \"byte_size\":{size},\"sha256\":\"{sha}\",
                   \"ganbaru_asset_path\":\"notes/files/{sha}.{extension}\"}}}}',
                 'a0', '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z');"
    )
}

#[test]
fn assets_sweep_keeps_notes_files_a_block_or_a_history_pin_names() {
    block_on(async {
        let vault = SweepVault::new("assets-collect-notes").await;
        let [referenced, pinned, orphan] = [60, 61, 62].map(|seed| bytes(64, seed));
        let name = |contents: &[u8]| format!("{}.pdf", digest(contents));
        for contents in [&referenced, &pinned, &orphan] {
            vault.aged_entry(&FILES_CLASS, &name(contents), contents);
        }
        let mut conn = acquire(&vault.pool).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(notes_file_block_sql(&referenced)))
            .execute(&mut *conn)
            .await
            .expect("insert file block");
        // The pin's version is not under test, so foreign keys are off while it is written.
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO notes_project_history_asset_pins (version_id, asset_id)
             VALUES ('version', 'notes/files:{}');
             PRAGMA foreign_keys = ON;",
            digest(&pinned)
        )))
        .execute(&mut *conn)
        .await
        .expect("insert history pin");
        drop(conn);

        let in_flight = Arc::new(InFlightAssets::default());
        assert_eq!(
            vault.sweep(&in_flight, SystemTime::now(), admit_all).await,
            Ok(1),
            "only the file nothing names goes"
        );
        let mut kept = vec![name(&referenced), name(&pinned)];
        kept.sort();
        assert_eq!(entries(vault.root(), &FILES_CLASS), kept);
    });
}

#[test]
fn assets_sweep_keeps_a_notes_file_a_block_names_under_an_older_extension() {
    block_on(async {
        let vault = SweepVault::new("assets-collect-notes-old-name").await;
        let contents = bytes(64, 63);
        let old_name = format!("{}.docx", digest(&contents));
        vault.aged_entry(&FILES_CLASS, &old_name, &contents);
        let mut conn = acquire(&vault.pool).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(notes_file_block_named_sql(
            &contents, "docx",
        )))
        .execute(&mut *conn)
        .await
        .expect("insert file block");
        drop(conn);

        let in_flight = Arc::new(InFlightAssets::default());
        assert_eq!(
            vault
                .sweep(&in_flight, SystemTime::now() + SWEEP_GRACE * 2, admit_all)
                .await,
            Ok(0),
            "a file whose stem is a referenced digest stays whatever its extension"
        );
        assert_eq!(entries(vault.root(), &FILES_CLASS), vec![old_name]);
    });
}

#[test]
fn assets_sweep_keeps_notes_files_only_page_history_or_undo_state_names() {
    block_on(async {
        let vault = SweepVault::new("assets-collect-notes-history").await;
        let [snapshot, undo, orphan] = [64, 65, 66].map(|seed| bytes(64, seed));
        let name = |contents: &[u8]| format!("{}.pdf", digest(contents));
        for contents in [&snapshot, &undo, &orphan] {
            vault.aged_entry(&FILES_CLASS, &name(contents), contents);
        }
        let mut conn = acquire(&vault.pool).await;
        // The page and author are not under test, so foreign keys are off while both rows are
        // written.
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO notes_page_history_snapshots (
                 id, page_id, parent_type, properties, blocks, reason, created_by,
                 page_created_time, page_last_edited_time, asset_ids
             ) VALUES ('snapshot', 'page', 'workspace', '{{}}', '[]', 'edit', 'user', 't', 't',
                       '[\"notes/files:{}\"]');
             INSERT INTO notes_undo_state (page_id, state_payload)
             VALUES ('page', '{{\"undo\":[{{\"blocks\":[{{\"payload\":{{\"file\":{{
                 \"sha256\":\"{}\",\"ganbaru_asset_path\":\"notes/files/{}.pdf\"}}}}}}]}}]}}');
             PRAGMA foreign_keys = ON;",
            digest(&snapshot),
            digest(&undo),
            digest(&undo)
        )))
        .execute(&mut *conn)
        .await
        .expect("insert snapshot and undo state");
        drop(conn);

        let in_flight = Arc::new(InFlightAssets::default());
        assert_eq!(
            vault
                .sweep(&in_flight, SystemTime::now() + SWEEP_GRACE * 2, admit_all)
                .await,
            Ok(1),
            "only the file nothing names goes"
        );
        let mut kept = vec![name(&snapshot), name(&undo)];
        kept.sort();
        assert_eq!(entries(vault.root(), &FILES_CLASS), kept);
    });
}

/// Lists `bytes` at `path` as an original of `row`.
fn original(path: &Path, bytes: &[u8]) -> AssetOriginal {
    std::fs::write(path, bytes).expect("write the original");
    AssetOriginal {
        path: path.to_path_buf(),
        stamp: FileStamp::read(path).expect("inspect").expect("a file"),
        sha256: digest(bytes),
    }
}

fn track(bytes: &[u8]) -> AssetRef {
    AssetRef::new(
        &TRACK_CLASS,
        digest(bytes),
        "audio/mpeg".to_string(),
        u32::try_from(bytes.len()).expect("asset size"),
    )
    .expect("track reference")
}

/// A device shares the user's own music file without a copy in the vault, and stops when the file
/// no longer has the listed bytes.
#[test]
fn an_original_outside_the_vault_serves_a_bulk_asset_until_it_changes() {
    let directory = TestDirectory::new("assets-original");
    let vault = directory.path().join("vault");
    std::fs::create_dir_all(&vault).expect("create vault");
    let song = directory.path().join("song.mp3");
    let contents = bytes(3000, 9);
    let mut originals = AssetOriginals::default();
    originals.insert("item".to_string(), original(&song, &contents));
    originals.save(directory.path(), "vault").expect("save");
    let store = ContentAddressedStore::new(vault.clone())
        .with_originals(directory.path().to_path_buf(), "vault".to_string());
    let asset = track(&contents);

    assert!(store.holds(&asset).expect("holds"));
    assert_eq!(
        store
            .read_chunk(&asset, 1000, SYNC_ASSET_CHUNK_BYTES)
            .expect("read"),
        contents[1000..]
    );
    assert!(!asset.path(&vault).exists());
    let image = reference(&LARGE_CLASS, &contents);
    assert!(
        !store.holds(&image).expect("holds"),
        "only bulk classes read outside the vault"
    );

    std::fs::write(&song, b"replaced").expect("change the song");
    assert!(!store.holds(&asset).expect("holds"));
}

#[test]
fn the_list_of_originals_survives_a_restart_and_another_version_reads_as_empty() {
    let directory = TestDirectory::new("assets-original-list");
    let config = directory.path();
    let mut originals = AssetOriginals::default();
    originals.insert(
        "item".to_string(),
        original(&config.join("song.mp3"), b"song"),
    );
    assert_eq!(
        AssetOriginals::load(config, "vault"),
        Ok(AssetOriginals::default())
    );
    originals.save(config, "vault").expect("save");
    assert_eq!(AssetOriginals::load(config, "vault"), Ok(originals));
    assert_eq!(
        AssetOriginals::load(config, "other"),
        Ok(AssetOriginals::default())
    );

    let path = config.join("asset-originals").join("vault.json");
    let stored = std::fs::read_to_string(&path).expect("read the list");
    std::fs::write(&path, stored.replace("\"version\":1", "\"version\":2")).expect("change it");
    assert_eq!(
        AssetOriginals::load(config, "vault"),
        Ok(AssetOriginals::default())
    );
}
