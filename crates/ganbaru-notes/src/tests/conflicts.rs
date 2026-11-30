use super::helpers::*;
use crate::conflicts::{
    NotesAddedBlock, NotesBlockTextChange, NotesConflictChoice, NotesConflictError,
    NotesConflictResolution, NotesConflictTarget, block_text_plain_text,
    change_block_text_from_pool, conflicts_from_pool, property_value_text,
    record_set_aside_edit_from_pool, resolve_from_pool, write_version_tx,
};
use crate::page_history::SET_ASIDE_REASON;
use crate::people::NotesPersonLabel;
use ganbaru_sync::DeviceNames;
use ganbaru_sync_contracts::{Field, Value as SyncValue};

/// Writes a chosen version in its own transaction, as a resolution does before sealing.
async fn write_chosen(
    pool: &SqlitePool,
    target: NotesConflictTarget,
    page_id: &str,
    id: &str,
    value: &SyncValue,
) -> Result<(), NotesConflictError> {
    let mut tx = pool.begin().await.unwrap();
    write_version_tx(&mut tx, target, page_id, id, value).await?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn stored_block(pool: &SqlitePool) -> (String, String, String) {
    sqlx::query_as("SELECT type, text, plain_text FROM notes_blocks WHERE id = ?")
        .bind(BLOCK_A)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn texts(fields: &[&str]) -> SyncValue {
    SyncValue::new(
        fields
            .iter()
            .map(|field| Field::Text((*field).to_string()))
            .collect(),
    )
    .unwrap()
}

#[test]
fn block_text_previews_join_rich_text_parts_and_table_cells() {
    let text = json!({
        "rich_text": [rich_text("Hello "), rich_text("world")],
        "caption": [rich_text("Caption")],
    })
    .to_string();
    let preview = block_text_plain_text(&text);
    assert!(preview.contains("Hello world"), "{preview}");
    assert!(preview.contains("Caption"), "{preview}");

    let cells = json!({ "cells": [[rich_text("a")], [rich_text("b")]] }).to_string();
    assert_eq!(block_text_plain_text(&cells), "a\tb");
    assert_eq!(block_text_plain_text("not json"), "");
}

#[test]
fn property_value_previews_read_names_and_scalars() {
    assert_eq!(property_value_text(&json!(3)), "3");
    assert_eq!(
        property_value_text(&json!([{ "name": "Red" }, { "name": "Blue" }])),
        "Red, Blue"
    );
    assert_eq!(
        property_value_text(&json!({ "start": "2026-10-27" })),
        "2026-10-27"
    );
    assert_eq!(property_value_text(&json!(null)), "");
}

#[test]
fn a_vault_that_does_not_sync_reads_no_conflicts_and_refuses_resolutions() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let devices = DeviceNames::new("device", std::collections::HashMap::new());
        let read = conflicts_from_pool(&pool, &devices, &|_| NotesPersonLabel::unknown(), PAGE_A)
            .await
            .expect("read conflicts of an unlinked vault");
        let read = serde_json::to_value(read).unwrap();
        assert_eq!(read["pageId"], PAGE_A);
        assert_eq!(read["conflicts"], json!([]));

        let refused = resolve_from_pool(
            &pool,
            NotesConflictResolution {
                page_id: PAGE_A.to_string(),
                target: NotesConflictTarget::BlockText,
                id: BLOCK_A.to_string(),
                choice: NotesConflictChoice::Displayed,
            },
            1,
        )
        .await;
        assert!(matches!(refused, Err(NotesConflictError::Resolved(_))));
    });
}

