use super::helpers::*;

#[test]
fn a_comment_too_large_to_replicate_is_refused_on_create_and_edit() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let oversized = "a".repeat(ganbaru_sync_contracts::bounds::MAX_TEXT_FIELD_BYTES / 2);
        let create = |id: &str, text: &str| NoteCommentCreate {
            id: id.to_string(),
            parent: Some(page_parent(PAGE_A)),
            discussion_id: None,
            anchor: None,
            rich_text: vec![rich_text(text)],
            attachments: None,
        };

        let refusal = comments::create_comment(&pool, create(COMMENT_A, &oversized))
            .await
            .err()
            .unwrap();
        assert!(
            refusal.starts_with("notes-comment-too-large: "),
            "{refusal}"
        );
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM notes_comments")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, 0);

        comments::create_comment(&pool, create(COMMENT_A, "Short"))
            .await
            .unwrap();
        let comment_a = comment_key(&pool, COMMENT_A).await;
        let refusal = comments::update_comment(
            &pool,
            &comment_a,
            NoteCommentUpdate {
                rich_text: vec![rich_text(&oversized)],
                attachments: None,
            },
        )
        .await
        .err()
        .unwrap();
        assert!(
            refusal.starts_with("notes-comment-too-large: "),
            "{refusal}"
        );
        let text: String = sqlx::query_scalar("SELECT plain_text FROM notes_comments WHERE id = ?")
            .bind(&comment_a)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(text, "Short");
    });
}

