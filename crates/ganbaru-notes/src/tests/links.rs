use super::helpers::*;

#[test]
fn aliases_resolve_local_links_backlinks_and_search() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        let alias_url = "http://localhost:1420/?view=notes#notes?alias=Legacy%20Target";
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_C,
                    "paragraph",
                    json!({
                        "rich_text": [linked_rich_text("Legacy Target", alias_url)],
                        "color": "default"
                    }),
                )],
            },
        )
        .await
        .unwrap();

        let unresolved = links::list_unresolved_links(&pool, PAGE_A).await.unwrap();
        let unresolved_json = serde_json::to_value(&unresolved).unwrap();
        assert_eq!(unresolved_json.as_array().unwrap().len(), 1);
        assert_eq!(unresolved_json[0]["raw_target"], "Legacy Target");

        links::add_page_alias(
            &pool,
            PAGE_B,
            NotePageAliasCreate {
                id: BLOCK_D.to_string(),
                alias: "Legacy Target".to_string(),
            },
            async |_, _| Ok(false),
        )
        .await
        .unwrap();

        assert!(
            links::list_unresolved_links(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );
        let backlinks = links::backlinks::list_backlinks(&pool, PAGE_B)
            .await
            .unwrap();
        let backlinks_json = serde_json::to_value(backlinks).unwrap();
        assert!(backlinks_json.as_array().unwrap().iter().any(|backlink| {
            backlink["source_page"]["id"] == PAGE_A
                && backlink["source_block_id"] == BLOCK_C
                && backlink["reference_type"] == "link"
        }));
        let search_results = search::search(&pool, "Legacy Target", Some(10), false)
            .await
            .unwrap();
        let search_json = serde_json::to_value(search_results).unwrap();
        assert!(
            search_json
                .as_array()
                .unwrap()
                .iter()
                .any(|result| result["type"] == "page" && result["page"]["id"] == PAGE_B)
        );
    });
}

#[test]
fn resolving_unresolved_links_rewrites_source_urls() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        let alias_url = "http://localhost:1420/?view=notes#notes?target=Missing%20Target";
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_C,
                    "paragraph",
                    json!({
                        "rich_text": [linked_rich_text("Missing Target", alias_url)],
                        "color": "default"
                    }),
                )],
            },
        )
        .await
        .unwrap();

        let unresolved = links::list_unresolved_links(&pool, PAGE_A).await.unwrap();
        let unresolved_json = serde_json::to_value(&unresolved).unwrap();
        let link_id = unresolved_json[0]["id"].as_str().unwrap();
        let remaining = links::resolve_unresolved_link(
            &pool,
            link_id,
            NoteUnresolvedLinkResolve {
                target_page_id: PAGE_B.to_string(),
            },
        )
        .await
        .unwrap();

        assert!(remaining.is_empty());
        let payload: String =
            sqlx::query_scalar("SELECT json_patch(attrs, text) FROM notes_blocks WHERE id = ?")
                .bind(BLOCK_C)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(payload.contains(&format!("#notes?page={PAGE_B}")));
        assert!(!payload.contains("Missing%20Target"));

        let backlinks = links::backlinks::list_backlinks(&pool, PAGE_B)
            .await
            .unwrap();
        let backlinks_json = serde_json::to_value(backlinks).unwrap();
        assert!(backlinks_json.as_array().unwrap().iter().any(|backlink| {
            backlink["source_page"]["id"] == PAGE_A
                && backlink["source_block_id"] == BLOCK_C
                && backlink["reference_type"] == "link"
        }));
    });
}

/// Whether page `target` lists a link from block `source_block` among its backlinks.
async fn has_backlink_from(pool: &SqlitePool, target: &str, source_block: &str) -> bool {
    let backlinks = links::backlinks::list_backlinks(pool, target)
        .await
        .unwrap();
    serde_json::to_value(backlinks)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|backlink| backlink["source_block_id"] == source_block)
}

