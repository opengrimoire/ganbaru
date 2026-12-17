use super::helpers::*;

#[test]
fn mention_notifications_sync_blocks_comments_and_delivery_state() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;

        let local_user_json =
            serde_json::to_value(local_user::load_local_user(&pool).await.unwrap()).unwrap();
        let local_user_id = local_user_json["id"].as_str().unwrap().to_string();

        writes::update_block(
            &pool,
            BLOCK_A,
            block_update(
                "paragraph",
                json!({
                    "rich_text": [
                        rich_text("Plan "),
                        date_mention("2026-07-05", "Sunday", true),
                        rich_text(" with "),
                        user_mention(&local_user_id, "Alice"),
                        rich_text(" on "),
                        project_task_mention(BLOCK_B, "Task")
                    ],
                    "color": "default"
                }),
            ),
        )
        .await
        .unwrap();
        comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Ping "), user_mention(&local_user_id, "Alice")],
                attachments: None,
            },
        )
        .await
        .unwrap();

        let pending = mention_notifications::list_pending(&pool).await.unwrap();
        let pending_json = serde_json::to_value(&pending).unwrap();
        assert!(pending_json[0]["project_name"].is_null());
        assert!(pending_json[0]["project_picture"].is_null());
        sqlx::query(
            "INSERT INTO projects (id, name, color, icon_name, icon_enabled, image_path,
                 image_byte_size, image_center_x, image_center_y, image_zoom, image_enabled)
             VALUES ('project-a', 'Project A', 7, 'sprout', 1, 'project-icons/a.png',
                 1024, 2500, 7500, 12000, 0);
             UPDATE notes_pages SET project_id = 'project-a' WHERE id = ?1",
        )
        .bind(PAGE_A)
        .execute(&pool)
        .await
        .unwrap();
        let in_project =
            serde_json::to_value(mention_notifications::list_pending(&pool).await.unwrap())
                .unwrap();
        assert_eq!(in_project[0]["project_name"], "Project A");
        assert_eq!(
            in_project[0]["project_picture"],
            json!({
                "color": 7,
                "icon_name": "sprout",
                "icon_shown": true,
                "image": {
                    "path": "project-icons/a.png",
                    "center_x": 2500,
                    "center_y": 7500,
                    "zoom": 12000,
                    "shown": false
                }
            })
        );
        let mut kinds = pending_json
            .as_array()
            .unwrap()
            .iter()
            .map(|notification| notification["kind"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        kinds.sort();
        assert_eq!(
            kinds,
            vec![
                "reminder".to_string(),
                "task_mention".to_string(),
                "user_mention".to_string(),
                "user_mention".to_string(),
            ]
        );
        let comment_a = comment_key(&pool, COMMENT_A).await;
        assert!(pending_json.as_array().unwrap().iter().any(|notification| {
            notification["source_type"] == "comment"
                && notification["comment_id"] == comment_a.as_str()
                && notification["page_title"] == "First page"
        }));

        let reminder_id = pending_json
            .as_array()
            .unwrap()
            .iter()
            .find(|notification| notification["kind"] == "reminder")
            .and_then(|notification| notification["id"].as_str())
            .unwrap()
            .to_string();
        let after_delivery = mention_notifications::mark_delivered(
            &pool,
            NoteMentionNotificationDeliveryUpdate {
                ids: vec![reminder_id.clone()],
            },
        )
        .await
        .unwrap();
        let after_delivery_json = serde_json::to_value(&after_delivery).unwrap();
        assert!(
            !after_delivery_json
                .as_array()
                .unwrap()
                .iter()
                .any(|notification| notification["id"] == reminder_id)
        );

        writes::update_block(
            &pool,
            BLOCK_A,
            block_update("paragraph", paragraph_payload("No mentions")),
        )
        .await
        .unwrap();
        let after_block_clear =
            serde_json::to_value(mention_notifications::list_pending(&pool).await.unwrap())
                .unwrap();
        assert_eq!(after_block_clear.as_array().unwrap().len(), 1);
        assert_eq!(after_block_clear[0]["source_type"], "comment");
    });
}

#[test]
fn reminder_offsets_follow_the_mention_without_rearming_delivered_reminders() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let save = |start: &'static str, minutes_before: Option<i64>| {
            let pool = pool.clone();
            async move {
                let mut mention = date_mention(start, "Remind", true);
                if let Some(minutes) = minutes_before {
                    mention["mention"]["date"]["ganbaru_reminder"]["minutes_before"] =
                        json!(minutes);
                }
                writes::update_block(
                    &pool,
                    BLOCK_A,
                    block_update(
                        "paragraph",
                        json!({ "rich_text": [mention], "color": "default" }),
                    ),
                )
                .await
                .unwrap();
                serde_json::to_value(mention_notifications::list_pending(&pool).await.unwrap())
                    .unwrap()
            }
        };

        let at_date = save("2026-07-05T15:00", None).await;
        assert_eq!(at_date[0]["remind_minutes_before"], 0);
        let early = save("2026-07-05T15:00", Some(30)).await;
        assert_eq!(early.as_array().unwrap().len(), 1);
        assert_eq!(early[0]["trigger_at"], "2026-07-05T15:00");
        assert_eq!(early[0]["remind_minutes_before"], 30);

        let id = early[0]["id"].as_str().unwrap().to_string();
        mention_notifications::mark_delivered(
            &pool,
            NoteMentionNotificationDeliveryUpdate { ids: vec![id] },
        )
        .await
        .unwrap();
        assert!(
            save("2026-07-05T15:00", Some(60))
                .await
                .as_array()
                .unwrap()
                .is_empty()
        );

        let moved = save("2026-07-06T09:00", Some(60)).await;
        assert_eq!(moved.as_array().unwrap().len(), 1);
        assert_eq!(moved[0]["remind_minutes_before"], 60);
    });
}

