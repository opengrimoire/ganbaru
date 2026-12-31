use super::*;
use sqlx::sqlite::SqlitePoolOptions;

/// Runs persistence tests on a single-thread runtime without platform initialization.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create quick notes test runtime")
        .block_on(future)
}

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

fn runs(content: &str) -> Vec<QuickNoteTextRun> {
    vec![QuickNoteTextRun {
        content: content.to_string(),
        bold: false,
        italic: false,
        underline: false,
        heading: 0,
    }]
}

fn note(id: &str, body: &str) -> QuickNoteWrite {
    QuickNoteWrite {
        id: id.to_string(),
        title: id.to_string(),
        runs: runs(body),
        images: Vec::new(),
        recordings: Vec::new(),
        color: 0,
        background: None,
        tag_id: None,
        pinned: false,
    }
}

async fn create(pool: &SqlitePool, id: &str, body: &str) -> QuickNoteRead {
    create_from_pool(pool, note(id, body)).await.unwrap()
}

fn revision(id: &str, expected_revision: i64) -> QuickNoteRevisionRequest {
    QuickNoteRevisionRequest {
        id: id.to_string(),
        expected_revision,
    }
}

fn list_request(collection: QuickNotesCollection, tag_id: Option<&str>) -> QuickNotesListRequest {
    QuickNotesListRequest {
        collection,
        query: None,
        tag_id: tag_id.map(str::to_string),
        cursor: None,
        page_size: Some(60),
    }
}

async fn listed(
    pool: &SqlitePool,
    collection: QuickNotesCollection,
    tag_id: Option<&str>,
) -> Vec<String> {
    list_window_from_pool(pool, list_request(collection, tag_id))
        .await
        .unwrap()
        .notes
        .into_iter()
        .map(|note| note.id)
        .collect()
}

async fn create_tag(
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<QuickNoteTagRead, QuickNoteTagError> {
    tags::create_from_pool(
        pool,
        QuickNoteTagWrite {
            id: id.to_string(),
            name: name.to_string(),
            color: 4,
            background: None,
        },
    )
    .await
}

async fn tag_ids(pool: &SqlitePool) -> Vec<String> {
    tags::list_from_pool(pool)
        .await
        .unwrap()
        .into_iter()
        .map(|tag| tag.id)
        .collect()
}

async fn reorder_tag(
    pool: &SqlitePool,
    id: &str,
    previous_id: Option<&str>,
    next_id: Option<&str>,
) -> Result<(), QuickNoteTagError> {
    tags::reorder_from_pool(
        pool,
        QuickNoteTagReorder {
            id: id.to_string(),
            previous_id: previous_id.map(str::to_string),
            next_id: next_id.map(str::to_string),
        },
    )
    .await
}

fn error_code<T: Serialize>(error: T) -> String {
    serde_json::to_value(error).unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn set_order_key(pool: &SqlitePool, id: &str, order_key: &str) {
    sqlx::query("UPDATE quick_notes SET order_key = ? WHERE id = ?")
        .bind(order_key)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

#[test]
fn normalizes_adjacent_runs_and_enforces_limits() {
    let merged = normalized_runs(&[
        QuickNoteTextRun {
            content: "one".into(),
            bold: true,
            italic: false,
            underline: false,
            heading: 0,
        },
        QuickNoteTextRun {
            content: String::new(),
            bold: false,
            italic: false,
            underline: false,
            heading: 0,
        },
        QuickNoteTextRun {
            content: " two".into(),
            bold: true,
            italic: false,
            underline: false,
            heading: 0,
        },
    ])
    .unwrap();
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].content, "one two");
    assert!(validate_content("id", &"x".repeat(201), &[], 30).is_err());
    assert!(validate_content("id", "title", &runs("body"), 32).is_err());
}

#[test]
fn headings_save_per_line_and_load_back() {
    block_on(async {
        let pool = pool().await;
        let heading = |content: &str, level: u8| QuickNoteTextRun {
            content: content.into(),
            bold: false,
            italic: false,
            underline: false,
            heading: level,
        };
        let mut write = note("one", "");
        // The second piece starts no line, so it takes the heading of the line it continues.
        write.runs = vec![heading("Ti", 1), heading("tle\nbody", 0)];
        create_from_pool(&pool, write).await.unwrap();
        let loaded = load_note_from_pool(&pool, "one").await.unwrap();
        assert_eq!(loaded.runs, vec![heading("Title\n", 1), heading("body", 0)]);
        assert_eq!(loaded.body_plain_text, "Title\nbody");

        let mut invalid = note("two", "");
        invalid.runs = vec![heading("x", 3)];
        assert!(create_from_pool(&pool, invalid).await.is_err());
    });
}
#[test]
fn search_lifecycle_and_revision_conflicts_are_consistent() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "one", "alpha body").await;
        create(&pool, "two", "beta body").await;

        let mut search = list_request(QuickNotesCollection::Active, None);
        search.query = Some("alpha".into());
        let active = list_window_from_pool(&pool, search).await.unwrap();
        assert_eq!(active.notes.len(), 1);
        assert_eq!(active.notes[0].id, "one");

        let archived = revision_mutation(
            &pool,
            &revision("one", 1),
            ARCHIVE_SQL,
            "archive",
            Placement::Unchanged,
        )
        .await
        .unwrap();
        assert!(archived.archived);
        let conflict = revision_mutation(
            &pool,
            &revision("one", 1),
            UNARCHIVE_SQL,
            "unarchive",
            Placement::FirstUnpinned,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(conflict), "revision_conflict");

        let trashed = revision_mutation(
            &pool,
            &revision("one", 2),
            TRASH_SQL,
            "trash",
            Placement::Unchanged,
        )
        .await
        .unwrap();
        assert!(trashed.trashed_at.is_some());
        let restored = revision_mutation(
            &pool,
            &revision("one", 3),
            RESTORE_SQL,
            "restore",
            Placement::FirstUnpinned,
        )
        .await
        .unwrap();
        assert!(restored.archived);
        assert!(restored.trashed_at.is_none());
    });
}

#[test]
fn list_cursor_preserves_pinned_then_manual_order() {
    block_on(async {
        let pool = pool().await;
        for id in ["a", "b", "c"] {
            create(&pool, id, id).await;
        }
        set_pinned_from_pool(
            &pool,
            QuickNotePinRequest {
                id: "b".into(),
                expected_revision: 1,
                pinned: true,
            },
        )
        .await
        .unwrap();
        let mut request = list_request(QuickNotesCollection::Active, None);
        request.page_size = Some(2);
        let first = list_window_from_pool(&pool, request).await.unwrap();
        assert_eq!(first.notes[0].id, "b");
        assert!(first.next_cursor.is_some());
        let mut request = list_request(QuickNotesCollection::Active, None);
        request.page_size = Some(2);
        request.cursor = first.next_cursor;
        let second = list_window_from_pool(&pool, request).await.unwrap();
        assert_eq!(second.notes.len(), 1);
        assert!(!first.notes.iter().any(|note| note.id == second.notes[0].id));
    });
}

