//! A vault written and read again by a process without a user interface runtime.

mod support;

use ganbaru_notes::{NoteAppendBlockChildren, NoteBlockWrite, NotePageCreate, NoteParent};
use ganbaru_notes::{guarded, reads, writes};
use ganbaru_people::identity::LocalPerson;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::write_fence::VaultWriteFence;
use serde_json::{Value, json};
use support::{DATABASE_URL, TemporaryDevice};
use tokio::runtime::Handle;

/// The vault access and local person of one process run on this device.
fn start(device: &TemporaryDevice) -> (DatabaseState, LocalPerson) {
    let pools = DatabaseState::default();
    let vault = VaultAccess::new(
        &device.config_dir,
        pools.clone(),
        VaultWriteFence::default(),
        Handle::current(),
    );
    let pairing = PairingManager::default();
    pairing
        .initialize(device.config_dir.clone())
        .expect("load the pairing state");
    (pools, LocalPerson::new(vault, pairing, device.keys.clone()))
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

    let (pools, person) = start(&device);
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
    guarded::create_page(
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
    guarded::append_block_children(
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

    let (pools, person) = start(&device);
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