#[test]
fn a_resolution_finds_each_field_only_on_its_own_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_mismatched_rows(&pool).await;
        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Mine")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_id = serde_json::to_value(thread).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let fields = [
            (NotesConflictTarget::PageTitle, PAGE_A, PAGE_A.to_string()),
            (NotesConflictTarget::BlockText, PAGE_A, BLOCK_A.to_string()),
            (
                NotesConflictTarget::PropertyValue,
                PAGE_B,
                "score".to_string(),
            ),
            (NotesConflictTarget::ThreadStatus, PAGE_A, thread_id),
            (
                NotesConflictTarget::CommentBody,
                PAGE_A,
                comment_key(&pool, COMMENT_A).await,
            ),
        ];
        for (target, page_id, id) in fields {
            let resolve = |page_id: &str| {
                resolve_from_pool(
                    &pool,
                    NotesConflictResolution {
                        page_id: page_id.to_string(),
                        target,
                        id: id.clone(),
                        choice: NotesConflictChoice::Displayed,
                    },
                    1,
                )
            };
            let found = resolve(page_id).await;
            assert!(
                matches!(&found, Err(NotesConflictError::Resolved(message)) if message.contains("conflict is resolved")),
                "{target:?}: {found:?}"
            );
            let other_page = if page_id == PAGE_A { PAGE_C } else { PAGE_A };
            let elsewhere = resolve(other_page).await;
            assert!(
                matches!(&elsewhere, Err(NotesConflictError::Resolved(message)) if message.contains("gone")),
                "{target:?}: {elsewhere:?}"
            );
        }
    });
}

#[test]
fn a_block_version_with_the_same_parts_in_another_order_is_written_as_is() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        sqlx::query("UPDATE notes_blocks SET text = ? WHERE id = ?")
            .bind(json!({ "rich_text": [], "caption": [] }).to_string())
            .bind(BLOCK_A)
            .execute(&pool)
            .await
            .unwrap();
        let version = format!(
            "{{\"caption\":[{}],\"rich_text\":[{}]}}",
            rich_text("Caption"),
            rich_text("Body")
        );

        write_chosen(
            &pool,
            NotesConflictTarget::BlockText,
            PAGE_A,
            BLOCK_A,
            &texts(&[&version]),
        )
        .await
        .unwrap();

        let (_, text, _) = stored_block(&pool).await;
        let text: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(text["rich_text"][0]["plain_text"], "Body", "{text}");
    });
}

#[test]
fn a_chosen_title_and_block_text_are_written_as_local_edits() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;

        write_chosen(
            &pool,
            NotesConflictTarget::PageTitle,
            PAGE_A,
            PAGE_A,
            &texts(&["Theirs"]),
        )
        .await
        .unwrap();
        let title: String = sqlx::query_scalar("SELECT title FROM notes_pages WHERE id = ?")
            .bind(PAGE_A)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(title, "Theirs");

        let text = json!({ "rich_text": [rich_text("Their paragraph")] }).to_string();
        write_chosen(
            &pool,
            NotesConflictTarget::BlockText,
            PAGE_A,
            BLOCK_A,
            &texts(&[&text]),
        )
        .await
        .unwrap();
        let plain: String = sqlx::query_scalar("SELECT plain_text FROM notes_blocks WHERE id = ?")
            .bind(BLOCK_A)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(plain, "Their paragraph");
    });
}

#[test]
fn a_chosen_thread_status_and_comment_body_are_written_as_local_edits() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Mine")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_id = serde_json::to_value(thread).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        write_chosen(
            &pool,
            NotesConflictTarget::ThreadStatus,
            PAGE_A,
            &thread_id,
            &texts(&["resolved"]),
        )
        .await
        .unwrap();
        let status: String =
            sqlx::query_scalar("SELECT status FROM notes_comment_threads WHERE id = ?")
                .bind(&thread_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "resolved");

        let body = json!([rich_text("Theirs")]).to_string();
        let comment_a = comment_key(&pool, COMMENT_A).await;
        write_chosen(
            &pool,
            NotesConflictTarget::CommentBody,
            PAGE_A,
            &comment_a,
            &texts(&[&body, "Theirs", "[]"]),
        )
        .await
        .unwrap();
        let plain: String =
            sqlx::query_scalar("SELECT plain_text FROM notes_comments WHERE id = ?")
                .bind(&comment_a)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(plain, "Theirs");
    });
}