/// Walks a collection two notes at a time and returns the ids in page order.
async fn paged(pool: &SqlitePool, collection: QuickNotesCollection) -> Vec<String> {
    let mut ids = Vec::new();
    let mut cursor = None;
    loop {
        let mut request = list_request(collection, None);
        request.page_size = Some(2);
        request.cursor = cursor;
        let page = list_window_from_pool(pool, request).await.unwrap();
        ids.extend(page.notes.into_iter().map(|note| note.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            return ids;
        }
    }
}

#[test]
fn list_pages_cover_every_collection_once_in_display_order() {
    block_on(async {
        let pool = pool().await;
        for id in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"] {
            create(&pool, id, id).await;
        }
        sqlx::query("UPDATE quick_notes SET pinned = 1 WHERE id IN ('b', 'd', 'f')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE quick_notes SET archived = 1, updated_at = '2026-01-01T00:00:00.000Z'
             WHERE id IN ('g', 'h', 'i')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE quick_notes SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id IN ('j', 'k')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for collection in [
            QuickNotesCollection::Active,
            QuickNotesCollection::Archive,
            QuickNotesCollection::Trash,
        ] {
            let whole = listed(&pool, collection, None).await;
            assert!(!whole.is_empty());
            assert_eq!(paged(&pool, collection).await, whole, "{collection:?}");
        }
        let active = listed(&pool, QuickNotesCollection::Active, None).await;
        assert_eq!(&active[..3], ["f", "d", "b"].map(String::from));
    });
}

#[test]
fn list_page_reads_seek_their_collection_index() {
    block_on(async {
        let pool = pool().await;
        let cursor = |pinned| QuickNotesCursor {
            pinned,
            order_key: "a1".into(),
            sort_time: "2026-01-01T00:00:00.000Z".into(),
            id: "note".into(),
        };
        let mut checked = 0;
        for collection in [
            QuickNotesCollection::Active,
            QuickNotesCollection::Archive,
            QuickNotesCollection::Trash,
        ] {
            let tags: &[Option<String>] = if collection == QuickNotesCollection::Active {
                &[None, Some("tag".to_string())]
            } else {
                &[None]
            };
            for tag_id in tags {
                let filter = WindowFilter {
                    collection,
                    tag_id: tag_id.clone(),
                    search: String::new(),
                };
                for page_cursor in [None, Some(cursor(1)), Some(cursor(0))] {
                    for query in window_queries(&filter, page_cursor.as_ref()).unwrap() {
                        let sql = format!("{} LIMIT 61", query.sql().as_str());
                        let plan = ganbaru_db::test_support::plan_guard::explain(&pool, &sql)
                            .await
                            .unwrap();
                        let details: Vec<&str> =
                            plan.iter().map(|row| row.detail.as_str()).collect();
                        // A first page may walk its index in order, since the limit stops it;
                        // a later page must seek past the cursor instead of walking to it.
                        let walks = |detail: &&str| {
                            detail.starts_with("SCAN q")
                                && (page_cursor.is_some() || !detail.contains("INDEX"))
                        };
                        assert!(
                            !details.iter().any(walks)
                                && details.iter().all(|detail| !detail.contains("TEMP B-TREE")),
                            "{collection:?} {sql}: {details:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 16);
    });
}

#[test]
fn list_refuses_a_cursor_with_an_unknown_pinned_value() {
    block_on(async {
        let pool = pool().await;
        let mut request = list_request(QuickNotesCollection::Active, None);
        request.cursor = Some(
            serde_json::to_string(&QuickNotesCursor {
                pinned: 2,
                order_key: "a1".into(),
                sort_time: String::new(),
                id: "note".into(),
            })
            .unwrap(),
        );
        assert!(list_window_from_pool(&pool, request).await.is_err());
    });
}

#[test]
fn new_and_returning_notes_go_first_in_their_group() {
    block_on(async {
        let pool = pool().await;
        for id in ["a", "b", "c"] {
            create(&pool, id, id).await;
        }
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["c", "b", "a"]
        );

        let mut pinned = note("p", "pinned");
        pinned.pinned = true;
        create_from_pool(&pool, pinned).await.unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["p", "c", "b", "a"]
        );

        set_pinned_from_pool(
            &pool,
            QuickNotePinRequest {
                id: "a".into(),
                expected_revision: 1,
                pinned: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "p", "c", "b"]
        );
        set_pinned_from_pool(
            &pool,
            QuickNotePinRequest {
                id: "p".into(),
                expected_revision: 1,
                pinned: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "p", "c", "b"]
        );

        revision_mutation(
            &pool,
            &revision("b", 1),
            ARCHIVE_SQL,
            "archive",
            Placement::Unchanged,
        )
        .await
        .unwrap();
        revision_mutation(
            &pool,
            &revision("b", 2),
            UNARCHIVE_SQL,
            "unarchive",
            Placement::FirstUnpinned,
        )
        .await
        .unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "b", "p", "c"]
        );

        revision_mutation(
            &pool,
            &revision("c", 1),
            TRASH_SQL,
            "trash",
            Placement::Unchanged,
        )
        .await
        .unwrap();
        revision_mutation(
            &pool,
            &revision("c", 2),
            RESTORE_SQL,
            "restore",
            Placement::FirstUnpinned,
        )
        .await
        .unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "c", "b", "p"]
        );
    });
}

#[test]
fn pinning_with_a_stale_revision_conflicts_without_moving() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "a", "a").await;
        let error = set_pinned_from_pool(
            &pool,
            QuickNotePinRequest {
                id: "a".into(),
                expected_revision: 7,
                pinned: true,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(error), "revision_conflict");
        assert!(!load_note_from_pool(&pool, "a").await.unwrap().pinned);
    });
}

#[test]
fn reorder_persists_between_adjacent_visible_anchors() {
    block_on(async {
        let pool = pool().await;
        for id in ["c", "b", "hidden", "a"] {
            create(&pool, id, id).await;
        }
        create_tag(&pool, "tag-1", "Work").await.unwrap();
        sqlx::query("UPDATE quick_notes SET tag_id = 'tag-1' WHERE id IN ('a', 'b', 'c')")
            .execute(&pool)
            .await
            .unwrap();

        reorder_from_pool(
            &pool,
            QuickNoteReorderRequest {
                id: "c".into(),
                previous_id: Some("a".into()),
                next_id: Some("b".into()),
                tag_id: Some("tag-1".into()),
            },
        )
        .await
        .unwrap();

        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, Some("tag-1")).await,
            ["a", "c", "b"]
        );
        assert_eq!(load_note_from_pool(&pool, "c").await.unwrap().revision, 1);
    });
}

