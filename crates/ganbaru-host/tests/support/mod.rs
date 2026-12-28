//! A temporary device for the host tests.

use ganbaru_people::keys::PersonKeyStore;
use ganbaru_vault::test_support::{activate_test_vault, unique_path};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const VAULT_ID: &str = "headless-vault";
pub const DATABASE_URL: &str = "sqlite:ganbaru.sqlite";

/// The person keys of a test process, so that a test never reaches the operating-system keyring.
#[derive(Default)]
pub struct MemoryPersonKeys(Mutex<HashMap<String, Vec<u8>>>);

impl PersonKeyStore for MemoryPersonKeys {
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().expect("person keys").get(vault_id).cloned())
    }

    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        let mut keys = self.0.lock().expect("person keys");
        keys.insert(vault_id.to_string(), pkcs8.to_vec());
        Ok(())
    }

    fn remove(&self, vault_id: &str) -> Result<(), String> {
        self.0.lock().expect("person keys").remove(vault_id);
        Ok(())
    }
}

/// A device whose config directory and active vault are temporary folders, removed on drop.
pub struct TemporaryDevice {
    pub config_dir: PathBuf,
    pub keys: Arc<MemoryPersonKeys>,
}

impl TemporaryDevice {
    pub fn new() -> Self {
        let config_dir = unique_path("headless-host");
        activate_test_vault(&config_dir, &config_dir.join("vault"), VAULT_ID, "device")
            .expect("activate the temporary vault");
        Self {
            config_dir,
            keys: Arc::default(),
        }
    }
}

impl Drop for TemporaryDevice {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.config_dir);
    }
}