#[test]
fn a_block_version_that_no_longer_fits_the_block_type_is_written_as_plain_text() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let cells = json!({ "cells": [[rich_text("left")], [rich_text("right")]] }).to_string();

        write_chosen(
            &pool,
            NotesConflictTarget::BlockText,
            PAGE_A,
            BLOCK_A,
            &texts(&[&cells]),
        )
        .await
        .expect("a table row version falls back to plain text in a paragraph");

        let (block_type, text, plain) = stored_block(&pool).await;
        assert_eq!(block_type, "paragraph");
        assert_eq!(plain, "left\tright");
        let text: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(text.get("cells").is_none(), "{text}");
    });
}

#[test]
fn a_block_version_for_a_block_without_rich_text_is_refused_as_unfit() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        sqlx::query(
            "UPDATE notes_blocks SET type = 'divider', attrs = '{}', text = '{}' WHERE id = ?",
        )
        .bind(BLOCK_A)
        .execute(&pool)
        .await
        .unwrap();
        let version = json!({ "rich_text": [rich_text("Theirs")] }).to_string();

        let refused = write_chosen(
            &pool,
            NotesConflictTarget::BlockText,
            PAGE_A,
            BLOCK_A,
            &texts(&[&version]),
        )
        .await;

        assert!(
            matches!(refused, Err(NotesConflictError::Unfit(_))),
            "{refused:?}"
        );
    });
}

async fn seed_mismatched_rows(pool: &SqlitePool) {
    create_page(pool, PAGE_A, BLOCK_A).await;
    create_database(
        pool,
        DATABASE_A,
        DATA_SOURCE_A,
        DATABASE_VIEW_A,
        "Tasks",
        BLOCK_A,
    )
    .await;
    let mut schema = stored_schema(pool, DATA_SOURCE_A).await;
    schema["Score"] = json!({"id": "score", "name": "Score", "type": "number", "number": {}});
    store_schema(pool, DATA_SOURCE_A, &schema).await;
    for (page_id, text) in [(PAGE_B, "42"), (PAGE_C, "not a number")] {
        insert_row_page(
            pool,
            page_id,
            DATA_SOURCE_A,
            "Row",
            json!({"Score": {"id": "score", "type": "rich_text", "rich_text": [rich_text(text)]}}),
        )
        .await;
    }
}

async fn stored_score(pool: &SqlitePool, page_id: &str) -> Option<(String, String)> {
    sqlx::query_as(
        "SELECT value_type, value FROM notes_page_property_values
         WHERE page_id = ? AND property_id = 'score'",
    )
    .bind(page_id)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[test]
fn a_mismatched_value_converts_to_the_property_type_or_its_empty_value() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_mismatched_rows(&pool).await;
        assert_eq!(
            stored_score(&pool, PAGE_B)
                .await
                .map(|(value_type, _)| value_type),
            Some("rich_text".to_string())
        );

        data_sources::settle_mismatched_value(&pool, PAGE_B, "score", true)
            .await
            .unwrap();
        let (value_type, value) = stored_score(&pool, PAGE_B).await.unwrap();
        assert_eq!(value_type, "number");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&value).unwrap(),
            json!(42.0)
        );

        data_sources::settle_mismatched_value(&pool, PAGE_C, "score", true)
            .await
            .unwrap();
        let converted = stored_score(&pool, PAGE_C).await;
        assert!(
            converted
                .as_ref()
                .is_none_or(|(value_type, value)| value_type == "number" && value == "null"),
            "{converted:?}"
        );
    });
}

