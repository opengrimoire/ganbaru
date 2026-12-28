//! Throwaway vaults and folders for tests.

use super::state::{
    canonical_vault_path, database_path, display_name_from_path, ensure_vault_skeleton,
    manifest_path, now_utc, update_app_state_in, write_text_file_atomically,
};
use chrono::SecondsFormat;
use ganbaru_atomic_files::FileAccess;
use ganbaru_sync_network::pairing::random_token;
use ganbaru_sync_replica::backup::{VAULT_APP_MARKER, VAULT_SCHEMA_VERSION, VaultManifest};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static SEQ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn unique_path(suffix: &str) -> PathBuf {
    // Salt paths with process, time, and sequence values so filesystem
    // tests can share this helper without colliding.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut path = std::env::temp_dir();
    path.push(format!("ganbaru-vault-test-{pid}-{nanos}-{seq}-{suffix}"));
    path
}

/// Creates a vault with id `vault_id` in the empty folder `vault_path` and makes it the active
/// vault of device `device_id` in the app config directory `config_dir`. Returns the path of
/// its database, which is created empty and migrates on first open.
pub(crate) fn activate_test_vault(
    config_dir: &Path,
    vault_path: &Path,
    vault_id: &str,
    device_id: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(vault_path).map_err(|e| format!("create test vault: {e}"))?;
    let path = canonical_vault_path(vault_path.to_path_buf())?;
    let manifest = VaultManifest {
        app: VAULT_APP_MARKER.to_string(),
        schema_version: VAULT_SCHEMA_VERSION,
        vault_id: vault_id.to_string(),
        display_name: display_name_from_path(&path),
        created_at: now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        has_data: false,
    };
    ensure_vault_skeleton(&path)?;
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    write_text_file_atomically(&manifest_path(&path), &json, FileAccess::OwnerOnly)?;
    let active = path.to_string_lossy().into_owned();
    update_app_state_in(config_dir, |state| {
        state.device_id = Some(device_id.to_string());
        state.active_vault_path = Some(active);
        Ok(())
    })?;
    Ok(database_path(&path))
}

pub(crate) struct TestDirectory(PathBuf);

impl TestDirectory {
    pub(crate) fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru-transport-{label}-{}",
            random_token("test").expect("random test directory")
        ));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