#[test]
fn reorder_separates_rows_that_share_a_key() {
    block_on(async {
        let pool = pool().await;
        for id in ["d", "c", "b", "a", "n"] {
            create(&pool, id, id).await;
        }
        for id in ["a", "b", "c"] {
            set_order_key(&pool, id, "a0").await;
        }
        set_order_key(&pool, "d", "a1").await;
        set_order_key(&pool, "n", "a2").await;

        reorder_from_pool(
            &pool,
            QuickNoteReorderRequest {
                id: "n".into(),
                previous_id: Some("a".into()),
                next_id: Some("b".into()),
                tag_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "n", "b", "c", "d"]
        );
    });
}

#[test]
fn reorder_rejects_nonadjacent_and_unknown_anchors() {
    block_on(async {
        let pool = pool().await;
        for id in ["d", "c", "b", "a"] {
            create(&pool, id, id).await;
        }
        let request = |previous: &str, next: &str| QuickNoteReorderRequest {
            id: "d".into(),
            previous_id: Some(previous.into()),
            next_id: Some(next.into()),
            tag_id: None,
        };
        assert!(reorder_from_pool(&pool, request("a", "c")).await.is_err());
        assert!(
            reorder_from_pool(&pool, request("a", "missing"))
                .await
                .is_err()
        );
        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, None).await,
            ["a", "b", "c", "d"]
        );
    });
}

#[test]
fn expired_trash_is_hidden_then_purged_with_its_runs_and_search_projection() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "expired", "old body").await;
        create(&pool, "recent", "new body").await;
        sqlx::query(
            "UPDATE quick_notes SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-8 days')
             WHERE id = 'expired'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE quick_notes SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 days')
             WHERE id = 'recent'",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert!(load_note_from_pool(&pool, "expired").await.is_err());
        assert_eq!(
            listed(&pool, QuickNotesCollection::Trash, None).await,
            ["recent"]
        );

        let purge = purge_expired_trash(&pool).await.unwrap();
        assert_eq!(purge.purged, 1);
        let recent_trashed_at = load_note_from_pool(&pool, "recent")
            .await
            .unwrap()
            .trashed_at
            .unwrap();
        let expected: String =
            sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?, '+7 days')")
                .bind(&recent_trashed_at)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(purge.next_purge_at.as_deref(), Some(expected.as_str()));

        let runs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM quick_note_text_runs WHERE note_id = 'expired'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let search: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM quick_notes_search_fts WHERE note_id = 'expired'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(runs, 0);
        assert_eq!(search, 0);

        sqlx::query("DELETE FROM quick_notes WHERE id = 'recent'")
            .execute(&pool)
            .await
            .unwrap();
        let empty = purge_expired_trash(&pool).await.unwrap();
        assert_eq!(empty.purged, 0);
        assert!(empty.next_purge_at.is_none());
    });
}

#[test]
fn tag_filtering_returns_only_matching_notes() {
    block_on(async {
        let pool = pool().await;
        create_tag(&pool, "tag-1", "Work").await.unwrap();
        let mut tagged = note("tagged", "tagged body");
        tagged.tag_id = Some("tag-1".into());
        create_from_pool(&pool, tagged).await.unwrap();
        create(&pool, "plain", "plain body").await;

        assert_eq!(
            listed(&pool, QuickNotesCollection::Active, Some("tag-1")).await,
            ["tagged"]
        );
    });
}

#[test]
fn tags_append_in_order_and_enforce_the_local_create_rules() {
    block_on(async {
        let pool = pool().await;
        for index in 0..tags::MAX_TAGS {
            create_tag(&pool, &format!("tag-{index}"), &format!("Tag {index}"))
                .await
                .unwrap();
        }
        let tags = tags::list_from_pool(&pool).await.unwrap();
        assert_eq!(
            tags.iter().map(|tag| tag.id.as_str()).collect::<Vec<_>>(),
            (0..tags::MAX_TAGS)
                .map(|index| format!("tag-{index}"))
                .collect::<Vec<_>>()
        );
        assert!(
            tags.windows(2)
                .all(|pair| pair[0].order_key < pair[1].order_key)
        );

        let limit = create_tag(&pool, "extra", "Extra").await.unwrap_err();
        assert_eq!(error_code(limit), "limit_reached");

        tags::delete_from_pool(&pool, "tag-8").await.unwrap();
        let duplicate = create_tag(&pool, "extra", " tag 0 ").await.unwrap_err();
        assert_eq!(error_code(duplicate), "duplicate_name");
        let invalid = create_tag(&pool, "extra", "   ").await.unwrap_err();
        assert_eq!(error_code(invalid), "failed");
    });
}

#[test]
fn tags_keep_a_palette_color() {
    block_on(async {
        let pool = pool().await;
        let created = create_tag(&pool, "tag-1", "Work").await.unwrap();
        assert_eq!(created.color, 4);
        for color in [-1, 32] {
            let invalid = tags::create_from_pool(
                &pool,
                QuickNoteTagWrite {
                    id: "tag-2".to_string(),
                    name: "Home".to_string(),
                    color,
                    background: None,
                },
            )
            .await
            .unwrap_err();
            assert_eq!(error_code(invalid), "failed");
        }
        assert_eq!(tag_ids(&pool).await, ["tag-1"]);
    });
}

#[test]
fn updating_a_tag_checks_names_colors_and_existence() {
    block_on(async {
        let pool = pool().await;
        create_tag(&pool, "tag-1", "Work").await.unwrap();
        create_tag(&pool, "tag-2", "Home").await.unwrap();
        let mut tagged = note("tagged", "body");
        tagged.tag_id = Some("tag-1".into());
        tagged.color = 4;
        create_from_pool(&pool, tagged).await.unwrap();
        let update = |id: &str, name: &str, color: i64| QuickNoteTagWrite {
            id: id.to_string(),
            name: name.to_string(),
            color,
            background: None,
        };

        let renamed = tags::update_from_pool(&pool, update("tag-1", " Office ", 9))
            .await
            .unwrap();
        assert_eq!((renamed.name.as_str(), renamed.color), ("Office", 9));
        let recased = tags::update_from_pool(&pool, update("tag-1", "OFFICE", 9))
            .await
            .unwrap();
        assert_eq!(recased.name, "OFFICE");
        // Recoloring a tag leaves the colors of its notes alone.
        assert_eq!(load_note_from_pool(&pool, "tagged").await.unwrap().color, 4);

        let duplicate = tags::update_from_pool(&pool, update("tag-2", "office", 4))
            .await
            .unwrap_err();
        assert_eq!(error_code(duplicate), "duplicate_name");
        let color = tags::update_from_pool(&pool, update("tag-2", "Home", 32))
            .await
            .unwrap_err();
        assert_eq!(error_code(color), "failed");
        let missing = tags::update_from_pool(&pool, update("tag-3", "Garden", 4))
            .await
            .unwrap_err();
        assert_eq!(error_code(missing), "not_found");
    });
}