#[test]
fn page_levels_and_discussion_mutes_suppress_pending_notifications() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let local_user_json =
            serde_json::to_value(local_user::load_local_user(&pool).await.unwrap()).unwrap();
        let local_user_id = local_user_json["id"].as_str().unwrap().to_string();
        writes::update_block(
            &pool,
            BLOCK_A,
            block_update(
                "paragraph",
                json!({
                    "rich_text": [
                        date_mention("2026-07-05", "Sunday", true),
                        user_mention(&local_user_id, "Alice")
                    ],
                    "color": "default"
                }),
            ),
        )
        .await
        .unwrap();
        let thread = comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Ping "), user_mention(&local_user_id, "Alice")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        let thread_id = serde_json::to_value(thread).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let suppressed_by_source = |pending: serde_json::Value| {
            let mut entries = pending
                .as_array()
                .unwrap()
                .iter()
                .map(|notification| {
                    (
                        format!(
                            "{}:{}",
                            notification["source_type"].as_str().unwrap(),
                            notification["kind"].as_str().unwrap()
                        ),
                        notification["suppressed"].as_bool().unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            entries.sort();
            entries
        };
        let pending = || async {
            serde_json::to_value(mention_notifications::list_pending(&pool).await.unwrap()).unwrap()
        };

        let settings = mention_notifications::page_notification_settings(&pool, PAGE_A)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(settings).unwrap()["level"], "all");
        assert_eq!(
            suppressed_by_source(pending().await),
            vec![
                ("block:reminder".to_string(), false),
                ("block:user_mention".to_string(), false),
                ("comment:user_mention".to_string(), false),
            ]
        );

        mention_notifications::set_page_notification_level(&pool, PAGE_A, "mentions")
            .await
            .unwrap();
        assert_eq!(
            suppressed_by_source(pending().await),
            vec![
                ("block:reminder".to_string(), true),
                ("block:user_mention".to_string(), false),
                ("comment:user_mention".to_string(), false),
            ]
        );

        comments::set_comment_thread_muted(&pool, &thread_id, true)
            .await
            .unwrap();
        assert_eq!(
            suppressed_by_source(pending().await),
            vec![
                ("block:reminder".to_string(), true),
                ("block:user_mention".to_string(), false),
                ("comment:user_mention".to_string(), true),
            ]
        );

        let silenced = mention_notifications::set_page_notification_level(&pool, PAGE_A, " none ")
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(silenced).unwrap()["level"], "none");
        assert!(
            suppressed_by_source(pending().await)
                .iter()
                .all(|(_, suppressed)| *suppressed)
        );

        let reset = mention_notifications::set_page_notification_level(&pool, PAGE_A, "all")
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(reset).unwrap()["level"], "all");
        let stored: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM notes_page_notification_settings")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, 0, "the default level is not stored");

        assert!(
            mention_notifications::set_page_notification_level(&pool, PAGE_A, "invite")
                .await
                .is_err()
        );
        assert!(
            mention_notifications::page_notification_settings(&pool, PAGE_B)
                .await
                .is_err()
        );
    });
}

#[test]
fn a_mention_of_another_person_does_not_notify_the_local_person() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let local_user_json =
            serde_json::to_value(local_user::load_local_user(&pool).await.unwrap()).unwrap();
        let local_user_id = local_user_json["id"].as_str().unwrap().to_string();
        let other_person = format!("person:{}", "B".repeat(32));

        writes::update_block(
            &pool,
            BLOCK_A,
            block_update(
                "paragraph",
                json!({
                    "rich_text": [
                        rich_text("Hello "),
                        user_mention(&other_person, "Bob"),
                        rich_text(" and "),
                        user_mention(&local_user_id, "Alice")
                    ],
                    "color": "default"
                }),
            ),
        )
        .await
        .unwrap();

        let pending = mention_notifications::list_pending(&pool).await.unwrap();
        let pending_json = serde_json::to_value(&pending).unwrap();
        let targets = pending_json
            .as_array()
            .unwrap()
            .iter()
            .filter(|notification| notification["kind"] == "user_mention")
            .map(|notification| notification["target_id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(targets, vec![local_user_id]);
    });
}

