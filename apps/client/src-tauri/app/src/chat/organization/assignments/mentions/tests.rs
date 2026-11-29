use super::*;
use crate::chat::organization::tests::migrated_pool;
use crate::chat::organization::workflow::ChatWriters;

async fn insert_device(pool: &SqlitePool, index: u8, device_id: &str, kind: &str) {
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (zeroblob(16), 'vault', 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision)
         VALUES (zeroblob(16), ?1, ?2, ?3, ?4, 'member', 0)",
    )
    .bind(device_id)
    .bind(vec![index; 32])
    .bind(vec![index; 32])
    .bind(kind)
    .execute(pool)
    .await
    .unwrap();
}

fn agent() -> ChatParticipantId {
    ChatParticipantId::new("agent:helper").unwrap()
}

#[tokio::test]
async fn every_device_of_the_owner_picks_the_same_executor_for_a_mention() {
    let pool = migrated_pool().await;
    insert_device(&pool, 1, "device:b-desktop", "desktop").await;
    insert_device(&pool, 2, "device:a-desktop", "desktop").await;
    insert_device(&pool, 3, "device:0-phone", "mobile").await;
    let writers = ChatWriters::new(
        ["device:a-desktop", "device:b-desktop", "device:0-phone"].map(String::from),
    );
    let mut chosen = Vec::new();
    for id in ["device:a-desktop", "device:b-desktop", "device:0-phone"] {
        let device = PostingDevice {
            id,
            can_execute: id.ends_with("desktop"),
            chat_writers: &writers,
        };
        let mut conn = pool.acquire().await.unwrap();
        chosen.push(mention_executor(&mut conn, &agent(), device).await.unwrap());
    }
    assert_eq!(
        chosen,
        vec![Some("device:a-desktop".to_string()); 3],
        "each device picks the lowest desktop, never a phone, so only one creates the work"
    );
}

#[tokio::test]
async fn a_mention_names_no_executor_without_a_desktop_chat_writer() {
    let pool = migrated_pool().await;
    insert_device(&pool, 1, "device:desktop", "desktop").await;
    insert_device(&pool, 2, "device:phone", "mobile").await;
    let writers = ChatWriters::new(["device:phone".to_string()]);
    let device = PostingDevice {
        id: "device:phone",
        can_execute: false,
        chat_writers: &writers,
    };
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        mention_executor(&mut conn, &agent(), device).await.unwrap(),
        None
    );
}

#[test]
fn the_assignment_of_a_mention_has_the_same_id_on_every_device() {
    let message = ChatConversationItemId::new("item:mention").unwrap();
    let first = work_assignment_id(&message, &agent(), None).unwrap();
    let second = work_assignment_id(&message, &agent(), None).unwrap();
    assert_eq!(first, second);
}

#[tokio::test]
async fn a_mention_that_names_no_published_agent_starts_nothing() {
    let pool = migrated_pool().await;
    let writers = ChatWriters::new(["device:desktop".to_string()]);
    let device = PostingDevice {
        id: "device:desktop",
        can_execute: true,
        chat_writers: &writers,
    };
    assert_eq!(
        start_granted_mention(&pool, "reference:unknown", device)
            .await
            .unwrap(),
        None
    );
}