#[test]
fn tags_keep_a_known_background_that_editing_leaves_off_their_notes() {
    block_on(async {
        let pool = pool().await;
        let write = |id: &str, name: &str, background: Option<&str>| QuickNoteTagWrite {
            id: id.to_string(),
            name: name.to_string(),
            color: 4,
            background: background.map(str::to_string),
        };
        let created = tags::create_from_pool(&pool, write("tag-1", "Work", Some("clouds")))
            .await
            .unwrap();
        assert_eq!(created.background.as_deref(), Some("clouds"));
        let mut tagged = note("tagged", "body");
        tagged.tag_id = Some("tag-1".into());
        tagged.background = Some("clouds".into());
        create_from_pool(&pool, tagged).await.unwrap();

        let changed = tags::update_from_pool(&pool, write("tag-1", "Work", Some("stars")))
            .await
            .unwrap();
        assert_eq!(changed.background.as_deref(), Some("stars"));
        // Changing a tag's background leaves the backgrounds of its notes alone.
        assert_eq!(
            load_note_from_pool(&pool, "tagged")
                .await
                .unwrap()
                .background
                .as_deref(),
            Some("clouds")
        );
        let cleared = tags::update_from_pool(&pool, write("tag-1", "Work", None))
            .await
            .unwrap();
        assert!(cleared.background.is_none());
        assert!(
            tags::list_from_pool(&pool).await.unwrap()[0]
                .background
                .is_none()
        );

        for background in ["", "plaid", "Waves"] {
            let created = tags::create_from_pool(&pool, write("tag-2", "Home", Some(background)))
                .await
                .unwrap_err();
            assert_eq!(error_code(created), "failed");
            let updated = tags::update_from_pool(&pool, write("tag-1", "Work", Some(background)))
                .await
                .unwrap_err();
            assert_eq!(error_code(updated), "failed");
        }
        assert_eq!(tag_ids(&pool).await, ["tag-1"]);
    });
}

#[test]
fn reordering_tags_moves_between_adjacent_neighbors() {
    block_on(async {
        let pool = pool().await;
        for id in ["a", "b", "c", "d"] {
            create_tag(&pool, id, &id.to_uppercase()).await.unwrap();
        }

        reorder_tag(&pool, "d", None, Some("a")).await.unwrap();
        assert_eq!(tag_ids(&pool).await, ["d", "a", "b", "c"]);
        reorder_tag(&pool, "d", Some("c"), None).await.unwrap();
        assert_eq!(tag_ids(&pool).await, ["a", "b", "c", "d"]);
        reorder_tag(&pool, "a", Some("b"), Some("c")).await.unwrap();
        assert_eq!(tag_ids(&pool).await, ["b", "a", "c", "d"]);

        let gap = reorder_tag(&pool, "a", Some("b"), Some("d"))
            .await
            .unwrap_err();
        assert_eq!(error_code(gap), "failed");
        let itself = reorder_tag(&pool, "a", Some("a"), None).await.unwrap_err();
        assert_eq!(error_code(itself), "failed");
        let unknown = reorder_tag(&pool, "a", Some("gone"), None)
            .await
            .unwrap_err();
        assert_eq!(error_code(unknown), "failed");
        let missing = reorder_tag(&pool, "gone", None, Some("a"))
            .await
            .unwrap_err();
        assert_eq!(error_code(missing), "not_found");
        assert_eq!(tag_ids(&pool).await, ["b", "a", "c", "d"]);
    });
}

#[test]
fn deleting_a_tag_untags_its_notes_with_a_new_revision() {
    block_on(async {
        let pool = pool().await;
        create_tag(&pool, "tag-1", "Work").await.unwrap();
        let mut tagged = note("tagged", "body");
        tagged.tag_id = Some("tag-1".into());
        create_from_pool(&pool, tagged).await.unwrap();
        create(&pool, "plain", "body").await;

        tags::delete_from_pool(&pool, "tag-1").await.unwrap();
        tags::delete_from_pool(&pool, "tag-1").await.unwrap();

        let untagged = load_note_from_pool(&pool, "tagged").await.unwrap();
        assert!(untagged.tag_id.is_none());
        assert_eq!(untagged.revision, 2);
        assert_eq!(
            load_note_from_pool(&pool, "plain").await.unwrap().revision,
            1
        );
        assert!(tags::list_from_pool(&pool).await.unwrap().is_empty());

        let stale = QuickNoteUpdate {
            id: "tagged".into(),
            expected_revision: 1,
            title: "tagged".into(),
            runs: runs("edited"),
            images: Vec::new(),
            recordings: Vec::new(),
            color: 0,
            background: None,
            tag_id: Some("tag-1".into()),
            pinned: false,
        };
        assert_eq!(
            error_code(update_from_pool(&pool, stale).await.unwrap_err()),
            "revision_conflict"
        );
    });
}

#[test]
fn writes_that_name_a_deleted_tag_leave_the_note_untagged() {
    block_on(async {
        let pool = pool().await;
        let mut created = note("note", "body");
        created.tag_id = Some("gone".into());
        assert!(
            create_from_pool(&pool, created)
                .await
                .unwrap()
                .tag_id
                .is_none()
        );

        let update = QuickNoteUpdate {
            id: "note".into(),
            expected_revision: 1,
            title: "note".into(),
            runs: runs("edited"),
            images: Vec::new(),
            recordings: Vec::new(),
            color: 0,
            background: None,
            tag_id: Some("gone".into()),
            pinned: false,
        };
        let updated = update_from_pool(&pool, update).await.unwrap();
        assert!(updated.tag_id.is_none());
        assert_eq!(updated.revision, 2);
    });
}

/// Header-only PNG bytes, enough for metadata parsing; `seed` varies the digest.
fn png(width: u32, height: u32, seed: u8) -> Vec<u8> {
    let mut bytes = vec![0; 34];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
    bytes[12..16].copy_from_slice(b"IHDR");
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    bytes[24..29].copy_from_slice(&[8, 6, 0, 0, 0]);
    bytes[33] = seed;
    bytes
}