#[test]
fn comments_create_reply_resolve_reopen_and_delete() {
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
                rich_text: vec![rich_text("Page note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        let thread_id = thread_value["id"].as_str().unwrap().to_string();
        assert_eq!(thread_value["parent"]["type"], "page_id");
        assert_eq!(
            thread_value["comments"][0]["rich_text"][0]["plain_text"],
            "Page note"
        );

        let replied = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_B.to_string(),
                parent: None,
                discussion_id: Some(thread_id.clone()),
                anchor: None,
                rich_text: vec![rich_text("Reply")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let replied_value = serde_json::to_value(replied).unwrap();
        assert_eq!(replied_value["comments"].as_array().unwrap().len(), 2);

        let updated = comments::update_comment(
            &pool,
            &comment_key(&pool, COMMENT_B).await,
            NoteCommentUpdate {
                rich_text: vec![rich_text("Edited reply")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let updated_value = serde_json::to_value(updated).unwrap();
        assert_eq!(
            updated_value["comments"][1]["rich_text"][0]["plain_text"],
            "Edited reply"
        );

        let resolved = comments::resolve_comment_thread(&pool, &thread_id, true)
            .await
            .unwrap();
        let resolved_value = serde_json::to_value(resolved).unwrap();
        assert_eq!(resolved_value["status"], "resolved");
        assert!(resolved_value["resolved_at"].is_string());

        assert!(
            comments::list_comments(&pool, PAGE_A, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            comments::list_comments(&pool, PAGE_A, true)
                .await
                .unwrap()
                .len(),
            1
        );

        let reopened = comments::resolve_comment_thread(&pool, &thread_id, false)
            .await
            .unwrap();
        let reopened_value = serde_json::to_value(reopened).unwrap();
        assert_eq!(reopened_value["status"], "open");
        assert!(reopened_value["resolved_at"].is_null());

        let after_delete = comments::delete_comment(&pool, &comment_key(&pool, COMMENT_A).await)
            .await
            .unwrap();
        let after_delete_value = serde_json::to_value(after_delete).unwrap();
        assert_eq!(after_delete_value["comments"].as_array().unwrap().len(), 1);
        assert_eq!(
            after_delete_value["comments"][0]["rich_text"][0]["plain_text"],
            "Edited reply"
        );
    });
}

#[test]
fn repeated_resolve_and_reopen_keep_the_first_transition() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::query(
            "INSERT INTO project_groups (id, name, order_key) VALUES ('comments', 'Comments', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO projects (id, name) VALUES ('comments-project', 'Comments'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('comments-project', 'comments', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        create_page(&pool, PAGE_A, BLOCK_A).await;
        sqlx::query("UPDATE notes_pages SET project_id = 'comments-project' WHERE id = ?")
            .bind(PAGE_A)
            .execute(&pool)
            .await
            .unwrap();
        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Status note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_id = serde_json::to_value(thread).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let status_columns = || async {
            sqlx::query_as::<_, (String, Option<String>, Option<String>, String)>(
                "SELECT status, resolved_at, resolved_by, last_edited_time
                 FROM notes_comment_threads WHERE id = ?",
            )
            .bind(&thread_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        };
        let dirty_marks = || async {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM notes_project_history_dirty")
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        let clear_dirty_marks = || async {
            sqlx::query("DELETE FROM notes_project_history_dirty")
                .execute(&pool)
                .await
                .unwrap();
        };

        for resolved in [true, false] {
            clear_dirty_marks().await;
            comments::resolve_comment_thread(&pool, &thread_id, resolved)
                .await
                .unwrap();
            assert_eq!(dirty_marks().await, 1, "a status change marks history");
            let after_first = status_columns().await;
            assert_eq!(after_first.0, if resolved { "resolved" } else { "open" });
            assert_eq!(after_first.1.is_some(), resolved);
            assert_eq!(after_first.2.is_some(), resolved);

            clear_dirty_marks().await;
            comments::resolve_comment_thread(&pool, &thread_id, resolved)
                .await
                .unwrap();
            assert_eq!(
                status_columns().await,
                after_first,
                "a repeated request keeps the recorded transition"
            );
            assert_eq!(
                dirty_marks().await,
                0,
                "a repeated request writes no history"
            );
        }
    });
}

#[test]
fn comments_are_authored_by_the_person_id_and_only_the_author_changes_them() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let local_person_id = {
            let mut connection = pool.acquire().await.unwrap();
            local_user::current_person_id(&mut connection)
                .await
                .unwrap()
        };
        assert!(local_person_id.starts_with("person:"));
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
        let comment_a = comment_key(&pool, COMMENT_A).await;
        let stored_author: String =
            sqlx::query_scalar("SELECT created_by FROM notes_comments WHERE id = ?")
                .bind(&comment_a)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored_author, local_person_id);

        let other_person = format!("person:{}", "A".repeat(32));
        let comment_b = crate::creator_keys::mint(
            crate::creator_keys::COMMENT_KEY_PREFIX,
            &other_person,
            COMMENT_B,
        )
        .unwrap();
        sqlx::query(
            "INSERT INTO notes_comments (id, thread_id, rich_text, plain_text, created_by)
             VALUES (?, ?, '[]', 'Theirs', ?)",
        )
        .bind(&comment_b)
        .bind(&thread_id)
        .bind(&other_person)
        .execute(&pool)
        .await
        .unwrap();

        let edit = comments::update_comment(
            &pool,
            &comment_b,
            NoteCommentUpdate {
                rich_text: vec![rich_text("Forged")],
                attachments: None,
            },
        )
        .await;
        assert_eq!(
            edit.err().as_deref(),
            Some("only the author can change a comment")
        );
        let removal = comments::delete_comment(&pool, &comment_b).await;
        assert_eq!(
            removal.err().as_deref(),
            Some("only the author can change a comment")
        );
        let own_edit = comments::update_comment(
            &pool,
            &comment_a,
            NoteCommentUpdate {
                rich_text: vec![rich_text("Edited")],
                attachments: None,
            },
        )
        .await;
        assert!(own_edit.is_ok());
    });
}

#[test]
fn created_and_duplicated_discussion_rows_are_keyed_to_the_vault_person() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_B,
                    "paragraph",
                    paragraph_payload("Alpha beta gamma"),
                )],
            },
        )
        .await
        .unwrap();
        let person_id = comments::current_local_person_id(&pool).await.unwrap();
        let other_person = format!("person:{}", "A".repeat(32));
        let commits_only_to_vault_person = |key: &str| {
            ganbaru_sync_contracts::key_commits_to(key, &person_id)
                && !ganbaru_sync_contracts::key_commits_to(key, &other_person)
        };

        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(block_parent(BLOCK_B)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Mine")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        let thread_id = thread_value["id"].as_str().unwrap().to_string();
        let comment_id = thread_value["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(thread_id.starts_with("notes-thread:"), "{thread_id}");
        assert!(commits_only_to_vault_person(&thread_id), "{thread_id}");
        assert_eq!(comment_id, comment_key(&pool, COMMENT_A).await);
        assert!(comment_id.starts_with("notes-comment:"), "{comment_id}");
        assert!(comment_id.ends_with(COMMENT_A), "{comment_id}");
        assert!(commits_only_to_vault_person(&comment_id), "{comment_id}");

        let suggestion = suggestions::create_suggestion(
            &pool,
            NoteSuggestionCreate {
                id: SUGGESTION_A.to_string(),
                block_id: BLOCK_B.to_string(),
                range_start: 6,
                range_end: 10,
                original_text: "beta".to_string(),
                proposed_text: "delta".to_string(),
                prefix: "Alpha ".to_string(),
                suffix: " gamma".to_string(),
            },
        )
        .await
        .unwrap();
        let suggestion_id = serde_json::to_value(suggestion).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(suggestion_id, suggestion_key(&pool, SUGGESTION_A).await);
        assert!(
            suggestion_id.starts_with("notes-suggestion:"),
            "{suggestion_id}"
        );
        assert!(
            commits_only_to_vault_person(&suggestion_id),
            "{suggestion_id}"
        );

        writes::duplicate_blocks(
            &pool,
            NoteDuplicateBlocks {
                block_ids: vec![BLOCK_B.to_string()],
                duplicated_block_ids: vec![NoteDuplicatedBlockId {
                    source_id: BLOCK_B.to_string(),
                    duplicate_id: BLOCK_C.to_string(),
                }],
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_B.to_string()),
                before: None,
                include_trashed_sources: None,
            },
        )
        .await
        .unwrap();
        let copies: Vec<(String, String)> = sqlx::query_as(
            "SELECT thread.id, comment.id
             FROM notes_comment_threads AS thread
             JOIN notes_comments AS comment ON comment.thread_id = thread.id
             WHERE thread.parent_block_id = ?",
        )
        .bind(BLOCK_C)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(copies.len(), 1);
        let (copied_thread, copied_comment) = &copies[0];
        assert_ne!(copied_thread, &thread_id);
        assert_ne!(copied_comment, &comment_id);
        assert!(
            copied_thread.starts_with("notes-thread:"),
            "{copied_thread}"
        );
        assert!(
            copied_comment.starts_with("notes-comment:"),
            "{copied_comment}"
        );
        assert!(
            commits_only_to_vault_person(copied_thread),
            "{copied_thread}"
        );
        assert!(
            commits_only_to_vault_person(copied_comment),
            "{copied_comment}"
        );
    });
}

