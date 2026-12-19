use serde_json::Value;
use std::collections::HashMap;

use super::helpers::*;
use crate::data_sources::people::PeopleNames;

const BEA: &str = "person:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const HELPER: &str = "agent:0123456789abcdef0123456789abcdef";

async fn people_pool() -> SqlitePool {
    let pool = migrated_memory_pool().await;
    create_page(&pool, PAGE_A, BLOCK_A).await;
    databases::create_database(
        &pool,
        NoteDatabaseCreate {
            id: DATABASE_A.to_string(),
            data_source_id: DATA_SOURCE_A.to_string(),
            view_id: DATABASE_VIEW_A.to_string(),
            title: "Tasks".to_string(),
            parent: Some(page_parent(PAGE_A)),
            after_block_id: Some(BLOCK_A.to_string()),
            replace_block_id: None,
            icon: None,
            cover: None,
        },
    )
    .await
    .unwrap();
    data_sources::schema::update_data_source_schema(
        &pool,
        DATA_SOURCE_A,
        None,
        None,
        NoteDataSourceSchemaUpdate {
            properties: json!({
                "Name": { "id": "title", "name": "Name", "type": "title", "title": {} },
                "Owner": { "id": "owner", "name": "Owner", "type": "people", "people": {} }
            }),
        },
    )
    .await
    .unwrap();
    for (id, block, title) in [(PAGE_B, BLOCK_B, "Beta"), (PAGE_C, BLOCK_C, "Alpha")] {
        data_sources::rows::create_data_source_row_page(
            &pool,
            DATA_SOURCE_A,
            NoteDataSourceRowPageCreate {
                id: id.to_string(),
                title: title.to_string(),
                first_block_id: block.to_string(),
                properties: None,
            },
        )
        .await
        .unwrap();
    }
    pool
}

async fn set_owner(pool: &SqlitePool, page_id: &str, value: Value) -> Result<(), String> {
    data_sources::layouts::table::update_data_source_row_property(
        pool,
        DATA_SOURCE_A,
        page_id,
        NoteDataSourceRowPropertyUpdate {
            property_id: "owner".to_string(),
            value,
        },
    )
    .await
    .map(|_| ())
}

fn names() -> PeopleNames {
    PeopleNames::new(HashMap::from([
        (BEA.to_string(), "Bea".to_string()),
        (HELPER.to_string(), "Helper".to_string()),
    ]))
}

fn row_titles(table: &Value) -> Vec<String> {
    table["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row["properties"]["Name"]["title"][0]["plain_text"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[test]
fn people_edits_store_references_by_id_and_refuse_broken_values() {
    crate::test_block_on(async {
        let pool = people_pool().await;
        set_owner(
            &pool,
            PAGE_B,
            json!([{ "id": BEA }, { "id": HELPER }, { "name": "Carl" }]),
        )
        .await
        .unwrap();
        let stored: String = sqlx::query_scalar(
            "SELECT value FROM notes_page_property_values WHERE page_id = ? AND property_id = 'owner'",
        )
        .bind(PAGE_B)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&stored).unwrap(),
            json!([{ "id": BEA }, { "id": HELPER }, { "name": "Carl" }])
        );

        for broken in [
            json!([{ "id": BEA, "name": "Copied" }]),
            json!([{ "id": BEA }, { "id": BEA }]),
            json!([{ "name": "Carl" }, { "name": "Carl" }]),
            json!([{ "name": " Carl" }]),
            json!([{ "name": "" }]),
            json!({ "id": BEA }),
            Value::Array(
                (0..101)
                    .map(|index| json!({ "name": format!("Person {index}") }))
                    .collect(),
            ),
        ] {
            assert!(
                set_owner(&pool, PAGE_C, broken.clone()).await.is_err(),
                "{broken}"
            );
        }

        let bulk = data_sources::layouts::table::update_data_source_rows_property(
            &pool,
            DATA_SOURCE_A,
            &[PAGE_B.to_string(), PAGE_C.to_string()],
            NoteDataSourceRowPropertyUpdate {
                property_id: "owner".to_string(),
                value: json!([{ "name": "Carl" }]),
            },
        )
        .await;
        assert!(bulk.is_err());
    });
}