/// A fresh, empty vault directory for file tests.
fn vault_dir(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("ganbaru-quick-notes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn image(seed: u8) -> QuickNoteImage {
    images::describe_image(&png(40 + u32::from(seed), 30, seed)).unwrap()
}

fn file_of(image: &QuickNoteImage) -> QuickNoteImageFile {
    let value = serde_json::to_value(image).unwrap();
    QuickNoteImageFile::new(
        value["sha256"].as_str().unwrap().to_string(),
        value["contentType"].as_str().unwrap().to_string(),
    )
}

#[test]
fn images_keep_their_order_through_create_update_and_list() {
    block_on(async {
        let pool = pool().await;
        let mut created = note("note", "body");
        created.images = vec![image(1), image(2)];
        let read = create_from_pool(&pool, created).await.unwrap();
        assert_eq!(read.images, [image(1), image(2)]);

        let update = QuickNoteUpdate {
            id: "note".into(),
            expected_revision: 1,
            title: "note".into(),
            runs: runs("body"),
            images: vec![image(3), image(1)],
            recordings: Vec::new(),
            color: 0,
            background: None,
            tag_id: None,
            pinned: false,
        };
        let updated = update_from_pool(&pool, update).await.unwrap();
        assert_eq!(updated.images, [image(3), image(1)]);
        assert_eq!(updated.revision, 2);
        let listed = list_window_from_pool(&pool, list_request(QuickNotesCollection::Active, None))
            .await
            .unwrap();
        assert_eq!(listed.notes[0].images, [image(3), image(1)]);
        let json = serde_json::to_value(&listed.notes[0].images[0]).unwrap();
        assert_eq!(json["contentType"], "image/png");
        assert_eq!(json["byteSize"], 34);
        assert_eq!(
            (json["width"].as_u64(), json["height"].as_u64()),
            (Some(43), Some(30))
        );
    });
}

#[test]
fn image_lists_reject_duplicates_and_excess() {
    block_on(async {
        let pool = pool().await;
        let mut duplicate = note("duplicate", "body");
        duplicate.images = vec![image(1), image(1)];
        assert!(create_from_pool(&pool, duplicate).await.is_err());

        let mut excess = note("excess", "body");
        excess.images = (0..=24).map(image).collect();
        assert!(create_from_pool(&pool, excess).await.is_err());

        let mut tampered = note("tampered", "body");
        let mut value = serde_json::to_value(image(1)).unwrap();
        value["sha256"] = "Z".repeat(64).into();
        tampered.images = vec![serde_json::from_value(value).unwrap()];
        assert!(create_from_pool(&pool, tampered).await.is_err());
    });
}

#[test]
fn imported_images_are_content_addressed_and_verified_on_read() {
    let vault = vault_dir("import");
    let bytes = png(640, 480, 7);
    let imported = images::import_image(&vault, &bytes).unwrap();
    assert_eq!(images::import_image(&vault, &bytes).unwrap(), imported);
    let file = file_of(&imported);
    let path = images::images_dir(&vault).join(file.file_name().unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(images::read_image(&vault, &file).unwrap(), bytes);
    assert_eq!(
        std::fs::read_dir(images::images_dir(&vault))
            .unwrap()
            .count(),
        1
    );

    std::fs::write(&path, png(640, 480, 8)).unwrap();
    assert_eq!(
        images::read_image(&vault, &file),
        Err(QuickNoteImageError::Unavailable)
    );
    // Importing the same bytes repairs a file whose contents no longer match its name, whether
    // or not its length still matches.
    images::import_image(&vault, &bytes).unwrap();
    assert_eq!(images::read_image(&vault, &file).unwrap(), bytes);
    std::fs::write(&path, b"short").unwrap();
    images::import_image(&vault, &bytes).unwrap();
    assert_eq!(images::read_image(&vault, &file).unwrap(), bytes);

    let missing = file_of(&image(9));
    assert_eq!(
        images::read_image(&vault, &missing),
        Err(QuickNoteImageError::Unavailable)
    );
    assert_eq!(
        images::import_image(&vault, b"not an image"),
        Err(QuickNoteImageError::Unsupported)
    );
    assert_eq!(
        images::import_image(&vault, &png(20_000, 10, 1)),
        Err(QuickNoteImageError::TooLarge)
    );
    assert_eq!(
        images::import_image(&vault, &png(10_000, 10_000, 1)),
        Err(QuickNoteImageError::TooLarge)
    );
    assert!(
        QuickNoteImageFile::new("../escape".into(), "image/png".into())
            .file_name()
            .is_err()
    );
    std::fs::remove_dir_all(&vault).unwrap();
}

#[test]
fn restoring_a_recovered_note_keeps_its_images() {
    block_on(async {
        let pool = pool().await;
        let encoded = ganbaru_sync::domains::quick_notes::encode_images(&[
            ganbaru_sync::domains::quick_notes::NoteImage::from(&image(4)),
            ganbaru_sync::domains::quick_notes::NoteImage::from(&image(5)),
        ])
        .unwrap();
        let values = [(
            note_group::IMAGES,
            Value::new(vec![Field::Blob(encoded)]).unwrap(),
        )];
        let mut conn = pool.acquire().await.unwrap();
        let id = restore_recovered(&mut conn, &values).await.unwrap();
        drop(conn);
        let restored = load_note_from_pool(&pool, &id).await.unwrap();
        assert_eq!(restored.images, [image(4), image(5)]);
    });
}

/// A synced reference naming `bytes` by their digest, with the given content type.
fn synced(bytes: &[u8], content_type: &str) -> ganbaru_sync::assets::AssetRef {
    let digest: String = ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ganbaru_sync::assets::AssetRef::new(
        &ganbaru_sync::manifest::vault::quick_notes::IMAGES_CLASS,
        digest,
        content_type.to_string(),
        bytes.len() as u32,
    )
    .unwrap()
}

#[test]
fn synced_images_must_be_supported_images_of_their_referenced_type() {
    let vault = vault_dir("synced-check");
    let path = vault.join("received");
    let bytes = png(320, 200, 3);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(
        images::check_synced_image(&synced(&bytes, "image/png"), &path),
        Ok(())
    );
    let mislabeled = images::check_synced_image(&synced(&bytes, "image/jpeg"), &path);
    assert!(mislabeled.unwrap_err().contains("image/jpeg"));

    let text = b"not an image at all".to_vec();
    std::fs::write(&path, &text).unwrap();
    let refused = images::check_synced_image(&synced(&text, "image/png"), &path);
    assert!(refused.unwrap_err().contains("not a supported image"));
    std::fs::remove_dir_all(vault).unwrap();
}

#[test]
fn backgrounds_are_kept_through_create_update_and_copy() {
    block_on(async {
        let pool = pool().await;
        let mut created = note("note", "body");
        created.background = Some("clouds".into());
        assert_eq!(
            create_from_pool(&pool, created)
                .await
                .unwrap()
                .background
                .as_deref(),
            Some("clouds")
        );

        let update = |background: Option<&str>, expected_revision: i64| QuickNoteUpdate {
            id: "note".into(),
            expected_revision,
            title: "note".into(),
            runs: runs("body"),
            images: Vec::new(),
            recordings: Vec::new(),
            color: 0,
            background: background.map(str::to_string),
            tag_id: None,
            pinned: false,
        };
        let updated = update_from_pool(&pool, update(Some("stars"), 1))
            .await
            .unwrap();
        assert_eq!(updated.background.as_deref(), Some("stars"));
        let cleared = update_from_pool(&pool, update(None, 2)).await.unwrap();
        assert!(cleared.background.is_none());
    });
}

#[test]
fn backgrounds_must_name_a_known_design() {
    block_on(async {
        let pool = pool().await;
        for background in ["", "plaid", "Waves"] {
            let mut created = note("note", "body");
            created.background = Some(background.into());
            let error = create_from_pool(&pool, created).await.unwrap_err();
            assert!(error.contains("background"), "{error}");
        }
        assert!(
            listed(&pool, QuickNotesCollection::Active, None)
                .await
                .is_empty()
        );
    });
}

#[test]
fn restoring_a_recovered_note_keeps_a_known_background_only() {
    block_on(async {
        let pool = pool().await;
        let mut restored = Vec::new();
        for background in ["leaves", "plaid"] {
            let values = [(
                note_group::BACKGROUND,
                Value::new(vec![Field::Text(background.into())]).unwrap(),
            )];
            let mut conn = pool.acquire().await.unwrap();
            let id = restore_recovered(&mut conn, &values).await.unwrap();
            drop(conn);
            restored.push(load_note_from_pool(&pool, &id).await.unwrap().background);
        }
        assert_eq!(restored, [Some("leaves".to_string()), None]);
    });
}

fn checklist_item(id: &str, text: &str, checked: bool) -> QuickNoteChecklistItem {
    QuickNoteChecklistItem {
        id: id.to_string(),
        text: text.to_string(),
        checked,
    }
}

async fn save_checklist(
    pool: &SqlitePool,
    note_id: &str,
    base: &[QuickNoteChecklistItem],
    items: &[QuickNoteChecklistItem],
) -> Result<Vec<QuickNoteChecklistItem>, String> {
    save_checklist_from_pool(
        pool,
        QuickNoteChecklistSave {
            note_id: note_id.to_string(),
            base: base.to_vec(),
            items: items.to_vec(),
        },
    )
    .await
}

async fn search_ids(pool: &SqlitePool, query: &str) -> Vec<String> {
    let mut request = list_request(QuickNotesCollection::Active, None);
    request.query = Some(query.to_string());
    list_window_from_pool(pool, request)
        .await
        .unwrap()
        .notes
        .into_iter()
        .map(|note| note.id)
        .collect()
}

#[test]
fn checklist_saves_merge_a_stale_editor_without_bumping_the_revision() {
    block_on(async {
        let pool = pool().await;
        let created = create(&pool, "list", "").await;
        let first = [
            checklist_item("a", "milk", false),
            checklist_item("b", "eggs", false),
        ];
        let stored = save_checklist(&pool, "list", &[], &first).await.unwrap();
        assert_eq!(stored, first);

        // Another window checks milk while this one, still on the first items, renames eggs.
        let checked = [
            checklist_item("a", "milk", true),
            checklist_item("b", "eggs", false),
        ];
        save_checklist(&pool, "list", &first, &checked)
            .await
            .unwrap();
        let renamed = [
            checklist_item("a", "milk", false),
            checklist_item("b", "free range eggs", false),
        ];
        let merged = save_checklist(&pool, "list", &first, &renamed)
            .await
            .unwrap();
        assert_eq!(
            merged,
            [
                checklist_item("a", "milk", true),
                checklist_item("b", "free range eggs", false),
            ]
        );

        let read = load_note_from_pool(&pool, "list").await.unwrap();
        assert_eq!(read.checklist, merged);
        assert_eq!((read.checklist_size, read.checklist_checked), (2, 1));
        assert_eq!(read.revision, created.revision);
    });
}

#[test]
fn checklist_saves_refuse_trashed_notes_and_oversized_lists() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "list", "").await;
        let too_many = (0..=ganbaru_sync::domains::quick_notes::MAX_ITEMS)
            .map(|index| checklist_item(&format!("item-{index}"), "", false))
            .collect::<Vec<_>>();
        assert!(save_checklist(&pool, "list", &[], &too_many).await.is_err());

        trash_from_pool(&pool, &revision("list", 1)).await.unwrap();
        let item = [checklist_item("a", "milk", false)];
        assert!(save_checklist(&pool, "list", &[], &item).await.is_err());
        assert!(save_checklist(&pool, "missing", &[], &item).await.is_err());
    });
}

