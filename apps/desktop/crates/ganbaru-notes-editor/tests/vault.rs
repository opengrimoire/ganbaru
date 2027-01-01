//! Reads every block of a real vault through the model and compares the stored form.

use std::collections::HashMap;

use ganbaru_notes::{models::NoteBlockHydrationRequest, reads};
use ganbaru_notes_editor::{Block, Document};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool};

const VAULT: &str = "GANBARU_NOTES_EDITOR_VAULT";
const BATCH: usize = 200;

/// Run with the folder of a copied vault in `GANBARU_NOTES_EDITOR_VAULT`.
#[test]
#[ignore = "needs a copy of a vault"]
fn every_stored_block_survives_the_model() {
    tokio::runtime::Runtime::new()
        .expect("a runtime")
        .block_on(check_vault());
}

async fn check_vault() {
    let vault = std::env::var(VAULT).expect("the vault folder");
    let database = std::path::Path::new(&vault).join("ganbaru.sqlite");
    let options = SqliteConnectOptions::new()
        .filename(database)
        .read_only(true);
    let pool = SqlitePool::connect_with(options)
        .await
        .expect("the database opens");
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT page_id, id FROM notes_blocks WHERE in_trash = 0 ORDER BY page_id, order_key, id",
    )
    .fetch_all(&pool)
    .await
    .expect("the blocks");
    let mut pages: HashMap<String, Vec<String>> = HashMap::new();
    for (page, block) in rows {
        pages.entry(page).or_default().push(block);
    }

    let (mut blocks, mut shown) = (0, 0);
    let page_count = pages.len();
    for (page_id, ids) in pages {
        let mut models = Vec::with_capacity(ids.len());
        for batch in ids.chunks(BATCH) {
            let request = NoteBlockHydrationRequest {
                page_id: page_id.clone(),
                block_ids: batch.to_vec(),
            };
            let loaded = reads::hydrate_blocks(&pool, request)
                .await
                .expect("the blocks load");
            for block in loaded {
                let stored: Value = serde_json::to_value(block).expect("a block as JSON");
                let model = Block::from_json(&stored).expect("the model reads the block");
                assert!(model.edit_revision.is_some() && model.content_revision.is_some());
                assert_eq!(model.to_json(&page_id), stored);
                models.push(model);
            }
        }
        blocks += models.len();
        let document = Document::new(page_id.as_str(), models).expect("a page");
        shown += document.rows().len();
    }
    println!("{blocks} blocks of {page_count} pages are unchanged, {shown} have a row");
    assert!(blocks > 0);
}