#[test]
fn a_name_in_a_shared_page_resolves_only_within_its_space() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        create_page(&pool, PAGE_C, BLOCK_C).await;
        writes::move_page(
            &pool,
            PAGE_C,
            NoteMovePage {
                parent: page_parent(PAGE_A),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        // Page A roots a shared space, still binding; page C sits under it and page B is personal.
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
             VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
             VALUES (x'0123456789abcdef0123456789abcdef', 'vault', 'shared',
                     (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state)
             VALUES ('notes_page', ?, x'0123456789abcdef0123456789abcdef', 'pending')",
        )
        .bind(PAGE_A)
        .execute(&pool)
        .await
        .unwrap();
        let alias_url = "http://localhost:1420/?view=notes#notes?alias=Legacy%20Target";
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: page_parent(PAGE_A),
                after: Some(BLOCK_A.to_string()),
                children: vec![block(
                    BLOCK_D,
                    "paragraph",
                    json!({
                        "rich_text": [linked_rich_text("Legacy Target", alias_url)],
                        "color": "default"
                    }),
                )],
            },
        )
        .await
        .unwrap();
        links::add_page_alias(
            &pool,
            PAGE_B,
            NotePageAliasCreate {
                id: BLOCK_E.to_string(),
                alias: "Legacy Target".to_string(),
            },
            async |_, _| Ok(false),
        )
        .await
        .unwrap();

        // A personal page's name never answers a link in the shared page.
        assert!(!has_backlink_from(&pool, PAGE_B, BLOCK_D).await);
        let unresolved = links::list_unresolved_links(&pool, PAGE_A).await.unwrap();
        let unresolved_json = serde_json::to_value(&unresolved).unwrap();
        assert_eq!(unresolved_json.as_array().unwrap().len(), 1);
        let link_id = unresolved_json[0]["id"].as_str().unwrap();
        let refused = links::resolve_unresolved_link(
            &pool,
            link_id,
            NoteUnresolvedLinkResolve {
                target_page_id: PAGE_B.to_string(),
            },
        )
        .await;
        assert!(refused.is_err());

        // The same name on a page of the shared space resolves the link there.
        links::add_page_alias(
            &pool,
            PAGE_C,
            NotePageAliasCreate {
                id: BLOCK_F.to_string(),
                alias: "Legacy Target".to_string(),
            },
            async |_, _| Ok(false),
        )
        .await
        .unwrap();
        assert!(has_backlink_from(&pool, PAGE_C, BLOCK_D).await);
        assert!(!has_backlink_from(&pool, PAGE_B, BLOCK_D).await);
        assert!(
            links::list_unresolved_links(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn a_page_name_its_space_holds_is_refused_inside_the_write() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        let name = |id: &str| NotePageAliasCreate {
            id: id.to_string(),
            alias: "Home".to_string(),
        };
        links::add_page_alias(&pool, PAGE_B, name(BLOCK_C), async |_, holders| {
            assert!(
                holders.is_empty(),
                "the space check runs only on a held name"
            );
            Ok(true)
        })
        .await
        .unwrap();

        let refused = links::add_page_alias(&pool, PAGE_A, name(BLOCK_D), async |conn, holders| {
            assert_eq!(holders, vec![PAGE_B.to_string()]);
            // The check reads through the write transaction.
            let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes_page_aliases")
                .fetch_one(&mut *conn)
                .await
                .map_err(|error| error.to_string())?;
            assert_eq!(held, 1);
            Ok(true)
        })
        .await;
        assert_eq!(refused.err().as_deref(), Some(links::PAGE_ALIAS_TAKEN));
        assert!(
            links::list_page_aliases(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );

        let errored = links::add_page_alias(&pool, PAGE_A, name(BLOCK_D), async |_, _| {
            Err("space check failed".to_string())
        })
        .await;
        assert_eq!(errored.err().as_deref(), Some("space check failed"));
        assert!(
            links::list_page_aliases(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );

        links::add_page_alias(&pool, PAGE_A, name(BLOCK_D), async |_, _| Ok(false))
            .await
            .unwrap();
        assert_eq!(
            links::list_page_aliases(&pool, PAGE_A).await.unwrap().len(),
            1
        );
    });
}

/// Reads when each link index state was last written, unresolved links first, then backlinks.
async fn link_indexes_rebuilt_at(pool: &SqlitePool) -> (String, String) {
    let unresolved = sqlx::query_scalar(
        "SELECT updated_at FROM notes_unresolved_link_index_state WHERE key = 'source_fingerprint'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let backlinks = sqlx::query_scalar(
        "SELECT updated_at FROM notes_backlink_index_state WHERE key = 'source_fingerprint'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (unresolved, backlinks)
}

#[test]
fn link_indexes_without_links_are_not_rebuilt_on_every_read() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;

        assert!(
            links::list_unresolved_links(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            links::backlinks::list_backlinks(&pool, PAGE_A)
                .await
                .unwrap()
                .is_empty()
        );
        sqlx::query(
            "UPDATE notes_unresolved_link_index_state SET updated_at = 'marked'
             WHERE key = 'source_fingerprint'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE notes_backlink_index_state SET updated_at = 'marked'
             WHERE key = 'source_fingerprint'",
        )
        .execute(&pool)
        .await
        .unwrap();

        links::list_unresolved_links(&pool, PAGE_A).await.unwrap();
        links::backlinks::list_backlinks(&pool, PAGE_A)
            .await
            .unwrap();

        assert_eq!(
            link_indexes_rebuilt_at(&pool).await,
            ("marked".to_string(), "marked".to_string())
        );
    });
}
