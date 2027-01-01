//! The private keys of this app, in credential entries that no other Ganbaru app reads.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_people::keys::PersonKeyStore;
use ganbaru_sync_network::pairing::IdentityKeyStore;
use ganbaru_sync_replica::writer::{SyncKey, SyncKeyStore, key_reference};
use ganbaru_vault::ensure_device_id_in;
use std::path::PathBuf;
use std::sync::Arc;

const PERSON_SERVICE: &str = "org.opengrimoire.ganbaru.gpui.contacts";
const IDENTITY_SERVICE: &str = "org.opengrimoire.ganbaru.gpui.sync-network";
const SYNC_SERVICE: &str = "org.opengrimoire.ganbaru.gpui.sync";

/// The stores of the person, network, and sync keys.
pub struct KeyStores {
    pub person: Arc<dyn PersonKeyStore>,
    pub identity: Arc<dyn IdentityKeyStore>,
    pub sync: Arc<dyn SyncKeyStore>,
}

impl KeyStores {
    /// Keys in the credential store of the operating system. `config_dir` names the device that
    /// the sync keys belong to.
    pub fn of_the_system(config_dir: PathBuf) -> Self {
        Self {
            person: Arc::new(PersonKeys),
            identity: Arc::new(IdentityKeys),
            sync: Arc::new(SyncKeys { config_dir }),
        }
    }
}

/// One credential entry with a binary secret.
struct Secret {
    service: &'static str,
    reference: String,
}

impl Secret {
    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(self.service, &self.reference)
            .map_err(|error| format!("open the credential store: {error}"))
    }

    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        match self.entry()?.get_password() {
            Ok(encoded) => URL_SAFE_NO_PAD
                .decode(encoded)
                .map(Some)
                .map_err(|error| format!("decode a stored key: {error}")),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("read a stored key: {error}")),
        }
    }

    fn write(&self, secret: &[u8]) -> Result<(), String> {
        self.entry()?
            .set_password(&URL_SAFE_NO_PAD.encode(secret))
            .map_err(|error| format!("store a key: {error}"))
    }

    fn remove(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("remove a stored key: {error}")),
        }
    }
}

struct PersonKeys;

fn person_secret(vault_id: &str) -> Secret {
    Secret {
        service: PERSON_SERVICE,
        reference: format!("person-key:{vault_id}"),
    }
}

impl PersonKeyStore for PersonKeys {
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        person_secret(vault_id).read()
    }

    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        person_secret(vault_id).write(pkcs8)
    }

    fn remove(&self, vault_id: &str) -> Result<(), String> {
        person_secret(vault_id).remove()
    }
}

struct IdentityKeys;

fn identity_secret(device_id: &str) -> Secret {
    Secret {
        service: IDENTITY_SERVICE,
        reference: format!("device-key:{device_id}"),
    }
}

impl IdentityKeyStore for IdentityKeys {
    fn read(&self, device_id: &str) -> Result<Option<Vec<u8>>, String> {
        identity_secret(device_id).read()
    }

    fn write(&self, device_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        identity_secret(device_id).write(pkcs8)
    }

    fn remove(&self, device_id: &str) -> Result<(), String> {
        identity_secret(device_id).remove()
    }
}

struct SyncKeys {
    config_dir: PathBuf,
}

impl SyncKeys {
    /// Reads the device id for each call, because a new pairing identity replaces it.
    fn secret(&self, vault_id: &str, key: SyncKey) -> Result<Secret, String> {
        Ok(Secret {
            service: SYNC_SERVICE,
            reference: key_reference(&ensure_device_id_in(&self.config_dir)?, vault_id, key),
        })
    }
}

impl SyncKeyStore for SyncKeys {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String> {
        self.secret(vault_id, key)?.read()
    }

    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String> {
        self.secret(vault_id, key)?.write(secret)
    }

    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String> {
        self.secret(vault_id, key)?.remove()
    }
}