#[test]
fn comment_unread_state_tracks_local_identity() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;

        let local_user_json =
            serde_json::to_value(local_user::load_local_user(&pool).await.unwrap()).unwrap();
        let local_user_id = local_user_json["id"].as_str().unwrap().to_string();
        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Remote note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        let thread_id = thread_value["id"].as_str().unwrap().to_string();
        assert_eq!(thread_value["unread"], false);
        let comment_a = comment_key(&pool, COMMENT_A).await;

        sqlx::query("DELETE FROM notes_comment_thread_reads WHERE thread_id = ? AND person_id = ?")
            .bind(&thread_id)
            .bind(&local_user_id)
            .execute(&pool)
            .await
            .unwrap();
        // Authorship and creation time are immutable, so the remote comment replaces the row.
        let (rich_text_json, plain_text): (String, String) =
            sqlx::query_as("SELECT rich_text, plain_text FROM notes_comments WHERE id = ?")
                .bind(&comment_a)
                .fetch_one(&pool)
                .await
                .unwrap();
        sqlx::query("DELETE FROM notes_comments WHERE id = ?")
            .bind(&comment_a)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO notes_comments (
                 id, thread_id, rich_text, plain_text, created_by, display_name, created_time,
                 last_edited_time
             )
             VALUES (?, ?, ?, ?, ?, ?, '2000-01-01T00:00:00.000Z', '2000-01-01T00:00:00.000Z')",
        )
        .bind(&comment_a)
        .bind(&thread_id)
        .bind(rich_text_json)
        .bind(plain_text)
        .bind("99999999-9999-4999-8999-999999999999")
        .bind(json!({"type": "user", "resolved_name": "Reviewer"}).to_string())
        .execute(&pool)
        .await
        .unwrap();

        let unread = comments::list_comments(&pool, PAGE_A, false).await.unwrap();
        let unread_value = serde_json::to_value(unread).unwrap();
        assert_eq!(unread_value[0]["unread"], true);

        let marked = comments::mark_comment_threads_read(
            &pool,
            NoteCommentThreadReadUpdate {
                page_id: PAGE_A.to_string(),
                discussion_ids: vec![thread_id.clone()],
                include_resolved: Some(false),
            },
        )
        .await
        .unwrap();
        let marked_value = serde_json::to_value(marked).unwrap();
        assert_eq!(marked_value[0]["unread"], false);

        let replied = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_B.to_string(),
                parent: None,
                discussion_id: Some(thread_id.clone()),
                anchor: None,
                rich_text: vec![rich_text("Local follow-up")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let replied_value = serde_json::to_value(replied).unwrap();
        assert_eq!(replied_value["unread"], false);

        sqlx::query(
            "UPDATE notes_comments
             SET last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 second')
             WHERE id = ?",
        )
        .bind(&comment_a)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE notes_comment_threads
             SET last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 second')
             WHERE id = ?",
        )
        .bind(&thread_id)
        .execute(&pool)
        .await
        .unwrap();

        let edited = comments::list_comments(&pool, PAGE_A, false).await.unwrap();
        let edited_value = serde_json::to_value(edited).unwrap();
        assert_eq!(edited_value[0]["unread"], true);
    });
}