#[test]
fn listed_notes_carry_a_short_preview_of_unchecked_items_with_full_counts() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "list", "").await;
        let mut items = (0..10)
            .map(|index| checklist_item(&format!("open-{index:02}"), &"x".repeat(300), false))
            .collect::<Vec<_>>();
        items.insert(1, checklist_item("done-a", "done", true));
        items.push(checklist_item("done-b", "done", true));
        save_checklist(&pool, "list", &[], &items).await.unwrap();

        let window = list_window_from_pool(&pool, list_request(QuickNotesCollection::Active, None))
            .await
            .unwrap();
        let listed = &window.notes[0];
        assert_eq!(listed.checklist.len(), 8);
        assert!(listed.checklist.iter().all(|item| !item.checked));
        assert!(
            listed
                .checklist
                .iter()
                .all(|item| item.text.chars().count() <= 200)
        );
        assert_eq!(listed.checklist[0].id, "open-00");
        assert_eq!(listed.checklist[1].id, "open-01");
        assert_eq!((listed.checklist_size, listed.checklist_checked), (12, 2));

        let read = load_note_from_pool(&pool, "list").await.unwrap();
        assert_eq!(read.checklist.len(), 12);
        assert_eq!(read.checklist[0].text.chars().count(), 300);
    });
}

#[test]
fn search_finds_item_text_and_deleting_the_note_removes_items_and_search_rows() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "list", "weekly shop").await;
        let items = [checklist_item("a", "zucchini", false)];
        save_checklist(&pool, "list", &[], &items).await.unwrap();
        assert_eq!(search_ids(&pool, "zucchini").await, ["list"]);
        assert_eq!(search_ids(&pool, "weekly").await, ["list"]);

        let renamed = [checklist_item("a", "aubergine", false)];
        save_checklist(&pool, "list", &items, &renamed)
            .await
            .unwrap();
        assert!(search_ids(&pool, "zucchini").await.is_empty());
        assert_eq!(search_ids(&pool, "aubergine").await, ["list"]);

        trash_from_pool(&pool, &revision("list", 1)).await.unwrap();
        delete_permanently_from_pool(&pool, "list").await.unwrap();
        let remaining: (i64, i64) = sqlx::query_as(
            "SELECT
               (SELECT COUNT(*) FROM quick_note_checklist_items WHERE note_id = 'list'),
               (SELECT COUNT(*) FROM quick_notes_search_fts WHERE note_id = 'list')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(remaining, (0, 0));
    });
}

