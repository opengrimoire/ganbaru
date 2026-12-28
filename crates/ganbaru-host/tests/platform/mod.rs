//! A host platform for tests that reaches nothing outside the temporary device.

use crate::support::TemporaryDevice;
use ganbaru_chat_services::context::{
    ChatDirectories, Choice, ChoicePrompt, ConfirmPrompt, NativePrompts, NoBrowser, NoChatEvents,
    PickKind, Picked, PromptAnswer,
};
use ganbaru_host::HostPlatform;
use ganbaru_peers::host::{PeersEvent, PeersEvents, PeersPlatform};
use ganbaru_peers::test_support::{SYNC_DOMAINS, rebuild_staged_vault, vault_pools};
use ganbaru_sync_network::pairing::IdentityKeyStore;
use ganbaru_sync_replica::writer::MemoryKeyStore;
use ganbaru_vault_backup::context::{BackupDocuments, BackupPlaces, DocumentAnswer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Nobody answers a question at this device.
struct NobodyAsked;

impl NativePrompts for NobodyAsked {
    fn confirm(&self, _prompt: ConfirmPrompt) -> PromptAnswer<'_, Option<bool>> {
        Box::pin(async { None })
    }

    fn choose(&self, _prompt: ChoicePrompt) -> PromptAnswer<'_, Option<Choice>> {
        Box::pin(async { None })
    }

    fn pick(&self, _title: String, _kind: PickKind) -> PromptAnswer<'_, Picked> {
        Box::pin(async { Picked::Canceled })
    }
}

/// The network keys of a test process, so that a test never reaches the operating-system keyring.
#[derive(Default)]
struct MemoryIdentityKeys(Mutex<HashMap<String, Vec<u8>>>);

impl IdentityKeyStore for MemoryIdentityKeys {
    fn read(&self, device_id: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self
            .0
            .lock()
            .expect("identity keys")
            .get(device_id)
            .cloned())
    }

    fn write(&self, device_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        let mut keys = self.0.lock().expect("identity keys");
        keys.insert(device_id.to_string(), pkcs8.to_vec());
        Ok(())
    }

    fn remove(&self, device_id: &str) -> Result<(), String> {
        self.0.lock().expect("identity keys").remove(device_id);
        Ok(())
    }
}

/// A shell without views or pickers.
struct NoShell;

impl PeersEvents for NoShell {
    fn emit(&self, _event: PeersEvent<'_>) {}
}

impl PeersPlatform for NoShell {
    fn reload_views(&self) -> Result<(), String> {
        Ok(())
    }
}

impl BackupDocuments for NoShell {
    fn pick_backup<'a>(&'a self, _transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_save_path(&self, _file_name: String) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_new_vault_folder(&self) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_automatic_backup_folder(
        &self,
        _start_directory: Option<PathBuf>,
    ) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }
}

/// A platform on `device` that reaches no keyring, network port, view, or provider.
pub fn platform(device: &TemporaryDevice) -> HostPlatform {
    HostPlatform {
        config_dir: device.config_dir.clone(),
        pools: vault_pools().clone(),
        runtime: tokio::runtime::Handle::current(),
        person_keys: device.keys.clone(),
        identity_keys: Arc::new(MemoryIdentityKeys::default()),
        sync_keys: Some(Arc::new(MemoryKeyStore::default())),
        app_version: "0.0.0-test".to_string(),
        sync_port: None,
        focus: None,
        music: None,
        distractions: None,
        sync_domains: &SYNC_DOMAINS,
        peers_events: Arc::new(NoShell),
        peers_platform: Arc::new(NoShell),
        backup_places: BackupPlaces {
            default_vault: Ok(device.config_dir.join("default-vault")),
            app_cache: Ok(device.config_dir.join("cache")),
            replaced_vaults: Ok(device.config_dir.join("replaced-vaults")),
            build: "test".to_string(),
        },
        backup_documents: Arc::new(NoShell),
        backup_rebuild: rebuild_staged_vault,
        automatic_backup_changed: Arc::new(|| {}),
        chat_directories: ChatDirectories {
            cache: device.config_dir.join("cache"),
            local_data: device.config_dir.join("local-data"),
            documents: None,
        },
        chat_drivers: Arc::new(ganbaru_chat_providers::ProviderDriverRegistry),
        chat_events: Arc::new(NoChatEvents),
        prompts: Arc::new(NobodyAsked),
        browser: Arc::new(NoBrowser),
    }
}
