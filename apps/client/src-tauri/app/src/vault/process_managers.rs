//! The pairing manager and managed write fence one process shares between the app runtime and
//! headless sync passes.

use super::key_protection::{self, KeyProtection, PlatformKey};
use super::write_fence::VaultWriteFence;
use ganbaru_sync_network::key_wrap::KeyWrapper;
use ganbaru_sync_network::pairing::PairingManager;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One pairing manager and one managed write fence for a process. The pairing manager saves its
/// whole in-memory state, so the Tauri runtime and the headless sync host hold clones of the same
/// instance: a write through one is visible to the other and never overwritten by a stale copy.
/// The shared fence lets a vault replacement drain the managed writes of a headless pass too.
#[derive(Clone)]
pub(crate) struct ProcessManagers {
    pairing: PairingManager,
    write_fence: VaultWriteFence,
    /// The platform key that seals this device's private key files, tracking lost keys.
    key_protection: Arc<KeyProtection>,
    /// Serializes loads, so two callers never both read the state files.
    loading: Arc<Mutex<()>>,
}

impl ProcessManagers {
    /// Managers whose private key files `key_wrapper` seals.
    pub(crate) fn with_key_wrapper(key_wrapper: Arc<dyn KeyWrapper>) -> Self {
        Self {
            pairing: PairingManager::default(),
            write_fence: VaultWriteFence::default(),
            key_protection: Arc::new(KeyProtection::new(key_wrapper)),
            loading: Arc::default(),
        }
    }

    /// Managers whose private key files the stand-in every test shares seals.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self::with_key_wrapper(key_protection::test_wrapper())
    }

    pub(crate) fn pairing(&self) -> &PairingManager {
        &self.pairing
    }

    /// The managed write fence of this process.
    pub(crate) fn write_fence(&self) -> &VaultWriteFence {
        &self.write_fence
    }

    /// The platform key that seals this device's private key files.
    pub(crate) fn key_wrapper(&self) -> Arc<dyn KeyWrapper> {
        self.key_protection.clone()
    }

    /// The same platform key wrapper with the record of keys found lost.
    pub(crate) fn key_protection(&self) -> Arc<KeyProtection> {
        self.key_protection.clone()
    }

    /// Loads pairing state from the app config directory `config_dir` unless this process
    /// already loaded it or turned pairing off. A loaded state is kept: every write goes through
    /// it, so the file holds nothing newer. The sync network key is kept in a sealed file, and key
    /// files found unsealed remove the device from sync; see
    /// [`key_protection::remove_unprotected_keys`]. The device id the pairing
    /// identity settles on is recorded in app state before this returns.
    pub(crate) fn load_pairing(&self, config_dir: &Path) -> Result<(), String> {
        let _loading = self.lock_loading()?;
        if self.pairing.is_loaded()? {
            // An earlier load may have settled on an identity that app state could not record.
            // With pairing off there is none to record, and app state keeps its id.
            return match self.pairing.device_id() {
                Ok(device_id) => super::record_device_id_in(config_dir, &device_id),
                Err(_) => Ok(()),
            };
        }
        self.pairing
            .set_identity_key_store(Arc::new(key_protection::identity_key_store(
                config_dir,
                self.key_wrapper(),
            )))?;
        self.pairing.set_identity_replacement_guard(
            super::identity_guard::identity_replacement_guard(config_dir),
        )?;
        self.pairing.initialize(config_dir.to_path_buf())?;
        key_protection::remove_unprotected_keys(config_dir, &self.pairing);
        let device_id = self.pairing.replace_lost_identity()?;
        super::record_device_id_in(config_dir, &device_id)
    }

    fn lock_loading(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.loading
            .lock()
            .map_err(|_| "process manager load lock is unavailable".to_string())
    }
}

/// The managers of this process, shared by the mobile runtime and headless sync passes.
#[cfg_attr(not(mobile), allow(dead_code))]
pub(crate) fn process_managers() -> &'static ProcessManagers {
    static MANAGERS: std::sync::OnceLock<ProcessManagers> = std::sync::OnceLock::new();
    MANAGERS.get_or_init(|| ProcessManagers::with_key_wrapper(Arc::new(PlatformKey)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::test_support::TestDirectory;
    use ganbaru_sync_network::key_wrap::TestKeyWrapper;

    #[test]
    fn a_loaded_pairing_still_records_the_id_app_state_missed() {
        let config = TestDirectory::new("loaded-record");
        let managers = ProcessManagers::with_key_wrapper(Arc::new(TestKeyWrapper::default()));
        managers.load_pairing(config.path()).expect("load pairing");
        let device_id = managers.pairing().device_id().expect("device id");
        crate::vault::update_app_state_in(config.path(), |state| {
            state.device_id = Some("d-stale".to_string());
            Ok(())
        })
        .expect("leave a stale id");
        managers.load_pairing(config.path()).expect("load again");
        assert_eq!(
            crate::vault::ensure_device_id_in(config.path()).expect("device id"),
            device_id
        );
    }

    #[test]
    fn a_device_with_pairing_off_keeps_the_id_in_app_state() {
        let config = TestDirectory::new("disabled-record");
        let managers = ProcessManagers::with_key_wrapper(Arc::new(TestKeyWrapper::default()));
        managers
            .pairing()
            .disable("unreadable".to_string())
            .expect("turn pairing off");
        crate::vault::record_device_id_in(config.path(), "d-kept").expect("record id");
        managers.load_pairing(config.path()).expect("load pairing");
        assert_eq!(
            crate::vault::ensure_device_id_in(config.path()).expect("device id"),
            "d-kept"
        );
    }
}