#[test]
fn block_comments_attach_to_visible_blocks() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(BLOCK_B, "paragraph", paragraph_payload("Anchored"))],
            },
        )
        .await
        .unwrap();

        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_C.to_string(),
                parent: Some(block_parent(BLOCK_B)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Block note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        assert_eq!(thread_value["parent"]["type"], "block_id");
        assert_eq!(thread_value["block_id"], BLOCK_B);

        let threads = comments::list_comments(&pool, PAGE_A, false).await.unwrap();
        assert_eq!(threads.len(), 1);

        writes::trash_block(&pool, BLOCK_B, true).await.unwrap();
        assert!(
            comments::list_comments(&pool, PAGE_A, false)
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn inline_comment_anchors_persist_on_block_threads() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_B,
                    "paragraph",
                    paragraph_payload("Alpha beta gamma"),
                )],
            },
        )
        .await
        .unwrap();

        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(block_parent(BLOCK_B)),
                discussion_id: None,
                anchor: Some(NoteCommentAnchorCreate {
                    start: 6,
                    end: 10,
                    text: "beta".to_string(),
                    prefix: "Alpha ".to_string(),
                    suffix: " gamma".to_string(),
                }),
                rich_text: vec![rich_text("Inline note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        let thread_id = thread_value["id"].as_str().unwrap();
        assert_eq!(thread_value["parent"]["type"], "block_id");
        assert_eq!(thread_value["anchor"]["type"], "text_range");
        assert_eq!(thread_value["anchor"]["block_id"], BLOCK_B);
        assert_eq!(thread_value["anchor"]["start"], 6);
        assert_eq!(thread_value["anchor"]["end"], 10);
        assert_eq!(thread_value["anchor"]["text"], "beta");

        let listed = comments::list_comments(&pool, PAGE_A, false).await.unwrap();
        let listed_value = serde_json::to_value(listed).unwrap();
        assert_eq!(listed_value[0]["anchor"]["text"], "beta");

        let reply_with_anchor = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_B.to_string(),
                parent: None,
                discussion_id: Some(thread_id.to_string()),
                anchor: Some(NoteCommentAnchorCreate {
                    start: 0,
                    end: 4,
                    text: "beta".to_string(),
                    prefix: String::new(),
                    suffix: String::new(),
                }),
                rich_text: vec![rich_text("Reply")],
                attachments: None,
            },
        )
        .await;
        assert_eq!(
            reply_with_anchor.err().as_deref(),
            Some("inline comment anchors can only start new block comment threads")
        );
    });
}

