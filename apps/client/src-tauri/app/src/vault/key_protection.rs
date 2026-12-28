//! Protection of the private key files a mobile device keeps in its app config directory: the
//! platform key that seals them (an Android Keystore key reached over JNI), the startup removal
//! of key files found unsealed, and the recovery once sealed keys can no longer be opened.
//! Desktop keeps the same keys in the operating-system keyring instead.
//!
//! Losing protected keys is never repaired in place. An enrolled device first leaves sync with
//! [`RemovalReason::KeyProtectionLost`]; then the key files sealed with the lost platform key and
//! that key itself go, and the keys are created again. A removed device replaces a lost
//! sync network key with a fresh identity on its own.

use ganbaru_sync_network::key_wrap::WrapError;
use ganbaru_sync_network::key_wrap::{self, KeyWrapper, ProtectedIdentityKeyStore};
use ganbaru_sync_network::pairing::{PairingManager, RemovalReason};
use ganbaru_sync_replica::service::SYNC_DIRECTORY;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Directory under the app config directory that holds the sealed person key copies on mobile.
pub(crate) const PERSON_KEY_DIRECTORY: &str = "contacts";
/// Directory under the app config directory that holds the sealed sync network TLS key.
const NETWORK_KEY_DIRECTORY: &str = "sync-network";

/// Directories under the app config directory that hold sealed private key files: the sync
/// keys, the person key, and the sync network key.
const KEY_DIRECTORIES: [&str; 3] = [SYNC_DIRECTORY, PERSON_KEY_DIRECTORY, NETWORK_KEY_DIRECTORY];

/// Directories under the app config directory that hold the key files a vault's platform key
/// seals: the sync keys and the person key.
#[cfg(any(mobile, test))]
const VAULT_KEY_DIRECTORIES: [&str; 2] = [SYNC_DIRECTORY, PERSON_KEY_DIRECTORY];

/// Platform key alias the health probe seals with and forgets again.
const PROBE_ALIAS: &str = "ganbaru-key-probe";
/// Key reference the health probe binds its envelope to.
#[cfg(any(mobile, test))]
const PROBE_REFERENCE: &str = "key-probe";

/// The platform key wrapper of this build: the Android Keystore on Android, a shared in-memory
/// stand-in in tests, and none elsewhere, where every seal fails as unavailable.
#[cfg_attr(not(any(mobile, test)), allow(dead_code))]
pub(crate) fn platform_wrapper() -> Arc<dyn KeyWrapper> {
    #[cfg(test)]
    {
        test_wrapper()
    }
    #[cfg(all(not(test), target_os = "android"))]
    {
        Arc::new(android::AndroidKeystore)
    }
    #[cfg(not(any(test, target_os = "android")))]
    {
        Arc::new(NoPlatformKey)
    }
}

/// The platform key stand-in every test process shares, so stores opened again read what an
/// earlier one sealed.
#[cfg(test)]
pub(crate) fn test_wrapper() -> Arc<key_wrap::TestKeyWrapper> {
    static WRAPPER: std::sync::LazyLock<Arc<key_wrap::TestKeyWrapper>> =
        std::sync::LazyLock::new(|| Arc::new(key_wrap::TestKeyWrapper::default()));
    WRAPPER.clone()
}

/// The wrapper of builds without a platform key store; nothing it would seal is ever written.
#[cfg(not(any(test, target_os = "android")))]
#[cfg_attr(not(mobile), allow(dead_code))]
struct NoPlatformKey;

#[cfg(not(any(test, target_os = "android")))]
impl KeyWrapper for NoPlatformKey {
    fn wrap(&self, _alias: &str, _aad: &[u8], _plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
        Err(WrapError::Unavailable(
            "this platform has no key store for protected key files".to_string(),
        ))
    }

    fn unwrap(&self, _alias: &str, _aad: &[u8], _sealed: &[u8]) -> Result<Vec<u8>, WrapError> {
        Err(WrapError::Unavailable(
            "this platform has no key store for protected key files".to_string(),
        ))
    }

