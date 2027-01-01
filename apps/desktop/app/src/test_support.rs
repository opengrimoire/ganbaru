//! Devices and vaults for the tests of this app.

use crate::admission::MEASUREMENT_VAULT_ID;
use crate::admission::Refusal;
use crate::backend::Backend;
use crate::platform::{AppFolders, KeyStores, QuietShell, Receivers};
use ganbaru_chat_services::context::{NoChatEvents, NoPrompts};
use ganbaru_people::keys::PersonKeyStore;
use ganbaru_sync_network::pairing::IdentityKeyStore;
use ganbaru_sync_replica::writer::MemoryKeyStore;
use ganbaru_vault::test_support::{activate_test_vault, unique_path};
use gpui_kit::TestAppContext;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

/// Longer than any step of a test on a busy machine.
const PATIENCE: Duration = Duration::from_secs(10);

/// A process has one vault lock and one host, so tests that use them run one after another.
static ONE_HOST: Mutex<()> = Mutex::new(());

/// A service runtime without threads of its own.
///
/// The test scheduler of GPUI refuses a wake-up from another thread, so the services run on the
/// thread of the test, while [`wait_until`] waits for them.
pub fn service_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// Gives the services a short turn.
pub fn let_services_run(runtime: &Runtime) {
    runtime.block_on(async { tokio::time::sleep(Duration::from_millis(1)).await });
}

/// Gives the services and the interface turns until `reached`.
pub fn wait_until(
    runtime: &Runtime,
    cx: &mut TestAppContext,
    what: &str,
    mut reached: impl FnMut(&mut TestAppContext) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        cx.run_until_parked();
        if reached(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "{what} did not happen");
        let_services_run(runtime);
    }
}

/// Keys in memory, so that a test never reaches the credential store of the system.
#[derive(Default)]
pub struct MemoryKeys(Mutex<HashMap<String, Vec<u8>>>);

impl MemoryKeys {
    fn keys(&self) -> MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PersonKeyStore for MemoryKeys {
    fn read(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.keys().get(vault_id).cloned())
    }

    fn write(&self, vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        self.keys().insert(vault_id.to_owned(), pkcs8.to_vec());
        Ok(())
    }

    fn remove(&self, vault_id: &str) -> Result<(), String> {
        self.keys().remove(vault_id);
        Ok(())
    }
}

impl IdentityKeyStore for MemoryKeys {
    fn read(&self, device_id: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.keys().get(device_id).cloned())
    }

    fn write(&self, device_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        self.keys().insert(device_id.to_owned(), pkcs8.to_vec());
        Ok(())
    }

    fn remove(&self, device_id: &str) -> Result<(), String> {
        self.keys().remove(device_id);
        Ok(())
    }
}

/// A device with an empty measurement vault, in temporary folders that are removed on drop.
pub struct TestDevice {
    pub root: PathBuf,
    pub vault: PathBuf,
    pub folders: AppFolders,
    person: Arc<MemoryKeys>,
    identity: Arc<MemoryKeys>,
    sync: Arc<MemoryKeyStore>,
    _turn: MutexGuard<'static, ()>,
}

impl TestDevice {
    pub fn new() -> Self {
        Self::with_vault_id(MEASUREMENT_VAULT_ID)
    }

    pub fn with_vault_id(vault_id: &str) -> Self {
        let turn = ONE_HOST.lock().unwrap_or_else(PoisonError::into_inner);
        let root = unique_path("gpui-device");
        let folders = AppFolders {
            config: root.join("config"),
            cache: root.join("cache"),
            data: root.join("data"),
        };
        let vault = root.join("vault");
        activate_test_vault(&folders.config, &vault, vault_id, "device").expect("make a vault");
        Self {
            root,
            vault,
            folders,
            person: Arc::default(),
            identity: Arc::default(),
            sync: Arc::new(MemoryKeyStore::default()),
            _turn: turn,
        }
    }

    pub fn keys(&self) -> KeyStores {
        KeyStores {
            person: self.person.clone(),
            identity: self.identity.clone(),
            sync: self.sync.clone(),
        }
    }

    /// The services of one run of the app on this device.
    pub fn start(&self) -> Result<Backend, Refusal> {
        self.start_with(quiet_receivers())
    }

    /// Like [`Self::start`], with an interface that listens.
    pub fn start_with(&self, receivers: Receivers) -> Result<Backend, Refusal> {
        Backend::start(&self.folders, &self.vault, self.keys(), receivers)
    }
}

impl Drop for TestDevice {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Receivers that drop every event and refuse every question.
pub fn quiet_receivers() -> Receivers {
    Receivers {
        chat_events: Arc::new(NoChatEvents),
        peers_events: Arc::new(QuietShell),
        peers_platform: Arc::new(QuietShell),
        prompts: Arc::new(NoPrompts),
        backup_documents: Arc::new(QuietShell),
        quick_notes_changed: Arc::new(|| {}),
    }
}