/// Records that the device `device` of `person` wrote the newest version of `key` in a shared
/// space, as applying that person's operations does.
async fn record_shared_version(
    pool: &SqlitePool,
    table: ganbaru_sync_contracts::TableId,
    key: &str,
    device: u8,
    person: &ganbaru_contacts::PersonPublicKey,
) {
    let mut tx = pool.begin().await.unwrap();
    for statement in [
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (zeroblob(16), 'vault', 0)",
        "INSERT OR IGNORE INTO sync_spaces
             (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (X'01010101010101010101010101010101', 'vault', 'shared', zeroblob(16), 0)",
    ] {
        sqlx::query(statement).execute(&mut *tx).await.unwrap();
    }
    let writer = [device; 16];
    let unique_key = [device; 32];
    sqlx::query(
        "INSERT INTO sync_devices
             (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
              person_key)
         VALUES (X'01010101010101010101010101010101', ?1, ?2, ?2, 'desktop', 'member', 0, ?3)",
    )
    .bind(format!("device-{device}"))
    .bind(unique_key.as_slice())
    .bind(person.as_bytes().as_slice())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_writers
             (space_id, writer_id, public_key, device_id, certificate, state, stored_seq,
              applied_seq, head_hash, head_clock, created_at_ms)
         VALUES (X'01010101010101010101010101010101', ?1, ?2, ?3, X'00', 'active', 1, 1, ?2, 1, 0)",
    )
    .bind(writer.as_slice())
    .bind(unique_key.as_slice())
    .bind(format!("device-{device}"))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, ?, X'01010101010101010101010101010101', 'live')",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_register_versions
             (table_id, row_key, group_id, writer_id, seq, clock, value_hash)
         VALUES (?, ?, 0, ?, 1, 1, zeroblob(32))",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .bind(writer.as_slice())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[test]
fn recent_person_mentions_list_only_what_another_person_wrote() {
    use ganbaru_sync::manifest::vault::notes::{BLOCKS_TABLE, COMMENTS_TABLE};
    crate::test_block_on(async {
        const ALWAYS: &str = "2000-01-01T00:00:00.000Z";
        let pool = migrated_memory_pool().await;
        let local_user =
            serde_json::to_value(local_user::load_local_user(&pool).await.unwrap()).unwrap();
        let local_id = local_user["id"].as_str().unwrap().to_string();
        let own_key: String = sqlx::query_scalar("SELECT public_key FROM contacts_local_identity")
            .fetch_one(&pool)
            .await
            .unwrap();
        let own_key = ganbaru_contacts::PersonPublicKey::from_text(&own_key).unwrap();
        let other = ganbaru_contacts::PersonPublicKey::from_bytes([7; 32]);

        for (page, block) in [(PAGE_A, BLOCK_A), (PAGE_B, BLOCK_B)] {
            create_page(&pool, page, block).await;
            writes::update_block(
                &pool,
                block,
                block_update(
                    "paragraph",
                    json!({
                        "rich_text": [rich_text("Ask "), user_mention(&local_id, "Alice")],
                        "color": "default"
                    }),
                ),
            )
            .await
            .unwrap();
        }
        comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Ping "), user_mention(&local_id, "Alice")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        assert!(
            mention_notifications::list_recent_person_mentions(&pool, ALWAYS)
                .await
                .unwrap()
                .is_empty(),
            "a mention no chain attributes stays out"
        );

        record_shared_version(&pool, BLOCKS_TABLE, BLOCK_A, 2, &other).await;
        record_shared_version(&pool, BLOCKS_TABLE, BLOCK_B, 3, &own_key).await;
        let comment = comment_key(&pool, COMMENT_A).await;
        record_shared_version(&pool, COMMENTS_TABLE, &comment, 4, &other).await;

        let recent = serde_json::to_value(
            mention_notifications::list_recent_person_mentions(&pool, ALWAYS)
                .await
                .unwrap(),
        )
        .unwrap();
        let mut sources = recent
            .as_array()
            .unwrap()
            .iter()
            .map(|mention| {
                assert_eq!(mention["author_person_id"], other.contact_id());
                assert_eq!(mention["author_key"], other.to_text());
                assert!(mention["author_name"].is_null());
                assert_eq!(mention["page_id"], PAGE_A);
                mention["source_type"].as_str().unwrap().to_string()
            })
            .collect::<Vec<_>>();
        sources.sort();
        assert_eq!(sources, ["block", "comment"]);

        mention_notifications::mark_delivered(
            &pool,
            NoteMentionNotificationDeliveryUpdate {
                ids: recent
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|mention| mention["id"].as_str().unwrap().to_string())
                    .collect(),
            },
        )
        .await
        .unwrap();
        let count = |since: &'static str| {
            let pool = pool.clone();
            async move {
                mention_notifications::list_recent_person_mentions(&pool, since)
                    .await
                    .unwrap()
                    .len()
            }
        };
        assert_eq!(count(ALWAYS).await, 2, "delivery keeps a mention listed");
        assert_eq!(count("2999-01-01T00:00:00.000Z").await, 0);

        mention_notifications::set_page_notification_level(&pool, PAGE_A, "none")
            .await
            .unwrap();
        assert_eq!(count(ALWAYS).await, 0, "a silenced page stays out");
    });
}