#[test]
fn a_mismatched_value_preview_tells_when_converting_drops_the_value() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_mismatched_rows(&pool).await;
        let preview = |page_id| data_sources::preview_mismatched_value(&pool, page_id, "score");

        assert!(!preview(PAGE_B).await.unwrap().conversion_loses_data);
        assert!(preview(PAGE_C).await.unwrap().conversion_loses_data);

        let mut schema = stored_schema(&pool, DATA_SOURCE_A).await;
        schema["Score"] = json!({
            "id": "score",
            "name": "Score",
            "type": "select",
            "select": { "options": [{ "id": "kept", "name": "42", "color": "blue" }] },
        });
        store_schema(&pool, DATA_SOURCE_A, &schema).await;
        assert!(!preview(PAGE_B).await.unwrap().conversion_loses_data);
        assert!(preview(PAGE_C).await.unwrap().conversion_loses_data);

        data_sources::settle_mismatched_value(&pool, PAGE_C, "score", false)
            .await
            .unwrap();
        assert!(!preview(PAGE_C).await.unwrap().conversion_loses_data);
    });
}

#[test]
fn a_discarded_mismatched_value_is_removed_and_a_matching_value_is_kept() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_mismatched_rows(&pool).await;
        data_sources::settle_mismatched_value(&pool, PAGE_B, "score", false)
            .await
            .unwrap();
        assert_eq!(stored_score(&pool, PAGE_B).await, None);

        data_sources::settle_mismatched_value(&pool, PAGE_C, "score", true)
            .await
            .unwrap();
        let before = stored_score(&pool, PAGE_C).await;
        data_sources::settle_mismatched_value(&pool, PAGE_C, "score", false)
            .await
            .unwrap();
        assert_eq!(stored_score(&pool, PAGE_C).await, before);

        let refused = data_sources::settle_mismatched_value(&pool, PAGE_A, "score", true).await;
        assert!(refused.is_err());
    });
}

/// Live blocks of the page in page order, with their type and stored text.
async fn live_blocks(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT id, type, text FROM notes_blocks
         WHERE page_id = ? AND in_trash = 0 ORDER BY order_key, id",
    )
    .bind(PAGE_A)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn bold(text: &str) -> serde_json::Value {
    let mut part = rich_text(text);
    part["annotations"]["bold"] = json!(true);
    part
}

async fn stored_text_value(pool: &SqlitePool) -> serde_json::Value {
    serde_json::from_str(&stored_block(pool).await.1).unwrap()
}

fn change(
    expected: serde_json::Value,
    text: serde_json::Value,
    insert: Vec<serde_json::Value>,
    trash: Vec<NotesAddedBlock>,
) -> NotesBlockTextChange {
    NotesBlockTextChange {
        page_id: PAGE_A.to_string(),
        block_id: BLOCK_A.to_string(),
        expected,
        text,
        insert,
        trash,
    }
}

#[test]
fn keeping_both_versions_adds_the_other_as_a_formatted_block_right_after() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(BLOCK_B, "paragraph", paragraph_payload("Below"))],
            },
        )
        .await
        .unwrap();
        let current = stored_text_value(&pool).await;
        let theirs = json!({ "rich_text": [bold("Their paragraph")] });

        let outcome = change_block_text_from_pool(
            &pool,
            change(current.clone(), current.clone(), vec![theirs], Vec::new()),
        )
        .await
        .unwrap();

        assert_eq!(outcome.before, current);
        assert_eq!(outcome.after, current);
        assert_eq!(outcome.inserted.len(), 1);
        let blocks = live_blocks(&pool).await;
        let ids: Vec<&str> = blocks.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(
            ids,
            [BLOCK_A, outcome.inserted[0].block_id.as_str(), BLOCK_B]
        );
        assert_eq!(
            outcome.inserted[0].text["rich_text"][0]["plain_text"],
            json!("Their paragraph")
        );
        let (_, block_type, text) = &blocks[1];
        assert_eq!(block_type, "paragraph");
        let text: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(text["rich_text"][0]["annotations"]["bold"], json!(true));
        assert_eq!(text["rich_text"][0]["plain_text"], json!("Their paragraph"));
    });
}