#[test]
fn copying_a_note_copies_its_items_under_new_ids_and_leaves_the_original_alone() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "original", "").await;
        create(&pool, "copy", "").await;
        let items = [
            checklist_item("a", "milk", true),
            checklist_item("b", "eggs", false),
        ];
        save_checklist(&pool, "original", &[], &items)
            .await
            .unwrap();

        let mut tx = pool.begin().await.unwrap();
        crate::checklist::copy_items(&mut tx, "original", "copy")
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let original = load_note_from_pool(&pool, "original").await.unwrap();
        let copy = load_note_from_pool(&pool, "copy").await.unwrap();
        assert_eq!(original.checklist, items);
        let copied = copy
            .checklist
            .iter()
            .map(|item| (item.text.as_str(), item.checked))
            .collect::<Vec<_>>();
        assert_eq!(copied, [("milk", true), ("eggs", false)]);
        assert!(
            copy.checklist
                .iter()
                .all(|item| item.id != "a" && item.id != "b")
        );
        assert_eq!(search_ids(&pool, "eggs").await.len(), 2);
    });
}

/// A WebM recording reference of `seed`-specific bytes and the given length.
fn recording(seed: u8, duration_ms: u32) -> QuickNoteRecording {
    let value = serde_json::to_value(recordings::describe_recording(&webm(seed)).unwrap()).unwrap();
    serde_json::from_value(serde_json::json!({
        "sha256": value["sha256"],
        "contentType": value["contentType"],
        "byteSize": value["byteSize"],
        "durationMs": duration_ms,
    }))
    .unwrap()
}

/// The start of a WebM file whose last byte is `seed`.
fn webm(seed: u8) -> Vec<u8> {
    let mut bytes = vec![0x1a, 0x45, 0xdf, 0xa3, 0x8b, 0x42, 0x82, 0x84];
    bytes.extend_from_slice(b"webm");
    bytes.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, seed]);
    bytes
}

#[test]
fn recordings_keep_their_order_through_create_update_and_list() {
    block_on(async {
        let pool = pool().await;
        let mut created = note("note", "body");
        created.recordings = vec![recording(1, 1_500), recording(2, 60_000)];
        let read = create_from_pool(&pool, created).await.unwrap();
        assert_eq!(read.recordings, [recording(1, 1_500), recording(2, 60_000)]);

        let update = QuickNoteUpdate {
            id: "note".into(),
            expected_revision: 1,
            title: "note".into(),
            runs: runs("body"),
            images: Vec::new(),
            recordings: vec![recording(2, 60_000)],
            color: 0,
            background: None,
            tag_id: None,
            pinned: false,
        };
        let updated = update_from_pool(&pool, update).await.unwrap();
        assert_eq!(updated.recordings, [recording(2, 60_000)]);
        let listed = list_window_from_pool(&pool, list_request(QuickNotesCollection::Active, None))
            .await
            .unwrap();
        let json = serde_json::to_value(&listed.notes[0].recordings[0]).unwrap();
        assert_eq!(json["contentType"], "audio/webm");
        assert_eq!(json["durationMs"], 60_000);
    });
}

#[test]
fn recording_lists_reject_duplicates_excess_and_bad_lengths() {
    block_on(async {
        let pool = pool().await;
        let mut duplicate = note("duplicate", "body");
        duplicate.recordings = vec![recording(1, 1_000), recording(1, 1_000)];
        assert!(create_from_pool(&pool, duplicate).await.is_err());

        let mut excess = note("excess", "body");
        excess.recordings = (0..=10).map(|seed| recording(seed, 1_000)).collect();
        assert!(create_from_pool(&pool, excess).await.is_err());

        let mut silent = note("silent", "body");
        silent.recordings = vec![recording(1, 0)];
        assert!(create_from_pool(&pool, silent).await.is_err());

        let mut endless = note("endless", "body");
        endless.recordings = vec![recording(1, recordings::MAX_RECORDING_DURATION_MS + 1)];
        assert!(create_from_pool(&pool, endless).await.is_err());
    });
}

#[test]
fn restoring_a_recovered_note_keeps_its_recordings() {
    block_on(async {
        let pool = pool().await;
        let encoded = ganbaru_sync::domains::quick_notes::encode_recordings(&[
            ganbaru_sync::domains::quick_notes::NoteRecording::from(&recording(4, 2_000)),
        ])
        .unwrap();
        let values = [(
            note_group::RECORDINGS,
            Value::new(vec![Field::Blob(encoded)]).unwrap(),
        )];
        let mut conn = pool.acquire().await.unwrap();
        let id = restore_recovered(&mut conn, &values).await.unwrap();
        drop(conn);
        let restored = load_note_from_pool(&pool, &id).await.unwrap();
        assert_eq!(restored.recordings, [recording(4, 2_000)]);
    });
}

#[test]
fn synced_recordings_must_be_audio_of_their_referenced_type() {
    let vault = vault_dir("synced-recording");
    let path = vault.join("received");
    let bytes = webm(3);
    std::fs::write(&path, &bytes).unwrap();
    let reference = |bytes: &[u8], content_type: &str| {
        let digest: String = ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        ganbaru_sync::assets::AssetRef::new(
            &ganbaru_sync::manifest::vault::quick_notes::RECORDINGS_CLASS,
            digest,
            content_type.to_string(),
            bytes.len() as u32,
        )
        .unwrap()
    };
    assert_eq!(
        recordings::check_synced_recording(&reference(&bytes, "audio/webm"), &path),
        Ok(())
    );
    let mislabeled = recordings::check_synced_recording(&reference(&bytes, "audio/ogg"), &path);
    assert!(mislabeled.unwrap_err().contains("audio/ogg"));

    let text = b"not audio".to_vec();
    std::fs::write(&path, &text).unwrap();
    let refused = recordings::check_synced_recording(&reference(&text, "audio/webm"), &path);
    assert!(refused.unwrap_err().contains("not a supported recording"));
    std::fs::remove_dir_all(vault).unwrap();
}

#[test]
fn search_matches_word_prefixes_in_the_title_and_the_body() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "groceries", "milk and bread").await;
        create(&pool, "ideas", "creación de valor").await;

        assert_eq!(search_ids(&pool, "groc").await, vec!["groceries"]);
        assert_eq!(search_ids(&pool, "brea").await, vec!["groceries"]);
        assert_eq!(search_ids(&pool, "crea val").await, vec!["ideas"]);
        assert_eq!(search_ids(&pool, "creacion").await, vec!["ideas"]);
        assert!(search_ids(&pool, "roceries").await.is_empty());
        assert_eq!(search_ids(&pool, "\"groc\" milk").await, vec!["groceries"]);
    });
}

fn reminder(note_id: &str, remind_at_ms: i64) -> QuickNoteReminderChange {
    QuickNoteReminderChange {
        note_id: note_id.to_string(),
        remind_at_ms,
    }
}

async fn add_reminder(pool: &SqlitePool, note_id: &str, remind_at_ms: i64) -> Vec<i64> {
    add_reminder_from_pool(pool, reminder(note_id, remind_at_ms))
        .await
        .unwrap()
}

