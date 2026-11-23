use super::helpers::*;

/// A title that must stay with its page and never appear in a row of another page.
const PRIVATE_MARKER: &str = "PRIVATE-TITLE-MARKER-7f3a";
/// A person name that must never be stored in a mention.
const PERSON_MARKER: &str = "PERSON-NAME-MARKER-91c2";
const PERSON_ID: &str = "person:AbCdEfGhIjKlMnOpQrStUvWxYz012345";

fn mention_with_text(mention: serde_json::Value, text: &str) -> serde_json::Value {
    let mut item = mention;
    item["plain_text"] = json!(text);
    item
}

fn database_mention(database_id: &str) -> serde_json::Value {
    json!({
        "type": "mention",
        "mention": { "type": "database", "database": { "id": database_id } },
        "annotations": {
            "bold": false, "italic": false, "strikethrough": false,
            "underline": false, "code": false, "color": "default"
        },
        "plain_text": "",
        "href": null
    })
}

#[test]
fn id_only_mentions_refuse_a_title_snapshot() {
    let paragraph = |item: serde_json::Value| json!({ "rich_text": [item], "color": "default" });
    let targets = [
        page_mention(PAGE_B, ""),
        user_mention(PERSON_ID, ""),
        project_task_mention(PAGE_B, ""),
        database_mention(PAGE_B),
    ];
    for target in targets {
        assert_eq!(
            validation::validate_block_payload(
                "paragraph",
                &paragraph(mention_with_text(target.clone(), ""))
            ),
            Ok(()),
            "{target}"
        );
        let refusal = validation::validate_block_payload(
            "paragraph",
            &paragraph(mention_with_text(target.clone(), PRIVATE_MARKER)),
        )
        .unwrap_err();
        assert!(refusal.contains("must be empty"), "{target}: {refusal}");
        assert!(!refusal.contains(PRIVATE_MARKER), "{refusal}");
    }
    assert_eq!(
        validation::validate_block_payload(
            "paragraph",
            &paragraph(date_mention("2026-07-05", "Sunday", false))
        ),
        Ok(()),
        "a date mention keeps its own text"
    );
}

#[test]
fn a_comment_of_one_id_only_mention_is_not_empty() {
    assert_eq!(
        validation::validate_comment_rich_text(&[user_mention(PERSON_ID, "")]),
        Ok(())
    );
    assert!(validation::validate_comment_rich_text(&[rich_text("  ")]).is_err());
}

#[test]
fn a_page_name_is_refused_when_it_is_already_taken() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        let add = |page: &'static str, id: &'static str, alias: &'static str| {
            let pool = pool.clone();
            async move {
                links::add_page_alias(
                    &pool,
                    page,
                    NotePageAliasCreate {
                        id: id.to_string(),
                        alias: alias.to_string(),
                    },
                )
                .await
            }
        };
        add(PAGE_A, BLOCK_C, "Home").await.unwrap();
        assert_eq!(
            add(PAGE_B, BLOCK_D, "  home ").await.err().unwrap(),
            "page alias already exists"
        );
        assert_eq!(
            add(PAGE_A, BLOCK_E, "HOME").await.err().unwrap(),
            "page alias already exists"
        );
        add(PAGE_B, BLOCK_D, "Away").await.unwrap();
    });
}

#[test]
fn names_that_repeat_across_spaces_resolve_to_the_earliest_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        // A merge can bring the same name from another space, which no longer violates an index.
        for (id, page, created) in [
            (BLOCK_D, PAGE_B, "2026-01-02T00:00:00.000Z"),
            (BLOCK_C, PAGE_A, "2026-01-02T00:00:00.000Z"),
            (BLOCK_E, PAGE_B, "2026-01-03T00:00:00.000Z"),
        ] {
            sqlx::query(
                "INSERT INTO notes_page_aliases
                     (id, page_id, alias, normalized_alias, created_time, last_edited_time)
                 VALUES (?, ?, 'Home', 'home', ?, ?)",
            )
            .bind(id)
            .bind(page)
            .bind(created)
            .bind(created)
            .execute(&pool)
            .await
            .unwrap();
        }
        let resolver = links::local_link_resolver(&pool).await.unwrap();
        let resolved = links::page_ids_from_local_notes_url(
            "http://localhost:1420/?view=notes#notes?alias=Home",
            &resolver,
        );
        assert_eq!(
            resolved,
            vec![PAGE_A.to_string()],
            "lowest id of the earliest name"
        );
    });
}