#[test]
fn people_sorts_filters_groups_and_exports_read_current_names() {
    crate::test_block_on(async {
        let pool = people_pool().await;
        set_owner(&pool, PAGE_B, json!([{ "id": BEA }]))
            .await
            .unwrap();
        set_owner(&pool, PAGE_C, json!([{ "name": "Carl" }]))
            .await
            .unwrap();
        let update: NoteDataSourceTableViewUpdate = serde_json::from_value(json!({
            "filter": [{ "property_id": "owner", "condition": "contains", "value": "a" }],
            "sorts": [{ "property_id": "owner", "direction": "ascending" }],
            "configuration": {
                "property_order": [], "hidden_property_ids": [], "column_widths": {},
                "row_open_mode": "full_page", "group_property_id": "owner"
            }
        }))
        .unwrap();
        data_sources::layouts::table::update_data_source_table_view(
            &pool,
            DATA_SOURCE_A,
            None,
            None,
            update,
        )
        .await
        .unwrap();

        let window = |people_names: PeopleNames, page_size: i64, start_cursor: Option<String>| {
            NoteDataSourceViewWindowRequest {
                start_cursor,
                page_size: Some(page_size),
                range_start: None,
                range_end: None,
                people_names,
            }
        };
        let unnamed = data_sources::layouts::table::data_source_table_view_window(
            &pool,
            DATA_SOURCE_A,
            None,
            None,
            window(PeopleNames::default(), 10, None),
        )
        .await
        .unwrap();
        assert_eq!(
            row_titles(&serde_json::to_value(unnamed).unwrap()),
            ["Alpha", "Beta"]
        );

        let first = serde_json::to_value(
            data_sources::layouts::table::data_source_table_view_window(
                &pool,
                DATA_SOURCE_A,
                None,
                None,
                window(names(), 1, None),
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(row_titles(&first), ["Beta"]);
        assert_eq!(first["total_row_count"], 2);
        assert_eq!(
            first["rows"][0]["properties"]["Owner"]["people"],
            json!([{ "id": BEA }])
        );
        let groups = &first["group_counts"];
        assert_eq!(groups[BEA], 1);
        assert_eq!(groups["name:Carl"], 1);
        let second = serde_json::to_value(
            data_sources::layouts::table::data_source_table_view_window(
                &pool,
                DATA_SOURCE_A,
                None,
                None,
                window(
                    names(),
                    1,
                    first["next_cursor"].as_str().map(str::to_string),
                ),
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(row_titles(&second), ["Alpha"]);

        let export = data_sources::csv_export::export_csv(
            &pool,
            DATA_SOURCE_A,
            NoteDataSourceCsvExportRequest {
                database_id: None,
                view_id: None,
                scope: Some("view".to_string()),
                people_names: names(),
            },
        )
        .await
        .unwrap();
        let lines = export.csv.lines().collect::<Vec<_>>();
        assert_eq!(lines[1..], ["Beta,Bea", "Alpha,Carl"]);
    });
}

#[test]
fn people_board_groups_show_current_names() {
    crate::test_block_on(async {
        let pool = people_pool().await;
        set_owner(&pool, PAGE_B, json!([{ "id": BEA }, { "name": "Carl" }]))
            .await
            .unwrap();
        data_sources::layouts::board::update_data_source_board_view(
            &pool,
            DATA_SOURCE_A,
            None,
            None,
            NoteDataSourceBoardViewUpdate {
                people_names: Default::default(),
                filter: Vec::new(),
                sorts: Vec::new(),
                configuration: NoteDataSourceBoardConfigurationUpdate {
                    group_property_id: Some("owner".to_string()),
                    group_order: Vec::new(),
                    hidden_group_ids: Vec::new(),
                    visible_property_ids: Vec::new(),
                    row_open_mode: "side_panel".to_string(),
                },
            },
        )
        .await
        .unwrap();
        let board = serde_json::to_value(
            data_sources::layouts::board::data_source_board_view_window(
                &pool,
                DATA_SOURCE_A,
                None,
                None,
                NoteDataSourceViewWindowRequest {
                    people_names: names(),
                    ..Default::default()
                },
            )
            .await
            .unwrap(),
        )
        .unwrap();
        let labels = board["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| {
                (
                    group["id"].as_str().unwrap().to_string(),
                    group["name"].as_str().unwrap().to_string(),
                    group["rows"].as_array().unwrap().len(),
                )
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&(BEA.to_string(), "Bea".to_string(), 1)));
        assert!(labels.contains(&("name:Carl".to_string(), "Carl".to_string(), 1)));
        assert!(labels.contains(&("__empty__".to_string(), "No value".to_string(), 1)));
    });
}
