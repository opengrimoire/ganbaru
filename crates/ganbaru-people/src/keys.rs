//! Where a device keeps its copy of the person key of each vault: the operating-system keyring on
//! desktop, and files sealed with the platform key on mobile.

#[cfg(desktop)]
use base64::Engine;
#[cfg(desktop)]
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
#[cfg(any(mobile, test, feature = "test-support"))]
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
#[cfg(any(mobile, test, feature = "test-support"))]
use ganbaru_sync_network::key_wrap::{self, KeyWrapper};
#[cfg(any(mobile, test, feature = "test-support"))]
use std::path::{Path, PathBuf};
#[cfg(any(mobile, test, feature = "test-support"))]
use std::sync::Arc;

#[cfg(desktop)]
const KEYRING_SERVICE: &str = "org.opengrimoire.ganbaru.contacts";
const KEY_REFERENCE_PREFIX: &str = "person-key:";

/// The device-local store of person keys, one copy for each vault. Its calls block.
pub trait PersonKeyStore: Send + Sync {
    /// The key copy of the vault `vault_id`, or `None` when this device holds none.
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String>;
    /// Stores the key copy `pkcs8` of the vault `vault_id`.
    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String>;
    /// Removes the key copy of the vault `vault_id`. A missing copy is not an error.
    fn remove(&self, vault_id: &str) -> Result<(), String>;
}

fn key_reference(vault_id: &str) -> String {
    format!("{KEY_REFERENCE_PREFIX}{vault_id}")
}

/// Person keys in the operating-system keyring.
#[cfg(desktop)]
pub struct KeyringPersonKeys;

#[cfg(desktop)]
impl KeyringPersonKeys {
    fn entry(vault_id: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(KEYRING_SERVICE, &key_reference(vault_id))
            .map_err(|error| format!("open person key store: {error}"))
    }
}

#[cfg(desktop)]
impl PersonKeyStore for KeyringPersonKeys {
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        match Self::entry(vault_id)?.get_password() {
            Ok(encoded) => URL_SAFE_NO_PAD
                .decode(encoded)
                .map(Some)
                .map_err(|error| format!("decode stored person key: {error}")),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("read person key: {error}")),
        }
    }

    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        Self::entry(vault_id)?
            .set_password(&URL_SAFE_NO_PAD.encode(pkcs8))
            .map_err(|error| format!("store person key: {error}"))
    }

    fn remove(&self, vault_id: &str) -> Result<(), String> {
        match Self::entry(vault_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("remove person key: {error}")),
        }
    }
}

/// Person keys in files of the app config directory, sealed with the platform key.
#[cfg(any(mobile, test, feature = "test-support"))]
pub struct SealedPersonKeys {
    config_dir: PathBuf,
    wrapper: Arc<dyn KeyWrapper>,
}

#[cfg(any(mobile, test, feature = "test-support"))]
impl SealedPersonKeys {
    /// The key files under the app config directory `config_dir`, sealed by `wrapper`.
    pub fn new(config_dir: PathBuf, wrapper: Arc<dyn KeyWrapper>) -> Self {
        Self {
            config_dir,
            wrapper,
        }
    }
}

#[cfg(any(mobile, test, feature = "test-support"))]
impl PersonKeyStore for SealedPersonKeys {
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        let path = person_key_path_in(&self.config_dir, vault_id);
        read_key_file(self.wrapper.as_ref(), &path, vault_id)
    }

    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        let path = person_key_path_in(&self.config_dir, vault_id);
        write_key_file(self.wrapper.as_ref(), &path, vault_id, pkcs8)
    }

    fn remove(&self, vault_id: &str) -> Result<(), String> {
        key_wrap::remove_key_file(&person_key_path_in(&self.config_dir, vault_id))
            .map_err(|error| format!("remove person key: {error}"))
    }
}

/// The file that holds the device-local person key copy of `vault_id` on Android, inside the
/// app config directory `config_dir`.
#[cfg(any(mobile, test, feature = "test-support"))]
pub fn person_key_path_in(config_dir: &Path, vault_id: &str) -> PathBuf {
    config_dir
        .join(ganbaru_vault::key_protection::PERSON_KEY_DIRECTORY)
        .join(format!("{}.key", key_reference(vault_id).replace(':', "-")))
}

/// The person key of `vault_id` sealed in the file at `path` when it matches `public_key`. It
/// reads no vault database, so it is usable while the vault is quiesced.
#[cfg(any(mobile, test, feature = "test-support"))]
pub fn person_key_file_matching(
    wrapper: &dyn KeyWrapper,
    path: &Path,
    vault_id: &str,
    public_key: &PersonPublicKey,
) -> Result<Option<PersonKeyPair>, String> {
    Ok(read_key_file(wrapper, path, vault_id)?
        .and_then(|bytes| PersonKeyPair::from_pkcs8(&bytes).ok())
        .filter(|key| key.public_key() == *public_key))
}

/// The person key of `vault_id` sealed in the file at `path`, sealed with the vault's platform
/// key.
#[cfg(any(mobile, test, feature = "test-support"))]
fn read_key_file(
    wrapper: &dyn KeyWrapper,
    path: &Path,
    vault_id: &str,
) -> Result<Option<Vec<u8>>, String> {
    key_wrap::read_protected_file(
        wrapper,
        &key_wrap::vault_keys_alias(vault_id),
        &key_reference(vault_id),
        path,
    )
    .map_err(|error| format!("read person key: {error}"))
}

/// Seals the person key `pkcs8` of `vault_id` into the file at `path`.
#[cfg(any(mobile, test, feature = "test-support"))]
pub fn write_key_file(
    wrapper: &dyn KeyWrapper,
    path: &Path,
    vault_id: &str,
    pkcs8: &[u8],
) -> Result<(), String> {
    key_wrap::write_protected_file(
        wrapper,
        &key_wrap::vault_keys_alias(vault_id),
        &key_reference(vault_id),
        path,
        pkcs8,
    )
    .map_err(|error| format!("store person key: {error}"))
}
