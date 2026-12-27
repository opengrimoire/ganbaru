//! A vault written and read again by a process without a user interface runtime.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_notes::{NoteAppendBlockChildren, NoteBlockWrite, NotePageCreate, NoteParent};
use ganbaru_notes::{reads, writes};
use serde_json::{Value, json};
use sqlx::SqlitePool;

/// A vault folder in the system temporary directory, removed on drop.
struct TemporaryVault(PathBuf);

impl TemporaryVault {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after the epoch")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("ganbaru-host-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&path).expect("create the temporary vault");
        Self(path)
    }

    fn database(&self) -> PathBuf {
        Path::new(&self.0).join("ganbaru.sqlite")
    }
}

impl Drop for TemporaryVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn block(id: &str, block_type: &str, payload: Value) -> NoteBlockWrite {
    let mut value = json!({ "id": id, "type": block_type });
    value[block_type] = payload;
    serde_json::from_value(value).expect("block write request")
}

/// Records the vault person that block authorship reads. The service that creates it with its
/// secret key is part of the app package.
async fn record_person_identity(pool: &SqlitePool) {
    let (_, key) = PersonKeyPair::generate().expect("generate the person key");
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
    )
    .bind(key.public_key().to_text())
    .execute(pool)
    .await
    .expect("record the person identity");
}

#[tokio::test]
async fn a_page_survives_closing_and_reopening_the_vault() {
    let vault = TemporaryVault::new();
    let page_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c01".to_string();
    let first_block_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c02".to_string();
    let heading_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c03".to_string();
    let paragraph_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c04".to_string();

    let registry = DatabasePoolRegistry::default();
    let pool = registry
        .connect_path(vault.database())
        .await
        .expect("create the vault database");
    record_person_identity(&pool).await;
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
    registry.close_all().await.expect("close the vault");

    let reopened = DatabasePoolRegistry::default();
    let pool = reopened
        .connect_path(vault.database())
        .await
        .expect("open the vault again");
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
    reopened.close_all().await.expect("close the vault again");
}
