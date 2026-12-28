//! A vault written and read again by a process without a user interface runtime.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ganbaru_notes::{NoteAppendBlockChildren, NoteBlockWrite, NotePageCreate, NoteParent};
use ganbaru_notes::{reads, writes};
use ganbaru_people::identity::LocalPerson;
use ganbaru_people::keys::PersonKeyStore;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::test_support::{activate_test_vault, unique_path};
use ganbaru_vault::write_fence::VaultWriteFence;
use serde_json::{Value, json};
use tokio::runtime::Handle;

const VAULT_ID: &str = "headless-vault";
const DATABASE_URL: &str = "sqlite:ganbaru.sqlite";

/// The person keys of a test process, so that a test never reaches the operating-system keyring.
#[derive(Default)]
struct MemoryPersonKeys(Mutex<HashMap<String, Vec<u8>>>);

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
struct TemporaryDevice {
    config_dir: PathBuf,
    keys: Arc<MemoryPersonKeys>,
}

impl TemporaryDevice {
    fn new() -> Self {
        let config_dir = unique_path("headless-host");
        activate_test_vault(&config_dir, &config_dir.join("vault"), VAULT_ID, "device")
            .expect("activate the temporary vault");
        Self {
            config_dir,
            keys: Arc::default(),
        }
    }

    /// The vault access and local person of one process run on this device.
    fn start(&self) -> (DatabaseState, LocalPerson) {
        let pools = DatabaseState::default();
        let vault = VaultAccess::new(
            &self.config_dir,
            pools.clone(),
            VaultWriteFence::default(),
            Handle::current(),
        );
        let pairing = PairingManager::default();
        pairing
            .initialize(self.config_dir.clone())
            .expect("load the pairing state");
        (pools, LocalPerson::new(vault, pairing, self.keys.clone()))
    }
}

impl Drop for TemporaryDevice {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.config_dir);
    }
}

fn block(id: &str, block_type: &str, payload: Value) -> NoteBlockWrite {
    let mut value = json!({ "id": id, "type": block_type });
    value[block_type] = payload;
    serde_json::from_value(value).expect("block write request")
}

#[tokio::test]
async fn a_page_survives_closing_and_reopening_the_vault() {
    let device = TemporaryDevice::new();
    let page_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c01".to_string();
    let first_block_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c02".to_string();
    let heading_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c03".to_string();
    let paragraph_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c04".to_string();

    let (pools, person) = device.start();
    let pool = person
        .connect(DATABASE_URL)
        .await
        .expect("open the vault with its person");
    let created = person
        .load_identity(&pool)
        .await
        .expect("read the person identity")
        .expect("the first open creates the person");
    assert!(created.key.is_some());
    writes::create_page(
        &pool,
        NotePageCreate {
            id: page_id.clone(),
            title: "Headless page".to_string(),
            parent: NoteParent::Workspace { workspace: true },
            folder_id: None,
            project_id: None,
            first_block_id: first_block_id.clone(),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .expect("create the page");
    writes::append_block_children(
        &pool,
        NoteAppendBlockChildren {
            parent: NoteParent::PageId {
                page_id: page_id.clone(),
            },
            after: Some(first_block_id.clone()),
            children: vec![
                block(
                    &heading_id,
                    "heading_1",
                    writes::default_text_payload("Heading"),
                ),
                block(
                    &paragraph_id,
                    "paragraph",
                    writes::default_text_payload("Body"),
                ),
            ],
        },
    )
    .await
    .expect("append the blocks");
    drop(pool);
    pools.close_all().await.expect("close the vault");

    let (pools, person) = device.start();
    let pool = person
        .connect(DATABASE_URL)
        .await
        .expect("open the vault again");
    let reloaded = person
        .load_identity(&pool)
        .await
        .expect("read the person identity again")
        .expect("the vault keeps its person");
    assert_eq!(reloaded.public_key, created.public_key);
    assert!(reloaded.key.is_some());
    let page = reads::load_page(&pool, &page_id)
        .await
        .expect("read the page");
    let page = serde_json::to_value(&page).expect("serialize the page");
    assert_eq!(page["page"]["id"], json!(page_id));
    let blocks = page["blocks"]["results"]
        .as_array()
        .expect("page blocks")
        .iter()
        .map(|block| block["id"].as_str().expect("block id"))
        .collect::<Vec<_>>();
    assert_eq!(blocks, [&first_block_id, &heading_id, &paragraph_id]);
    assert_eq!(
        page["blocks"]["results"][2]["paragraph"]["rich_text"][0]["text"]["content"],
        "Body"
    );
    drop(pool);
    pools.close_all().await.expect("close the vault again");
}