    fn forget(&self, _alias: &str) -> Result<(), WrapError> {
        Ok(())
    }
}

/// Where the sync network TLS key of this device is sealed, inside the app config directory
/// `config_dir`.
#[cfg_attr(not(any(mobile, test)), allow(dead_code))]
pub(crate) fn identity_key_store(
    config_dir: &Path,
    wrapper: Arc<dyn KeyWrapper>,
) -> ProtectedIdentityKeyStore {
    ProtectedIdentityKeyStore::new(config_dir.join(NETWORK_KEY_DIRECTORY), wrapper)
}

/// The platform key wrapper every key file of the process goes through. It records each key
/// reference [`key_wrap::open`] reports as lost, by alias, which is the only signal that starts
/// a recovery: error text can carry messages from a remote hub, so it never decides that keys
/// are lost. A reference leaves the record once its key seals or opens again or its file is
/// removed, so a loss already repaired (a replaced sync network identity, a platform key the store
/// generated again) never removes a device from sync later. An alias counts as lost while any of its
/// references does, so a healthy key under one alias never clears a damaged key under the same
/// alias. The health probe's alias is never recorded.
pub(crate) struct KeyProtection {
    inner: Arc<dyn KeyWrapper>,
    lost: Mutex<BTreeMap<String, BTreeSet<String>>>,
}

#[cfg_attr(not(any(mobile, test)), allow(dead_code))]
impl KeyProtection {
    pub(crate) fn new(inner: Arc<dyn KeyWrapper>) -> Self {
        Self {
            inner,
            lost: Mutex::default(),
        }
    }

    /// The aliases with a key reported lost since the last call, in alias order.
    pub(crate) fn take_lost(&self) -> Vec<String> {
        match self.lost.lock() {
            Ok(mut lost) => std::mem::take(&mut *lost).into_keys().collect(),
            Err(_) => Vec::new(),
        }
    }
}

impl KeyWrapper for KeyProtection {
    fn wrap(&self, alias: &str, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
        self.inner.wrap(alias, aad, plaintext)
    }

