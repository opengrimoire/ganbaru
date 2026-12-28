use super::*;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

const SOUNDSCAPE_ICON: &str = "project-icons/soundscape.png";
const EMOJI_ICON: &str = "project-icons/emoji.png";
const BLOCK_ICON: &str = "project-icons/block.webp";
const HISTORY_ICON: &str = "project-icons/history.jpg";
const UNUSED_ICON: &str = "project-icons/unused.png";

async fn migrated_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    // Reference rows are seeded without their owning pages and users.
    sqlx::raw_sql("PRAGMA foreign_keys=OFF")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

fn custom_emoji_icon(path: &str) -> String {
    serde_json::json!({
        "type": "custom_emoji",
        "custom_emoji": { "id": "emoji", "ganbaru_asset_path": path },
    })
    .to_string()
}

async fn seed_references(pool: &SqlitePool) {
    sqlx::query(
        "UPDATE music_soundscapes SET icon = ?1
         WHERE id = (SELECT id FROM music_soundscapes ORDER BY id LIMIT 1)",
    )
    .bind(format!("asset:{SOUNDSCAPE_ICON}"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_custom_emojis (id, name, asset_path, order_key, asset_byte_size)
         VALUES ('e', 'e', ?1, 'a1', 1)",
    )
    .bind(EMOJI_ICON)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, attrs, order_key)
         VALUES ('b', 'p', 'page_id', 'p', 'callout', ?1, 'a0')",
    )
    .bind(format!(
        r#"{{"callout":{{"icon":{}}}}}"#,
        custom_emoji_icon(BLOCK_ICON)
    ))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notes_page_history_snapshots (
            id, page_id, parent_type, properties, blocks, reason, created_by,
            page_created_time, page_last_edited_time
         ) VALUES ('s', 'p', 'workspace', '{}', ?1, 'edit', 'u', 't', 't')",
    )
    .bind(format!(
        r#"[{{"payload":{{"icon":{}}}}}]"#,
        custom_emoji_icon(HISTORY_ICON)
    ))
    .execute(pool)
    .await
    .unwrap();
}

#[test]
fn reference_scan_finds_icon_columns_and_nested_notes_json() {
    block_on(async {
        let pool = migrated_pool().await;
        seed_references(&pool).await;
        let candidates = [
            SOUNDSCAPE_ICON,
            EMOJI_ICON,
            BLOCK_ICON,
            HISTORY_ICON,
            UNUSED_ICON,
        ];
        let referenced = referenced_project_icons(&pool, &candidates).await.unwrap();
        let expected = [SOUNDSCAPE_ICON, EMOJI_ICON, BLOCK_ICON, HISTORY_ICON]
            .map(str::to_string)
            .into_iter()
            .collect::<HashSet<_>>();
        assert_eq!(referenced, expected);
    });
}

#[test]
fn only_icons_this_process_created_are_deletion_candidates() {
    let icon_dir = Path::new("/vault/assets/project-icons");
    let created = HashSet::from([icon_dir.join("draft.png")]);
    let requested = ["project-icons/draft.png", "project-icons/older.png"].map(String::from);
    let candidates = created_icon_candidates(icon_dir, &requested, &created).unwrap();
    assert_eq!(
        candidates,
        BTreeMap::from([(
            "project-icons/draft.png".to_string(),
            icon_dir.join("draft.png")
        )])
    );
    let escape = [" project-icons/draft.png ", "project-icons/../draft.png"].map(String::from);
    assert!(created_icon_candidates(icon_dir, &escape, &created).is_err());
}

#[test]
fn reference_scan_covers_every_icon_column_in_the_schema() {
    block_on(async {
        let pool = migrated_pool().await;
        let icon_columns = sqlx::query_as::<_, (String, String)>(
            "SELECT m.name, p.name
             FROM sqlite_schema AS m
             JOIN pragma_table_info(m.name) AS p
             WHERE m.type = 'table' AND (p.name = 'icon' OR p.name GLOB '*_icon')",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(icon_columns.len() >= 10, "{icon_columns:?}");
        let scanned = text_columns_by_table(&pool).await.unwrap();
        for (table, column) in icon_columns {
            assert!(
                scanned
                    .get(&table)
                    .is_some_and(|columns| columns.contains(&column)),
                "{table}.{column} is not scanned"
            );
        }
    });
}
