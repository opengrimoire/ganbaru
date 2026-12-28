//! Which events make the next connection run the full checks again.
//!
//! Invalidation points:
//!
//! - The exclusive connection gate, which vault selection, restore, replacement, snapshot copies,
//!   and moves all take.
//! - A write of another active path to the device state.
//! - A full check anywhere that rejects the vault, finds none, or finds another one.
//!
//! State that a remembered vault does not read again, and what enforces it meanwhile:
//!
//! - The selected path in the device state file: only this process writes it, and a write of
//!   another path invalidates.
//! - The folder, its marker, and symlinked entries: a full check at most [`RECHECK_AFTER`] old,
//!   the observer and every command that receives the folder or the id run one, and the open pool
//!   keeps the files it opened.
//! - The vault lock: asked from the held handle, without opening the file again.
//! - The interrupted reset or restore and the lost database: checked before a pool opens, and a
//!   remembered vault answers only with a pool that is still open.

use super::*;
use std::fs;

struct Fixture {
    folder: PathBuf,
    config: PathBuf,
    root: PathBuf,
    resolved: ResolvedVault,
    lock: VaultLockRegistry,
    registry: DatabaseState,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "ganbaru-resolved-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config = folder.join("config");
        fs::create_dir_all(&config).unwrap();
        let database = vault::test_support::activate_test_vault(
            &config,
            &folder.join("one"),
            "vault-one",
            "device",
        )
        .unwrap();
        Self {
            root: database.parent().unwrap().to_path_buf(),
            folder,
            config,
            resolved: ResolvedVault::new(),
            lock: VaultLockRegistry::new(),
            registry: DatabaseState::default(),
        }
    }

    async fn open(&self) -> Result<String, String> {
        self.resolved
            .open(&self.lock, &self.registry, &self.config)
            .await
            .map(|active| active.vault_id)
    }

    /// Moves the vault folder away, so any check that reads it fails.
    fn hide(&self) {
        fs::rename(&self.root, self.folder.join("hidden")).unwrap();
    }

    fn check(&self) -> Result<(), String> {
        vault::active_vault_checked_by(&self.resolved, &self.config).map(|_| ())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.lock.release();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn a_resolved_vault_answers_without_the_filesystem() {
    let fixture = Fixture::new("hit");
    assert_eq!(fixture.open().await.unwrap(), "vault-one");
    // The first open migrates, which can outlast the recheck bound on a loaded machine.
    fixture.check().unwrap();
    fixture.hide();
    for _ in 0..3 {
        assert_eq!(fixture.open().await.unwrap(), "vault-one");
    }
    fixture.registry.close_all().await.unwrap();
}

#[tokio::test]
async fn every_invalidation_point_runs_the_checks_again() {
    type Change = fn(&Fixture);
    let changes: [(&str, Change); 4] = [
        ("exclusive gate", |fixture| fixture.resolved.invalidate()),
        ("failed check elsewhere", |fixture| {
            assert!(fixture.check().is_err());
        }),
        ("lock released", |fixture| fixture.lock.release()),
        ("expired check", |fixture| {
            let mut slot = fixture.resolved.slot();
            let entry = slot.entry.as_mut().unwrap();
            entry.checked_at = entry.checked_at.checked_sub(RECHECK_AFTER).unwrap();
        }),
    ];
    for (name, change) in changes {
        let fixture = Fixture::new("invalidated");
        fixture.open().await.unwrap();
        fixture.check().unwrap();
        fixture.hide();
        change(&fixture);
        assert!(fixture.open().await.is_err(), "{name}");
        fixture.registry.close_all().await.unwrap();
    }

    let fixture = Fixture::new("closed-pool");
    fixture.open().await.unwrap();
    fixture.registry.close_all().await.unwrap();
    fixture.hide();
    assert!(fixture.open().await.is_err(), "closed pool");
}

#[tokio::test]
async fn switching_vaults_resolves_the_new_vault() {
    let fixture = Fixture::new("switch");
    fixture.open().await.unwrap();
    let before = resolved_vault().generation();
    vault::test_support::activate_test_vault(
        &fixture.config,
        &fixture.folder.join("two"),
        "vault-two",
        "device",
    )
    .unwrap();
    assert!(
        resolved_vault().generation() > before,
        "writing another active path invalidates the process vault"
    );
    // This fixture's own resolution learns of it from the next full check, as after any change
    // made outside the app.
    fixture.check().unwrap();
    assert_eq!(fixture.open().await.unwrap(), "vault-two");
    fixture.registry.close_all().await.unwrap();
}

#[tokio::test]
async fn taking_the_exclusive_gate_invalidates_the_process_vault() {
    let before = resolved_vault().generation();
    drop(crate::db::begin_vault_exclusive().await);
    assert!(resolved_vault().generation() > before);
}

#[tokio::test]
async fn another_config_directory_never_reads_a_resolved_vault() {
    let fixture = Fixture::new("config");
    fixture.open().await.unwrap();
    let other = fixture.folder.join("other-config");
    fs::create_dir_all(&other).unwrap();
    assert!(
        fixture
            .resolved
            .open(&fixture.lock, &fixture.registry, &other)
            .await
            .is_err()
    );
    fixture.registry.close_all().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_planted_symlink_found_by_any_check_rejects_the_next_connection() {
    let fixture = Fixture::new("symlink");
    fixture.open().await.unwrap();
    let marker = fixture.root.join("vault.json");
    let moved = fixture.folder.join("moved.json");
    fs::rename(&marker, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &marker).unwrap();
    assert!(fixture.check().is_err());
    assert!(fixture.open().await.is_err());
    fixture.registry.close_all().await.unwrap();
}

#[test]
fn a_check_of_the_same_vault_extends_it_and_a_late_record_is_refused() {
    let resolved = ResolvedVault::new();
    let entry = || Entry {
        config_dir: PathBuf::from("/config"),
        root: PathBuf::from("/vault"),
        vault_id: "vault-one".to_string(),
        checked_at: Instant::now(),
    };
    let generation = resolved.generation();
    resolved.invalidate();
    resolved.record(generation, entry());
    let now = Instant::now();
    assert!(
        resolved.current(Path::new("/config"), now).is_none(),
        "a check from before a vault change is not remembered"
    );
    resolved.record(resolved.generation(), entry());
    let later = now + RECHECK_AFTER;
    assert!(
        resolved
            .current(Path::new("/config"), later + RECHECK_AFTER)
            .is_none()
    );
    let manifest = VaultManifest {
        app: String::new(),
        schema_version: 1,
        vault_id: "vault-one".to_string(),
        display_name: String::new(),
        created_at: String::new(),
        has_data: true,
    };
    resolved.observe(
        Path::new("/config"),
        later,
        Some((Path::new("/vault"), &manifest)),
    );
    assert!(
        resolved
            .current(Path::new("/config"), later + RECHECK_AFTER / 2)
            .is_some()
    );
    resolved.observe(
        Path::new("/config"),
        later,
        Some((Path::new("/elsewhere"), &manifest)),
    );
    assert!(resolved.current(Path::new("/config"), later).is_none());
}