#[test]
fn reminders_are_kept_once_per_time_in_order_on_every_read() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "call", "call the dentist").await;

        assert_eq!(add_reminder(&pool, "call", 3_000).await, vec![3_000]);
        assert_eq!(add_reminder(&pool, "call", 1_000).await, vec![1_000, 3_000]);
        assert_eq!(add_reminder(&pool, "call", 3_000).await, vec![1_000, 3_000]);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quick_note_reminders")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);

        assert_eq!(
            load_note_from_pool(&pool, "call").await.unwrap().reminders,
            vec![1_000, 3_000]
        );
        let window = list_window_from_pool(&pool, list_request(QuickNotesCollection::Active, None))
            .await
            .unwrap();
        assert_eq!(window.notes[0].reminders, vec![1_000, 3_000]);

        let left = remove_reminder_from_pool(&pool, reminder("call", 1_000))
            .await
            .unwrap();
        assert_eq!(left, vec![3_000]);
    });
}

#[test]
fn removing_a_time_removes_concurrent_duplicates_of_it() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "call", "").await;
        for id in ["first", "second"] {
            sqlx::query(
                "INSERT INTO quick_note_reminders (id, note_id, remind_at_ms) VALUES (?, 'call', 5000)",
            )
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(
            load_note_from_pool(&pool, "call").await.unwrap().reminders,
            vec![5_000]
        );
        let left = remove_reminder_from_pool(&pool, reminder("call", 5_000))
            .await
            .unwrap();
        assert!(left.is_empty());
    });
}

#[test]
fn reminders_refuse_missing_and_trashed_notes_bad_times_and_overflow() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "call", "").await;
        assert!(
            add_reminder_from_pool(&pool, reminder("missing", 1_000))
                .await
                .is_err()
        );
        assert!(
            add_reminder_from_pool(&pool, reminder("call", 0))
                .await
                .is_err()
        );
        let past_range = ganbaru_sync::domains::quick_notes::MAX_REMINDER_MS + 1;
        assert!(
            add_reminder_from_pool(&pool, reminder("call", past_range))
                .await
                .is_err()
        );

        let limit = ganbaru_sync::domains::quick_notes::MAX_REMINDERS as i64;
        for time in 1..=limit {
            add_reminder(&pool, "call", time).await;
        }
        assert!(
            add_reminder_from_pool(&pool, reminder("call", limit + 1))
                .await
                .is_err()
        );
        assert_eq!(
            add_reminder(&pool, "call", limit).await.len(),
            limit as usize
        );

        trash_from_pool(&pool, &revision("call", 1)).await.unwrap();
        assert!(
            add_reminder_from_pool(&pool, reminder("call", 1))
                .await
                .is_err()
        );
    });
}

#[test]
fn upcoming_reminders_skip_past_times_and_trashed_notes_but_keep_archived_ones() {
    block_on(async {
        let pool = pool().await;
        create(&pool, "active", "buy milk").await;
        create(&pool, "archived", "").await;
        create(&pool, "trashed", "").await;
        add_reminder(&pool, "active", 1_000).await;
        add_reminder(&pool, "active", 4_000).await;
        add_reminder(&pool, "archived", 3_000).await;
        add_reminder(&pool, "trashed", 2_000).await;
        archive_from_pool(&pool, &revision("archived", 1))
            .await
            .unwrap();
        trash_from_pool(&pool, &revision("trashed", 1))
            .await
            .unwrap();

        let upcoming = list_upcoming_reminders_from_pool(&pool, 2_000)
            .await
            .unwrap();
        let times = upcoming
            .iter()
            .map(|reminder| reminder.remind_at_ms)
            .collect::<Vec<_>>();
        assert_eq!(times, vec![3_000, 4_000]);
        assert_eq!(upcoming[1].preview, "buy milk");

        restore_from_pool(&pool, &revision("trashed", 2))
            .await
            .unwrap();
        let restored = list_upcoming_reminders_from_pool(&pool, 2_000)
            .await
            .unwrap();
        assert_eq!(restored[0].note_id, "trashed");
    });
}

fn transcript(words: &[(&str, f64)]) -> Vec<QuickNoteTranscriptWord> {
    let words = words
        .iter()
        .map(|(text, start)| {
            serde_json::json!({ "text": text, "join": false, "start": start, "end": start + 0.5 })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(serde_json::Value::Array(words)).unwrap()
}

async fn age_transcripts(pool: &SqlitePool) {
    sqlx::query(
        "UPDATE quick_note_recording_transcripts
         SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 days')",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[test]
fn a_transcript_keeps_its_word_times_and_a_later_one_replaces_it() {
    block_on(async {
        let pool = pool().await;
        let sha256 = "a".repeat(64);
        assert_eq!(load_transcript_from_pool(&pool, &sha256).await, Ok(None));

        let first = transcript(&[("Comprar", 0.25), ("pan.", 1.5)]);
        save_transcript_from_pool(&pool, &sha256, &first)
            .await
            .unwrap();
        assert_eq!(
            load_transcript_from_pool(&pool, &sha256).await,
            Ok(Some(first))
        );

        save_transcript_from_pool(&pool, &sha256, &[])
            .await
            .unwrap();
        assert_eq!(
            load_transcript_from_pool(&pool, &sha256).await,
            Ok(Some(Vec::new()))
        );
    });
}

#[test]
fn transcripts_reject_bad_digests_words_and_times() {
    block_on(async {
        let pool = pool().await;
        let sha256 = "a".repeat(64);
        let long = "a".repeat(201);
        for (digest, words) in [
            ("../a", transcript(&[])),
            (sha256.as_str(), transcript(&[(long.as_str(), 0.0)])),
            (sha256.as_str(), transcript(&[("early", -1.0)])),
            (sha256.as_str(), transcript(&[("late", 1e9)])),
        ] {
            assert!(
                save_transcript_from_pool(&pool, digest, &words)
                    .await
                    .is_err()
            );
        }
        assert_eq!(load_transcript_from_pool(&pool, &sha256).await, Ok(None));
    });
}

#[test]
fn a_purge_deletes_old_transcripts_of_recordings_without_a_note() {
    block_on(async {
        let pool = pool().await;
        let kept = recording(1, 1_000);
        let digest = |seed| {
            let file = recordings::describe_recording(&webm(seed)).unwrap();
            serde_json::to_value(file).unwrap()["sha256"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let mut with_recording = note("spoken", "");
        with_recording.recordings = vec![kept];
        create_from_pool(&pool, with_recording).await.unwrap();
        for seed in [1, 2] {
            save_transcript_from_pool(&pool, &digest(seed), &transcript(&[("hi", 0.0)]))
                .await
                .unwrap();
        }

        purge_expired_trash(&pool).await.unwrap();
        assert!(
            load_transcript_from_pool(&pool, &digest(2))
                .await
                .unwrap()
                .is_some()
        );

        age_transcripts(&pool).await;
        let purge = purge_expired_trash(&pool).await.unwrap();
        assert_eq!(purge.purged, 0);
        assert!(
            load_transcript_from_pool(&pool, &digest(1))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(load_transcript_from_pool(&pool, &digest(2)).await, Ok(None));
    });
}
