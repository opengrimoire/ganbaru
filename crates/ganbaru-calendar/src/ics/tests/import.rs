//! Imports into a database.

use serde_json::json;
use sqlx::SqlitePool;

use super::*;
use crate::ics::import_ics;
use crate::test_support::block_on;

pub(in crate::ics) async fn pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

async fn import(pool: &SqlitePool, file_name: &str, contents: &str) -> Result<Value, String> {
    let file = IcsFileImport {
        file_name: file_name.to_string(),
        contents: contents.to_string(),
        source_kind: IcsSourceKind::ArchiveEntry,
        device_zone: "UTC".to_string(),
    };
    let imported = import_ics(pool, file).await?;
    Ok(serde_json::to_value(imported).unwrap())
}

async fn count(pool: &SqlitePool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[test]
fn importing_a_file_again_updates_its_calendar() {
    block_on(async {
        let pool = pool().await;
        let calendars = count(&pool, "SELECT COUNT(*) FROM calendars").await;
        let text = |title: &str| {
            calendar(&[&meeting(
                "again@example.com",
                &[&format!("SUMMARY:{title}"), "CONTACT:desk@example.com"],
            )])
        };
        let first = import(&pool, "work.ics", &text("Before")).await.unwrap();
        assert_eq!(first["summary"]["added"], 1);
        assert_eq!(first["fileWarnings"], json!([]));
        let second = import(&pool, "work.ics", &text("After")).await.unwrap();
        assert_eq!(second["summary"]["updated"], 1);
        assert_eq!(second["calendar"]["id"], first["calendar"]["id"]);

        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM calendars").await,
            calendars + 1
        );
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT e.title, o.source_kind FROM calendar_events e
             JOIN icalendar_components c ON c.id = e.icalendar_component_id
             JOIN icalendar_objects o ON o.id = c.object_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [("After".to_string(), "import-zip-entry".to_string())]
        );
    });
}

#[test]
fn a_file_without_anything_to_import_adds_no_calendar() {
    block_on(async {
        let pool = pool().await;
        let calendars = count(&pool, "SELECT COUNT(*) FROM calendars").await;
        let result = import(&pool, "broken.ics", "not an ics file")
            .await
            .unwrap();
        assert_eq!(result["calendar"], Value::Null);
        assert_eq!(result["summary"], Value::Null);
        assert_eq!(result["fileWarnings"].as_array().unwrap().len(), 1);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM calendars").await,
            calendars
        );
    });
}

#[test]
fn a_failed_import_leaves_no_calendar() {
    block_on(async {
        let pool = pool().await;
        let calendars = count(&pool, "SELECT COUNT(*) FROM calendars").await;
        sqlx::raw_sql(
            "CREATE TRIGGER refuse BEFORE INSERT ON calendar_events
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .execute(&pool)
        .await
        .unwrap();
        let text = calendar(&[&meeting("refused@example.com", &[])]);
        assert!(import(&pool, "refused.ics", &text).await.is_err());
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM calendars").await,
            calendars
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM icalendar_objects").await,
            0
        );
    });
}

#[test]
fn file_warnings_have_a_code_and_a_message() {
    block_on(async {
        let pool = pool().await;
        let text = calendar(&["BEGIN:VEVENT\r\nSUMMARY:No UID\r\nEND:VEVENT"]);
        let result = import(&pool, "warned.ics", &text).await.unwrap();
        assert_eq!(result["summary"]["added"], 0);
        assert_eq!(
            result["fileWarnings"],
            json!([{"code": "missing-uid", "message": "VEVENT missing UID; skipped."}])
        );
    });
}