#[test]
fn block_comments_and_suggestions_follow_a_block_moved_to_another_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_C).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_B,
                    "paragraph",
                    paragraph_payload("Alpha beta gamma"),
                )],
            },
        )
        .await
        .unwrap();
        comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(block_parent(BLOCK_B)),
                discussion_id: None,
                anchor: Some(NoteCommentAnchorCreate {
                    start: 6,
                    end: 10,
                    text: "beta".to_string(),
                    prefix: "Alpha ".to_string(),
                    suffix: " gamma".to_string(),
                }),
                rich_text: vec![rich_text("Inline note")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        suggestions::create_suggestion(
            &pool,
            NoteSuggestionCreate {
                id: COMMENT_B.to_string(),
                block_id: BLOCK_B.to_string(),
                range_start: 6,
                range_end: 10,
                original_text: "beta".to_string(),
                proposed_text: "delta".to_string(),
                prefix: "Alpha ".to_string(),
                suffix: " gamma".to_string(),
            },
        )
        .await
        .unwrap();

        writes::move_block(
            &pool,
            BLOCK_B,
            NoteMoveBlock {
                parent: page_parent(PAGE_B),
                after: None,
                before: None,
            },
        )
        .await
        .unwrap();

        for table in [
            "notes_comment_threads",
            "notes_comment_thread_anchors",
            "notes_suggestions",
        ] {
            let pages: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT DISTINCT page_id FROM {table}"
            )))
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(pages, vec![PAGE_B.to_string()], "{table}");
        }
    });
}