/// Whether a row text holds a marker as text or inside a blob column, which the row text spells in hex.
fn holds(text: &str, marker: &str) -> bool {
    let hex = marker
        .bytes()
        .map(|byte| format!("{byte:02X}"))
        .collect::<String>();
    text.contains(marker) || text.contains(&hex)
}

/// Every text a row holds, joined, for each table and row of the vault that Notes owns.
async fn notes_rows_as_text(pool: &SqlitePool) -> Vec<(String, String, String)> {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, COALESCE(sql, '') FROM sqlite_master
         WHERE type = 'table' AND name LIKE 'notes\\_%' ESCAPE '\\'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let virtual_tables: Vec<String> = tables
        .iter()
        .filter(|(_, sql)| sql.to_uppercase().starts_with("CREATE VIRTUAL"))
        .map(|(name, _)| name.clone())
        .collect();
    let mut rows = Vec::new();
    for (table, _) in &tables {
        if virtual_tables
            .iter()
            .any(|name| table == name || table.starts_with(&format!("{name}_")))
        {
            continue;
        }
        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{table}')"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        let text_of = columns
            .iter()
            .map(|column| {
                format!(
                    "CASE typeof(\"{column}\") WHEN 'blob' THEN hex(\"{column}\")
                     ELSE COALESCE(CAST(\"{column}\" AS TEXT), '') END"
                )
            })
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let identity_of = ["id", "page_id", "parent_page_id"]
            .iter()
            .filter(|name| columns.iter().any(|column| column == *name))
            .map(|name| format!("COALESCE(CAST(\"{name}\" AS TEXT), '')"))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let identity_of = if identity_of.is_empty() {
            "''".to_string()
        } else {
            identity_of
        };
        let found: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {identity_of}, {text_of} FROM \"{table}\""
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        rows.extend(
            found
                .into_iter()
                .map(|(identity, text)| (table.clone(), identity, text)),
        );
    }
    rows
}

/// A vault with a shared page that mentions a private page, a database, a person, and a task: no
/// row of the shared page, its comments, or any index derived from them holds the private marker.
#[test]
fn a_shared_page_that_mentions_private_content_stores_no_private_title() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        writes::update_page(
            &pool,
            PAGE_B,
            NotePageUpdate {
                title: Some(PRIVATE_MARKER.to_string()),
                parent: None,
                properties: None,
                icon: OptionalJsonValue::Unset,
                cover: OptionalJsonValue::Unset,
            },
        )
        .await
        .unwrap();

        writes::update_block(
            &pool,
            BLOCK_A,
            block_update(
                "paragraph",
                json!({
                    "rich_text": [
                        rich_text("See "),
                        page_mention(PAGE_B, PRIVATE_MARKER),
                        rich_text(" and "),
                        database_mention(DATABASE_A),
                        rich_text(" with "),
                        user_mention(PERSON_ID, PERSON_MARKER),
                        rich_text(" on "),
                        project_task_mention(BLOCK_F, PRIVATE_MARKER),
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
                rich_text: vec![
                    rich_text("Ping "),
                    user_mention(PERSON_ID, PERSON_MARKER),
                    page_mention(PAGE_B, PRIVATE_MARKER),
                ],
                attachments: None,
            },
        )
        .await
        .unwrap();
        links::backlinks::rebuild_index(&pool).await.unwrap();

        let rows = notes_rows_as_text(&pool).await;
        let titled = rows
            .iter()
            .filter(|(_, _, text)| holds(text, PRIVATE_MARKER))
            .collect::<Vec<_>>();
        assert!(!titled.is_empty(), "the private page keeps its own title");
        for (table, identity, _) in &titled {
            assert!(
                identity.contains(PAGE_B),
                "{table} row {identity} outside the private page holds its title"
            );
        }
        assert!(
            rows.iter().all(|(_, _, text)| !holds(text, PERSON_MARKER)),
            "no row stores a person name"
        );
    });
}