    fn unwrap(&self, alias: &str, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, WrapError> {
        self.inner.unwrap(alias, aad, sealed)
    }

    fn forget(&self, alias: &str) -> Result<(), WrapError> {
        self.inner.forget(alias)
    }

    fn note_lost(&self, alias: &str, reference: &str) {
        self.inner.note_lost(alias, reference);
        if alias == PROBE_ALIAS {
            return;
        }
        if let Ok(mut lost) = self.lost.lock() {
            lost.entry(alias.to_string())
                .or_default()
                .insert(reference.to_string());
        }
    }

    fn note_recovered(&self, alias: &str, reference: &str) {
        self.inner.note_recovered(alias, reference);
        if let Ok(mut lost) = self.lost.lock()
            && let Some(references) = lost.get_mut(alias)
        {
            references.remove(reference);
            if references.is_empty() {
                lost.remove(alias);
            }
        }
    }
}

/// Deletes every private key file in the app config directory `config_dir` that is not sealed,
/// such as one an older build wrote in plaintext. An enrolled device leaves sync durably first, because
/// a key that sat in plaintext may have been copied; if leaving fails the files stay, so the
/// next start leaves sync and deletes again. Failures are logged.
#[cfg_attr(not(any(mobile, test)), allow(dead_code))]
pub(crate) fn remove_unprotected_keys(config_dir: &Path, pairing: &PairingManager) {
    let mut found = Vec::new();
    for directory in KEY_DIRECTORIES {
        match key_wrap::unprotected_key_files(&config_dir.join(directory)) {
            Ok(paths) => found.extend(paths),
            Err(error) => eprintln!("key protection: {error}"),
        }
    }
    if found.is_empty() {
        return;
    }
    match pairing.has_enrollments() {
        Ok(false) => {}
        Ok(true) => {
            if let Err(error) = pairing.leave_for(RemovalReason::KeyProtectionLost) {
                eprintln!("key protection: leave sync before removing unsealed keys: {error}");
                return;
            }
            eprintln!("key protection: left sync because private key files were not sealed");
        }
        Err(error) => {
            eprintln!("key protection: {error}");
            return;
        }
    }
    let network_keys = config_dir.join(NETWORK_KEY_DIRECTORY);
    let mut removed = 0_usize;
    let mut network_key_removed = false;
    for path in found {
        match key_wrap::remove_key_file(&path) {
            Ok(()) => {
                removed += 1;
                network_key_removed |= path.parent() == Some(network_keys.as_path());
            }
            Err(error) => eprintln!("key protection: {error}"),
        }
    }
    eprintln!("key protection: removed {removed} private key files that were not sealed");
    if network_key_removed && let Err(error) = pairing.forget_cached_identity_key() {
        eprintln!("key protection: {error}");
    }
}

/// Whether the platform key store seals and opens again right now, checked with a throwaway
/// key. A store that fails the probe is unavailable, which is no proof of a lost key.
#[cfg(any(mobile, test))]
fn key_store_is_healthy(wrapper: &dyn KeyWrapper) -> bool {
    let probe = b"key protection probe";
    let healthy = key_wrap::seal(wrapper, PROBE_ALIAS, PROBE_REFERENCE, probe)
        .and_then(|envelope| key_wrap::open(wrapper, PROBE_ALIAS, PROBE_REFERENCE, &envelope))
        .is_ok_and(|opened| opened == probe);
    if let Err(error) = wrapper.forget(PROBE_ALIAS) {
        eprintln!("key protection: forget the probe key: {error:?}");
    }
    healthy
}

/// Whether the key file stem `stem` holds a key of `vault_id`, sealed with its vault alias. A stem
/// is `{kind}-{vault}`, or `{kind}-{vault}-{device}` for a key that belongs to a device id of this
/// installation, and must match whole, so the key of a vault whose ID extends `vault_id` with
/// `-...` never matches. Writer and admin keys have no files: they derive from the device root. A
/// vault ID the identifier rules refuse matches nothing.
#[cfg(any(mobile, test))]
fn is_vault_key_file(stem: &str, vault_id: &str) -> bool {
    if ganbaru_sync_network::protocol::validate_identifier("vault id", vault_id).is_err() {
        return false;
    }
    let of_vault = ["recovery-seed", "person-key"]
        .iter()
        .any(|kind| stem == format!("{kind}-{vault_id}"));
    let of_device = ["device-root", "device-key", "device-encryption-key"]
        .iter()
        .any(|kind| {
            stem.strip_prefix(&format!("{kind}-{vault_id}-"))
                .is_some_and(ganbaru_sync_contracts::is_derived_device_id)
        });
    of_vault || of_device
}

/// Whether a lost alias in `lost` held keys the device's enrollments depend on: its own sync network key,
/// or the keys of a vault it is enrolled for. The keys of a vault no enrollment uses go without
/// leaving sync.
#[cfg(any(mobile, test))]
fn loses_enrollment(
    pairing: &PairingManager,
    lost: &[String],
    network_alias: &str,
    vault_prefix: &str,
) -> Result<bool, String> {
    for alias in lost {
        if alias == network_alias {
            return Ok(true);
        }
        if let Some(vault_id) = alias.strip_prefix(vault_prefix)
            && pairing.is_enrolled_for(vault_id)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Recovers from the platform key aliases in `lost`, whose sealed key files can no longer be
/// opened. Nothing happens unless a probe shows the key store working, so an unavailable store
/// is retried later instead of read as a loss. An enrolled device leaves sync durably before any file
/// goes, but only when it lost its sync network key or the keys of a vault it is enrolled for. Then
/// each lost vault alias loses that vault's key files and its platform key, and a
/// lost sync network key of a device that was enrolled loses its file, cached copy, and platform key;
/// a removed device replaces its sync network identity at the next start instead, once every vault
/// releases it. Key files of other vaults stay. An active snapshot transfer keeps the device enrolled and its
/// keys in place until it finishes; the next pass that fails to open a key tries again.
#[cfg(any(mobile, test))]
pub(crate) fn recover_after_key_loss(
    config_dir: &Path,
    pairing: &PairingManager,
    wrapper: &dyn KeyWrapper,
    lost: &[String],
) -> Result<(), String> {
    if lost.is_empty() {
        return Ok(());
    }
    if !key_store_is_healthy(wrapper) {
        return Err("the key store failed a health check; keys are kept for a later pass".into());
    }
    let enrolled = pairing.has_enrollments()?;
    let device_id = pairing.device_id()?;
    let network_alias = key_wrap::network_key_alias(&device_id);
    let vault_prefix = key_wrap::vault_keys_alias("");
    if enrolled && loses_enrollment(pairing, lost, &network_alias, &vault_prefix)? {
        pairing
            .leave_for(RemovalReason::KeyProtectionLost)
            .map_err(|error| format!("leave sync after losing protected keys: {error}"))?;
        eprintln!("key protection: left sync because protected keys can no longer be opened");
    }
    for alias in lost {
        if *alias == network_alias {
            if !enrolled {
                continue;
            }
            let stem = format!("sync-network-key-{device_id}");
            key_wrap::remove_key_files_where(&config_dir.join(NETWORK_KEY_DIRECTORY), |name| {
                name == stem
            })?;
            pairing.forget_cached_identity_key()?;
        } else if let Some(vault_id) = alias.strip_prefix(&vault_prefix) {
            for directory in VAULT_KEY_DIRECTORIES {
                key_wrap::remove_key_files_where(&config_dir.join(directory), |name| {
                    is_vault_key_file(name, vault_id)
                })?;
            }
        } else {
            continue;
        }
        // The files it sealed are gone, so the platform key protects nothing.
        if let Err(error) = wrapper.forget(alias) {
            eprintln!("key protection: forget a platform key: {error:?}");
        }
    }
    Ok(())
}

/// The Android Keystore reached through the `SyncKeystore` Kotlin object the background sync
/// plugin registers. Registration happens once per process, from the plugin or the worker,
/// before Rust needs a key; until then every call is unavailable.
#[cfg(target_os = "android")]
pub(crate) mod android {
    use ganbaru_sync_network::key_wrap::{self, KeyWrapper, WrapError};
    use std::sync::OnceLock;
    use tauri::wry::prelude::jni;

    /// Status byte the Kotlin bridge prefixes to each result.
    const STATUS_OK: u8 = 0;
    const STATUS_UNAVAILABLE: u8 = 1;
    const STATUS_INVALIDATED: u8 = 2;
    /// Longest diagnostic text the bridge returns with a failure status.
    const MAX_DETAIL_BYTES: usize = 256;
    /// Local references one call creates: the alias, two byte arrays, and the result.
    const LOCAL_FRAME_CAPACITY: i32 = 8;
    const WRAP_SIGNATURE: &str = "(Ljava/lang/String;[B[B)[B";
    const FORGET_SIGNATURE: &str = "(Ljava/lang/String;)[B";

    struct Bridge {
        vm: jni::JavaVM,
        keystore: jni::objects::GlobalRef,
    }

    static BRIDGE: OnceLock<Bridge> = OnceLock::new();

    /// Keeps the Java VM and a global reference to the Kotlin `SyncKeystore` object. A second
    /// registration keeps the first, since the object is a process singleton.
    pub(crate) fn register(
        env: &mut jni::JNIEnv<'_>,
        keystore: &jni::objects::JObject<'_>,
    ) -> Result<(), String> {
        if BRIDGE.get().is_some() {
            return Ok(());
        }
        if keystore.is_null() {
            return Err("the key store object is null".to_string());
        }
        let vm = env
            .get_java_vm()
            .map_err(|error| format!("read the Java VM: {error}"))?;
        let keystore = env
            .new_global_ref(keystore)
            .map_err(|error| format!("keep the key store object: {error}"))?;
        let _ = BRIDGE.set(Bridge { vm, keystore });
        Ok(())
    }

    /// A JNI failure or a status the bridge reported.
    enum Failure {
        Jni(jni::errors::Error),
        Wrap(WrapError),
    }

    impl From<jni::errors::Error> for Failure {
        fn from(error: jni::errors::Error) -> Self {
            Self::Jni(error)
        }
    }

    /// The `SyncKeystore` bridge as a [`KeyWrapper`].
    pub(crate) struct AndroidKeystore;

    impl AndroidKeystore {
        /// Calls `method` on the Kotlin object with the alias and `arguments` as byte arrays,
        /// and returns the payload after the status byte, at most `max_payload` bytes. Byte
        /// arrays this call created or received are zeroed before it returns when `secret`.
        fn call(
            method: &str,
            signature: &str,
            alias: &str,
            arguments: &[&[u8]],
            max_payload: usize,
            secret: bool,
        ) -> Result<Vec<u8>, WrapError> {
            let bridge = BRIDGE.get().ok_or_else(|| {
                WrapError::Unavailable("the Android key store is not registered yet".to_string())
            })?;
            let mut env = bridge.vm.attach_current_thread().map_err(|error| {
                WrapError::Unavailable(format!("attach to the Java VM: {error}"))
            })?;
            let result = env.with_local_frame(LOCAL_FRAME_CAPACITY, |env| {
                call_in_frame(
                    env,
                    &bridge.keystore,
                    method,
                    signature,
                    alias,
                    arguments,
                    max_payload,
                    secret,
                )
            });
            match result {
                Ok(payload) => Ok(payload),
                Err(Failure::Wrap(error)) => Err(error),
                Err(Failure::Jni(error)) => {
                    if env.exception_check().unwrap_or(false) {
                        let _ = env.exception_clear();
                    }
                    Err(WrapError::Unavailable(format!(
                        "the Android key store call failed: {error}"
                    )))
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn call_in_frame(
        env: &mut jni::JNIEnv<'_>,
        keystore: &jni::objects::GlobalRef,
        method: &str,
        signature: &str,
        alias: &str,
        arguments: &[&[u8]],
        max_payload: usize,
        secret: bool,
    ) -> Result<Vec<u8>, Failure> {
        use jni::objects::{JByteArray, JObject, JValue};
        let alias = JObject::from(env.new_string(alias)?);
        let mut arrays = Vec::with_capacity(arguments.len());
        for argument in arguments {
            arrays.push(env.byte_array_from_slice(argument)?);
        }
        let mut values = vec![JValue::Object(&alias)];
        values.extend(arrays.iter().map(|array| JValue::Object(array)));
        let returned = env.call_method(keystore, method, signature, &values);
        // JNI allows no other call while an exception is pending, so a thrown exception is
        // cleared before the arguments are zeroed; `returned` still reports the failure.
        if env.exception_check().unwrap_or(true) {
            let _ = env.exception_clear();
        }
        if secret {
            for (array, argument) in arrays.iter().zip(arguments) {
                let _ = env.set_byte_array_region(array, 0, &vec![0; argument.len()]);
            }
        }
        let result = JByteArray::from(returned?.l()?);
        if result.is_null() {
            return Err(Failure::Wrap(WrapError::Unavailable(
                "the Android key store returned nothing".to_string(),
            )));
        }
        let length = usize::try_from(env.get_array_length(&result)?).unwrap_or(0);
        if length == 0 || length > 1 + max_payload.max(MAX_DETAIL_BYTES) {
            return Err(Failure::Wrap(WrapError::Unavailable(
                "the Android key store returned a result of an invalid length".to_string(),
            )));
        }
        let mut bytes = env.convert_byte_array(&result)?;
        if secret {
            let _ = env.set_byte_array_region(&result, 0, &vec![0; length]);
        }
        let status = bytes.remove(0);
        match status {
            STATUS_OK if bytes.len() <= max_payload => Ok(bytes),
            STATUS_OK => {
                key_wrap::wipe(&mut bytes);
                Err(Failure::Wrap(WrapError::Unavailable(
                    "the Android key store returned too many bytes".to_string(),
                )))
            }
            STATUS_INVALIDATED => Err(Failure::Wrap(WrapError::Invalidated(detail(&bytes)))),
            STATUS_UNAVAILABLE => Err(Failure::Wrap(WrapError::Unavailable(detail(&bytes)))),
            _ => Err(Failure::Wrap(WrapError::Unavailable(
                "the Android key store returned an unknown status".to_string(),
            ))),
        }
    }

    /// The diagnostic text of a failure result, which names an exception class and never key
    /// material.
    fn detail(bytes: &[u8]) -> String {
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_DETAIL_BYTES)]);
        format!("Android key store: {text}")
    }

    impl KeyWrapper for AndroidKeystore {
        fn wrap(&self, alias: &str, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
            Self::call(
                "wrap",
                WRAP_SIGNATURE,
                alias,
                &[aad, plaintext],
                key_wrap::NONCE_BYTES + key_wrap::MAX_KEY_BYTES + key_wrap::TAG_BYTES,
                true,
            )
        }

        fn unwrap(&self, alias: &str, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, WrapError> {
            Self::call(
                "unwrap",
                WRAP_SIGNATURE,
                alias,
                &[aad, sealed],
                key_wrap::MAX_KEY_BYTES,
                true,
            )
        }

        fn forget(&self, alias: &str) -> Result<(), WrapError> {
            Self::call("forget", FORGET_SIGNATURE, alias, &[], 0, false).map(|_| ())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::process_managers::ProcessManagers;
    use ganbaru_sync_network::key_wrap::TestKeyWrapper;
    use ganbaru_sync_replica::writer::{SyncKey, key_reference};

    struct ConfigDirectory(std::path::PathBuf);

    impl ConfigDirectory {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "ganbaru-key-protection-{label}-{}",
                ganbaru_sync_network::pairing::random_token("test").expect("token")
            ));
            std::fs::create_dir_all(&path).expect("create config directory");
            Self(path)
        }
    }

    impl Drop for ConfigDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        std::fs::write(path, bytes).expect("write file");
    }

    #[test]
    fn an_unenrolled_device_drops_unsealed_keys_and_stays_unenrolled_without_a_reason() {
        let config = ConfigDirectory::new("unenrolled");
        let plaintext = config.0.join("sync").join("device-key-vault-1.key");
        write(&plaintext, &[0x30, 0x51]);
        let managers = ProcessManagers::with_key_wrapper(Arc::new(TestKeyWrapper::default()));
        managers.load_pairing(&config.0).expect("load pairing");
        assert!(!plaintext.exists());
        assert_eq!(managers.pairing().removal_reason().expect("reason"), None);
    }

    #[test]
    fn the_network_key_is_sealed_on_its_first_use() {
        let config = ConfigDirectory::new("network-key");
        let wrapper = Arc::new(TestKeyWrapper::default());
        let managers = ProcessManagers::with_key_wrapper(wrapper.clone());
        managers.load_pairing(&config.0).expect("load pairing");
        let (device_id, _) = managers.pairing().identity().expect("identity");
        let state = std::fs::read_to_string(config.0.join("sync-pairing.json")).expect("state");
        assert!(!state.contains("privateKey"));
        let sealed = identity_key_store(&config.0, wrapper.clone()).path(&device_id);
        assert!(key_wrap::is_envelope(
            &std::fs::read(sealed).expect("sealed key")
        ));
        assert!(wrapper.has_key(&key_wrap::network_key_alias(&device_id)));
    }

    #[test]
    fn an_unenrolled_device_loses_only_the_keys_of_the_vault_whose_platform_key_is_gone() {
        let config = ConfigDirectory::new("lost");
        let wrapper = Arc::new(TestKeyWrapper::default());
        let managers = ProcessManagers::with_key_wrapper(wrapper.clone());
        managers.load_pairing(&config.0).expect("load pairing");
        let (device_id, original) = managers.pairing().identity().expect("identity");
        let seal = |directory: &str, vault_id: &str, reference: &str| {
            let path = config
                .0
                .join(directory)
                .join(format!("{}.key", reference.replace(':', "-")));
            key_wrap::write_protected_file(
                wrapper.as_ref(),
                &key_wrap::vault_keys_alias(vault_id),
                reference,
                &path,
                b"private key",
            )
            .expect("seal key file");
            path
        };
        let person = seal("contacts", "vault-1", "person-key:vault-1");
        let seal_sync = |vault_id: &str, key: SyncKey| {
            seal("sync", vault_id, &key_reference(&device_id, vault_id, key))
        };
        let root = seal_sync("vault-1", SyncKey::DeviceRoot);
        let other = seal_sync("vault-12", SyncKey::Device);
        let extended = seal_sync("vault-1-2", SyncKey::DeviceRoot);
        let lost = vec![
            key_wrap::vault_keys_alias("vault-1"),
            key_wrap::network_key_alias(&device_id),
        ];

        recover_after_key_loss(&config.0, managers.pairing(), wrapper.as_ref(), &lost)
            .expect("recover");
        assert_eq!(managers.pairing().removal_reason().expect("reason"), None);
        assert!(!person.exists() && !root.exists());
        assert!(other.exists());
        assert!(
            extended.exists(),
            "a vault ID that extends another matches none of its keys"
        );
        assert!(!wrapper.has_key(&key_wrap::vault_keys_alias("vault-1")));
        assert!(wrapper.has_key(&key_wrap::vault_keys_alias("vault-12")));
        assert!(
            identity_key_store(&config.0, wrapper.clone())
                .path(&device_id)
                .exists(),
            "a removed device replaces its own sync network identity"
        );
        assert!(wrapper.has_key(&key_wrap::network_key_alias(&device_id)));
        let (_, kept) = managers.pairing().identity().expect("identity");
        assert_eq!(kept.certificate, original.certificate);
    }

    #[test]
    fn an_unavailable_key_store_keeps_every_key_for_a_later_pass() {
        let config = ConfigDirectory::new("unavailable");
        let wrapper = Arc::new(TestKeyWrapper::default());
        let managers = ProcessManagers::with_key_wrapper(wrapper.clone());
        managers.load_pairing(&config.0).expect("load pairing");
        let person = config.0.join("contacts").join("person-key-vault-1.key");
        key_wrap::write_protected_file(
            wrapper.as_ref(),
            &key_wrap::vault_keys_alias("vault-1"),
            "person-key:vault-1",
            &person,
            b"person key",
        )
        .expect("seal person key");
        wrapper.set_unavailable(true);
        let lost = vec![key_wrap::vault_keys_alias("vault-1")];
        recover_after_key_loss(&config.0, managers.pairing(), wrapper.as_ref(), &lost)
            .expect_err("unhealthy");
        wrapper.set_unavailable(false);
        assert!(person.exists());
        assert!(wrapper.has_key(&key_wrap::vault_keys_alias("vault-1")));
    }

    #[test]
    fn the_key_protection_wrapper_records_each_lost_alias_once() {
        let protection = KeyProtection::new(Arc::new(TestKeyWrapper::default()));
        let envelope =
            key_wrap::seal(&protection, "alias-a", "reference", b"private key").expect("seal");
        key_wrap::open(&protection, "alias-a", "reference", &envelope).expect("open");
        assert!(protection.take_lost().is_empty());
        protection.forget("alias-a").expect("forget");
        for _ in 0..2 {
            key_wrap::open(&protection, "alias-a", "reference", &envelope).expect_err("lost");
        }
        key_wrap::open(&protection, "alias-b", "reference", b"not an envelope").expect_err("raw");
        assert_eq!(protection.take_lost(), vec!["alias-a", "alias-b"]);
        assert!(protection.take_lost().is_empty());
    }

    #[test]
    fn a_key_that_works_again_leaves_the_record_and_the_probe_is_never_recorded() {
        let protection = KeyProtection::new(Arc::new(TestKeyWrapper::default()));
        key_wrap::open(&protection, "alias-a", "reference", b"not an envelope").expect_err("raw");
        key_wrap::open(&protection, PROBE_ALIAS, PROBE_REFERENCE, b"raw").expect_err("raw");
        // The platform store generated the lost key again and sealed with it.
        key_wrap::seal(&protection, "alias-a", "reference", b"private key").expect("seal");
        assert!(protection.take_lost().is_empty());
    }

    #[test]
    fn a_healthy_key_does_not_clear_a_damaged_key_under_the_same_alias() {
        let protection = KeyProtection::new(Arc::new(TestKeyWrapper::default()));
        let device = key_wrap::seal(&protection, "alias-a", "device-key", b"device key")
            .expect("seal device key");
        key_wrap::open(&protection, "alias-a", "person-key", b"damaged").expect_err("damaged");
        key_wrap::open(&protection, "alias-a", "device-key", &device).expect("open device key");
        assert_eq!(protection.take_lost(), vec!["alias-a"]);

        key_wrap::open(&protection, "alias-a", "person-key", b"damaged").expect_err("damaged");
        key_wrap::seal(&protection, "alias-a", "person-key", b"person key").expect("replace");
        assert!(protection.take_lost().is_empty());
    }

    #[test]
    fn a_replaced_network_identity_leaves_no_recorded_loss() {
        let config = ConfigDirectory::new("replaced");
        let wrapper = Arc::new(TestKeyWrapper::default());
        let managers = ProcessManagers::with_key_wrapper(wrapper.clone());
        managers.load_pairing(&config.0).expect("load pairing");
        let (device_id, original) = managers.pairing().identity().expect("identity");
        wrapper
            .forget(&key_wrap::network_key_alias(&device_id))
            .expect("lose the sync network key");
        let managers = ProcessManagers::with_key_wrapper(wrapper);
        managers.load_pairing(&config.0).expect("reload pairing");
        let (replaced_id, replaced) = managers.pairing().identity().expect("replaced identity");
        assert_ne!(replaced.certificate, original.certificate);
        assert_ne!(replaced_id, device_id);
        assert_eq!(
            crate::vault::ensure_device_id_in(&config.0).expect("device id"),
            replaced_id,
            "app state names the replacement"
        );
        assert!(
            managers.key_protection().take_lost().is_empty(),
            "a re-enrolled device must not read the replaced key as lost"
        );
    }

    #[test]
    fn vault_key_files_match_only_their_own_vault() {
        let device = "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3a";
        for kind in ["device-root", "device-key", "device-encryption-key"] {
            let stem = format!("{kind}-vault-1-{device}");
            assert!(is_vault_key_file(&stem, "vault-1"), "{stem}");
            assert!(!is_vault_key_file(&stem, "vault"), "{stem}");
            let other = format!("{kind}-vault-1-2-{device}");
            assert!(!is_vault_key_file(&other, "vault-1"), "{other}");
        }
        assert!(is_vault_key_file("recovery-seed-vault-1", "vault-1"));
        assert!(is_vault_key_file("person-key-vault-1", "vault-1"));
        assert!(!is_vault_key_file("recovery-seed-vault-1-2", "vault-1"));
        assert!(!is_vault_key_file("device-root-vault-1-2", "vault-1"));
        assert!(!is_vault_key_file("device-root-vault-1-", "vault-1"));
        assert!(!is_vault_key_file("device-key-vault/1", "vault/1"));
    }
}