#[test]
fn undoing_a_choice_restores_the_text_and_trashes_the_added_blocks() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let original = stored_text_value(&pool).await;
        let mine = json!({ "rich_text": [rich_text("Mine")] });
        let theirs = json!({ "rich_text": [rich_text("Theirs")] });
        let chosen = change_block_text_from_pool(
            &pool,
            change(original.clone(), mine.clone(), vec![theirs], Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(chosen.after["rich_text"][0]["plain_text"], json!("Mine"));
        assert_eq!(live_blocks(&pool).await.len(), 2);

        let undone = change_block_text_from_pool(
            &pool,
            change(
                chosen.after.clone(),
                chosen.before.clone(),
                Vec::new(),
                chosen.inserted.clone(),
            ),
        )
        .await
        .unwrap();

        assert_eq!(undone.after, original);
        assert!(undone.inserted.is_empty());
        let blocks = live_blocks(&pool).await;
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].0, BLOCK_A);

        // An added block that is already gone is skipped, so choosing again still applies.
        let again =
            change_block_text_from_pool(&pool, change(original, mine, Vec::new(), chosen.inserted))
                .await
                .unwrap();
        assert_eq!(again.after["rich_text"][0]["plain_text"], json!("Mine"));
    });
}

#[test]
fn a_change_is_refused_when_the_block_changed_or_is_gone() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let stale = json!({ "rich_text": [rich_text("Not what is stored")] });
        let text = json!({ "rich_text": [rich_text("New")] });

        let refused =
            change_block_text_from_pool(&pool, change(stale, text.clone(), Vec::new(), Vec::new()))
                .await;
        assert!(
            matches!(refused, Err(NotesConflictError::Changed(_))),
            "{refused:?}"
        );
        assert_ne!(stored_text_value(&pool).await, text);

        let current = stored_text_value(&pool).await;
        sqlx::query("UPDATE notes_blocks SET in_trash = 1 WHERE id = ?")
            .bind(BLOCK_A)
            .execute(&pool)
            .await
            .unwrap();
        let gone =
            change_block_text_from_pool(&pool, change(current, text, Vec::new(), Vec::new())).await;
        assert!(
            matches!(gone, Err(NotesConflictError::Resolved(_))),
            "{gone:?}"
        );
    });
}

#[test]
fn a_change_does_not_trash_the_conflicting_block_itself() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let current = stored_text_value(&pool).await;

        let refused = change_block_text_from_pool(
            &pool,
            change(
                current.clone(),
                current.clone(),
                Vec::new(),
                vec![NotesAddedBlock {
                    block_id: BLOCK_A.to_string(),
                    text: current,
                }],
            ),
        )
        .await;

        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(live_blocks(&pool).await.len(), 1);
    });
}

/// Snapshot ids of the page's history that keep set-aside block text, newest first.
async fn set_aside_snapshots(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT id FROM notes_page_history_snapshots WHERE page_id = ? AND reason = ?
         ORDER BY created_time DESC, id DESC",
    )
    .bind(PAGE_A)
    .bind(SET_ASIDE_REASON)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Keeps a second version after the page's block, as Keep both does, and returns the outcome.
async fn keep_both(pool: &SqlitePool) -> crate::conflicts::NotesBlockTextOutcome {
    let current = stored_text_value(pool).await;
    let theirs = json!({ "rich_text": [rich_text("Theirs")] });
    change_block_text_from_pool(
        pool,
        change(current.clone(), current, vec![theirs], Vec::new()),
    )
    .await
    .unwrap()
}

fn undo(outcome: &crate::conflicts::NotesBlockTextOutcome) -> NotesBlockTextChange {
    change(
        outcome.after.clone(),
        outcome.before.clone(),
        Vec::new(),
        outcome.inserted.clone(),
    )
}

