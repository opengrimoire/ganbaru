use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::test_support::block_on;

const VAULT: &str = "vault-a";
const PHONE: &str = "phone-one";
const OTHER_PHONE: &str = "phone-two";

async fn migrated_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory database");
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .expect("apply migrations");
    pool
}

fn app(name: &str, package_name: &str) -> DeviceApp {
    DeviceApp {
        name: name.to_string(),
        package_name: package_name.to_string(),
        kind: None,
    }
}

/// Enrolls `device_id` in a space, removed at a later revision when `removed`.
async fn enroll(pool: &SqlitePool, space: u8, device_id: &str, removed: bool) {
    let mut connection = pool.acquire().await.unwrap();
    // The space row carries unrelated bookkeeping this query never reads.
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
             removed_revision)
         VALUES (?, ?, zeroblob(32), zeroblob(32), 'mobile', 'member', 1, ?)",
    )
    .bind(vec![space; 32])
    .bind(device_id)
    .bind(removed.then_some(2_i64))
    .execute(&mut *connection)
    .await
    .unwrap();
}

#[test]
fn an_unchanged_list_writes_nothing_whatever_its_order() {
    block_on(async {
        let pool = migrated_pool().await;
        let apps = [
            app("Video", "com.example.video"),
            app("Chat", "com.example.chat"),
        ];
        assert!(publish(&pool, PHONE, &apps).await.unwrap());
        let reordered = [apps[1].clone(), apps[0].clone()];
        assert!(!publish(&pool, PHONE, &reordered).await.unwrap());
        assert_eq!(list(&pool).await.unwrap(), reordered);
    });
}

#[test]
fn an_uninstalled_or_renamed_app_replaces_the_phones_list() {
    block_on(async {
        let pool = migrated_pool().await;
        let apps = [
            app("Video", "com.example.video"),
            app("Chat", "com.example.chat"),
        ];
        publish(&pool, PHONE, &apps).await.unwrap();
        let after = [app("Messages", "com.example.chat")];
        assert!(publish(&pool, PHONE, &after).await.unwrap());
        assert_eq!(list(&pool).await.unwrap(), after);
    });
}

#[test]
fn an_empty_listing_keeps_the_last_shared_list() {
    block_on(async {
        let pool = migrated_pool().await;
        let apps = [app("Video", "com.example.video")];
        assert!(!publish(&pool, PHONE, &[]).await.unwrap());
        publish(&pool, PHONE, &apps).await.unwrap();
        assert!(!publish(&pool, PHONE, &[]).await.unwrap());
        assert_eq!(list(&pool).await.unwrap(), apps);
    });
}

#[test]
fn lists_of_several_phones_merge_by_package_and_sort_by_name() {
    block_on(async {
        let pool = migrated_pool().await;
        publish(
            &pool,
            PHONE,
            &[
                app("video", "com.example.video"),
                app("Zebra", "com.example.zebra"),
            ],
        )
        .await
        .unwrap();
        publish(
            &pool,
            OTHER_PHONE,
            &[
                app("Vídeo", "Com.Example.Video"),
                app("Chat", "com.example.chat"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(
            list(&pool).await.unwrap(),
            [
                app("Chat", "com.example.chat"),
                app("video", "com.example.video"),
                app("Zebra", "com.example.zebra"),
            ]
        );
    });
}

#[test]
fn a_phone_removed_from_sync_no_longer_offers_its_apps() {
    block_on(async {
        let pool = migrated_pool().await;
        publish(&pool, PHONE, &[app("Video", "com.example.video")])
            .await
            .unwrap();
        publish(&pool, OTHER_PHONE, &[app("Chat", "com.example.chat")])
            .await
            .unwrap();
        enroll(&pool, 1, PHONE, true).await;
        enroll(&pool, 1, OTHER_PHONE, false).await;
        assert_eq!(
            list(&pool).await.unwrap(),
            [app("Chat", "com.example.chat")]
        );

        // Another space still counts the phone in.
        enroll(&pool, 2, PHONE, false).await;
        assert_eq!(list(&pool).await.unwrap().len(), 2);
    });
}

#[test]
fn an_unreadable_list_leaves_the_other_phones_apps() {
    block_on(async {
        let pool = migrated_pool().await;
        sqlx::query("INSERT INTO distractions_device_apps VALUES (?, '[{\"name\":1}]')")
            .bind(PHONE)
            .execute(&pool)
            .await
            .unwrap();
        let apps = [app("Chat", "com.example.chat")];
        publish(&pool, OTHER_PHONE, &apps).await.unwrap();
        assert_eq!(list(&pool).await.unwrap(), apps);
    });
}

#[test]
fn a_stored_list_always_passes_the_checks_of_the_receiving_device() {
    let long_name = "語".repeat(MAX_APP_NAME_CHARS + 40);
    let many: Vec<DeviceApp> = (0..MAX_DEVICE_APPS + 40)
        .map(|index| {
            app(
                &long_name,
                &format!("com.example.{}{index}", "a".repeat(200)),
            )
        })
        .chain([
            app("Broken", "not a package"),
            app(" ", "com.example.blank"),
        ])
        .collect();
    let json = encode(&many).unwrap().unwrap();
    assert!(json.len() <= MAX_DEVICE_APPS_JSON_CHARS);
    assert!(!parse_device_apps(&json).unwrap().is_empty());

    let short: Vec<DeviceApp> = (0..MAX_DEVICE_APPS + 40)
        .map(|index| app("App", &format!("com.example.app{index}")))
        .collect();
    let json = encode(&short).unwrap().unwrap();
    assert_eq!(parse_device_apps(&json).unwrap().len(), MAX_DEVICE_APPS);
}

#[test]
fn a_listing_is_due_once_per_vault_and_then_only_when_asked_for() {
    let start = Instant::now();
    let mut schedule = PublishSchedule::default();
    assert!(schedule.is_due(VAULT, start));
    schedule.succeeded(VAULT, start);
    assert!(!schedule.is_due(VAULT, start + RELIST_INTERVAL * 10));
    assert!(schedule.is_due("vault-b", start));

    schedule.request();
    assert!(!schedule.is_due(VAULT, start + RELIST_INTERVAL / 2));
    let later = start + RELIST_INTERVAL;
    assert!(schedule.is_due(VAULT, later));
    schedule.succeeded(VAULT, later);
    assert!(!schedule.is_due(VAULT, later + RELIST_INTERVAL));
}

#[test]
fn a_failed_listing_waits_before_the_next_attempt() {
    let start = Instant::now();
    let mut schedule = PublishSchedule::default();
    schedule.failed(start);
    schedule.request();
    assert!(!schedule.is_due(VAULT, start + RETRY_INTERVAL / 2));
    assert!(schedule.is_due(VAULT, start + RETRY_INTERVAL));
}

#[test]
fn a_phone_app_carries_the_category_that_covers_it() {
    let mut game = app("Tiny Tower", "com.example.tower");
    game.kind = Some(GAME_APP_KIND.to_string());
    let categories: Vec<_> = [
        app("Instagram", "com.instagram.android"),
        game,
        app("Notes", "com.example.notes"),
    ]
    .into_iter()
    .map(|app| PhoneApp::from(app).category)
    .collect();
    assert_eq!(categories, [Some("social-media"), Some("gaming"), None]);
}