#[test]
fn comment_reactions_toggle_per_person_and_group_by_emoji() {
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
                rich_text: vec![rich_text("Looks good")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_id = serde_json::to_value(thread).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let comment_a = comment_key(&pool, COMMENT_A).await;

        comments::toggle_comment_reaction(&pool, &comment_a, "👍")
            .await
            .unwrap();
        let reacted = comments::toggle_comment_reaction(&pool, &comment_a, " 🎉 ")
            .await
            .unwrap();
        let reactions = serde_json::to_value(reacted).unwrap()["comments"][0]["reactions"].clone();
        assert_eq!(reactions[0]["emoji"], "👍");
        assert_eq!(reactions[0]["count"], 1);
        assert_eq!(reactions[0]["reacted_by_me"], true);
        assert_eq!(reactions[0]["names"], json!(["You"]));
        assert_eq!(reactions[1]["emoji"], "🎉");

        sqlx::query(
            "INSERT INTO notes_comment_reactions
                 (comment_id, created_by, display_name, emoji, sync_key)
             VALUES (?, 'person-b', '{\"type\":\"user\",\"resolved_name\":\"Bea\"}', '👍', ?)",
        )
        .bind(&comment_a)
        .bind(
            crate::sync_keys::COMMENT_REACTIONS
                .key(&[comment_a.as_str(), "person-b", "👍"])
                .unwrap(),
        )
        .execute(&pool)
        .await
        .unwrap();
        let removed = comments::toggle_comment_reaction(&pool, &comment_a, "👍")
            .await
            .unwrap();
        let reactions = serde_json::to_value(removed).unwrap()["comments"][0]["reactions"].clone();
        assert_eq!(reactions[0]["emoji"], "🎉");
        assert_eq!(reactions[1]["emoji"], "👍");
        assert_eq!(reactions[1]["count"], 1);
        assert_eq!(reactions[1]["reacted_by_me"], false);
        assert_eq!(reactions[1]["names"], json!(["Bea"]));

        for invalid in ["", "  ", "ok", "👍 👍", "\u{7}", "12"] {
            assert_eq!(
                comments::toggle_comment_reaction(&pool, &comment_a, invalid)
                    .await
                    .err()
                    .as_deref(),
                Some("comment reaction must be one emoji"),
                "{invalid:?} should be rejected"
            );
        }
        comments::toggle_comment_reaction(&pool, &comment_a, "1️⃣")
            .await
            .unwrap();

        comments::resolve_comment_thread(&pool, &thread_id, true)
            .await
            .unwrap();
        assert_eq!(
            comments::toggle_comment_reaction(&pool, &comment_a, "🎉")
                .await
                .err()
                .as_deref(),
            Some("resolved comment threads cannot receive reactions")
        );
        comments::resolve_comment_thread(&pool, &thread_id, false)
            .await
            .unwrap();

        comments::delete_comment(&pool, &comment_a).await.unwrap();
        assert_eq!(
            comments::toggle_comment_reaction(&pool, &comment_a, "🎉")
                .await
                .err()
                .as_deref(),
            Some("notes comment not found")
        );
    });
}

#[test]
fn comment_reactions_limit_distinct_emoji_per_comment() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Many reactions")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let comment_a = comment_key(&pool, COMMENT_A).await;
        let emoji = [
            "😀", "😁", "😂", "🤣", "😃", "😄", "😅", "😆", "😉", "😊", "😋", "😎", "😍", "😘",
            "🥰", "😗", "😙", "😚", "🙂", "🤗",
        ];
        for value in emoji {
            comments::toggle_comment_reaction(&pool, &comment_a, value)
                .await
                .unwrap();
        }
        assert!(
            comments::toggle_comment_reaction(&pool, &comment_a, "🤩")
                .await
                .err()
                .is_some_and(|error| error.contains("limited to 20 different reactions"))
        );
        comments::toggle_comment_reaction(&pool, &comment_a, "😀")
            .await
            .unwrap();
        comments::toggle_comment_reaction(&pool, &comment_a, "🤩")
            .await
            .unwrap();
    });
}

#[test]
fn comment_thread_mute_is_per_person_state() {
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
                rich_text: vec![rich_text("Quiet please")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_value = serde_json::to_value(thread).unwrap();
        assert_eq!(thread_value["muted"], false);
        let thread_id = thread_value["id"].as_str().unwrap().to_string();

        let muted = comments::set_comment_thread_muted(&pool, &thread_id, true)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(muted).unwrap()["muted"], true);
        comments::set_comment_thread_muted(&pool, &thread_id, true)
            .await
            .unwrap();
        let listed = comments::list_comments(&pool, PAGE_A, false).await.unwrap();
        assert_eq!(serde_json::to_value(listed).unwrap()[0]["muted"], true);

        let unmuted = comments::set_comment_thread_muted(&pool, &thread_id, false)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(unmuted).unwrap()["muted"], false);
        assert!(
            comments::set_comment_thread_muted(&pool, PAGE_B, true)
                .await
                .is_err()
        );
    });
}