#[test]
fn undo_refuses_when_an_added_block_was_edited_since() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let kept = keep_both(&pool).await;
        let added = kept.inserted[0].block_id.clone();
        writes::update_block(
            &pool,
            &added,
            block_update("paragraph", paragraph_payload("Edited later")),
        )
        .await
        .unwrap();

        let refused = change_block_text_from_pool(&pool, undo(&kept)).await;

        assert!(
            matches!(refused, Err(NotesConflictError::Changed(_))),
            "{refused:?}"
        );
        let blocks = live_blocks(&pool).await;
        assert_eq!(blocks.len(), 2);
        assert!(blocks[1].2.contains("Edited later"));
    });
}

#[test]
fn undo_refuses_when_an_added_block_gained_child_blocks() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let kept = keep_both(&pool).await;
        let added = kept.inserted[0].block_id.clone();
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: block_parent(&added),
                after: None,
                children: vec![block(BLOCK_B, "paragraph", paragraph_payload("Nested"))],
            },
        )
        .await
        .unwrap();

        let refused = change_block_text_from_pool(&pool, undo(&kept)).await;

        assert!(
            matches!(refused, Err(NotesConflictError::Changed(_))),
            "{refused:?}"
        );
        let live: Vec<String> = live_blocks(&pool)
            .await
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        assert!(live.contains(&added) && live.contains(&BLOCK_B.to_string()));
    });
}

#[test]
fn an_undone_keep_both_stays_restorable_from_page_history() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let kept = keep_both(&pool).await;
        change_block_text_from_pool(&pool, undo(&kept))
            .await
            .unwrap();
        assert_eq!(live_blocks(&pool).await.len(), 1);

        let snapshot = set_aside_snapshots(&pool).await.remove(0);
        page_history::restore_page_history_snapshot(&pool, PAGE_A, &snapshot)
            .await
            .unwrap();

        let blocks = live_blocks(&pool).await;
        assert_eq!(blocks.len(), 2);
        assert!(blocks[1].2.contains("Theirs"));
    });
}

#[test]
fn discarded_local_text_is_restorable_from_page_history() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let saved = stored_block(&pool).await.1;
        let mine = block_update("paragraph", paragraph_payload("Unsaved typing"));

        let snapshot = record_set_aside_edit_from_pool(&pool, PAGE_A, BLOCK_A, mine)
            .await
            .unwrap()
            .expect("history is on by default");

        assert_eq!(stored_block(&pool).await.1, saved);
        page_history::restore_page_history_snapshot(&pool, PAGE_A, &snapshot)
            .await
            .unwrap();
        let (_, _, plain_text) = stored_block(&pool).await;
        assert_eq!(plain_text, "Unsaved typing");
    });
}

#[test]
fn discarded_local_text_on_a_trashed_block_is_kept_in_page_history() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::trash_block(&pool, BLOCK_A, true).await.unwrap();
        let mine = block_update("paragraph", paragraph_payload("Typed on a removed block"));

        let snapshot = record_set_aside_edit_from_pool(&pool, PAGE_A, BLOCK_A, mine)
            .await
            .unwrap()
            .expect("the trashed block sits directly on the live page");

        page_history::restore_page_history_snapshot(&pool, PAGE_A, &snapshot)
            .await
            .unwrap();
        let blocks = live_blocks(&pool).await;
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].2.contains("Typed on a removed block"));
    });
}

#[test]
fn keeping_both_is_refused_for_a_block_without_rich_text() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        sqlx::query(
            "UPDATE notes_blocks SET type = 'divider', attrs = '{}', text = '{}' WHERE id = ?",
        )
        .bind(BLOCK_A)
        .execute(&pool)
        .await
        .unwrap();
        let version = json!({ "rich_text": [rich_text("Theirs")] });

        let refused = change_block_text_from_pool(
            &pool,
            change(json!({}), json!({}), vec![version], Vec::new()),
        )
        .await;

        assert!(
            matches!(refused, Err(NotesConflictError::Unfit(_))),
            "{refused:?}"
        );
        assert_eq!(live_blocks(&pool).await.len(), 1);
    });
}
