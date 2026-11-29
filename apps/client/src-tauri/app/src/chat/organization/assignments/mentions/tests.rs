use super::*;
use crate::chat::organization::tests::migrated_pool;
use crate::chat::organization::workflow::ChatWriters;
use ganbaru_contacts::PersonKeyPair;

fn space() -> SpaceId {
    SpaceId::from_slice(&[3; 16]).unwrap()
}

fn person(seed: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap()
}

/// Inserts a device of the space's signed device set, enrolled under the person of `owner`.
async fn insert_device(pool: &SqlitePool, index: u8, device_id: &str, kind: &str, owner: u8) {
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (?, 'vault', 0)",
    )
    .bind(space().as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
             person_key)
         VALUES (?1, ?2, ?3, ?4, ?5, 'member', 0, ?6)",
    )
    .bind(space().as_bytes().as_slice())
    .bind(device_id)
    .bind(vec![index; 32])
    .bind(vec![index; 32])
    .bind(kind)
    .bind(person(owner).public_key().as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
}

async fn executor(pool: &SqlitePool, owner: u8) -> Option<String> {
    let mut conn = pool.acquire().await.unwrap();
    mention_executor(&mut conn, space(), &person(owner).public_key().contact_id())
        .await
        .unwrap()
}

fn agent() -> ChatParticipantId {
    ChatParticipantId::new("agent:helper").unwrap()
}

#[tokio::test]
async fn the_executor_is_the_lowest_desktop_of_this_person_in_the_signed_device_set() {
    let pool = migrated_pool().await;
    insert_device(&pool, 1, "device:b-desktop", "desktop", 1).await;
    insert_device(&pool, 2, "device:a-desktop", "desktop", 1).await;
    insert_device(&pool, 3, "device:0-phone", "mobile", 1).await;
    insert_device(&pool, 4, "device:0-desktop", "desktop", 2).await;
    assert_eq!(
        executor(&pool, 1).await.as_deref(),
        Some("device:a-desktop"),
        "a phone and another person's lower desktop are never this person's executor"
    );
    assert_eq!(
        executor(&pool, 2).await.as_deref(),
        Some("device:0-desktop")
    );
}

#[tokio::test]
async fn removed_and_held_desktops_never_execute_a_mention() {
    let pool = migrated_pool().await;
    insert_device(&pool, 1, "device:a-desktop", "desktop", 1).await;
    insert_device(&pool, 2, "device:b-desktop", "desktop", 1).await;
    insert_device(&pool, 3, "device:c-desktop", "desktop", 1).await;
    sqlx::query(
        "UPDATE sync_devices SET removed_revision = 1 WHERE device_id = 'device:a-desktop'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE sync_devices SET held = 1 WHERE device_id = 'device:b-desktop'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        executor(&pool, 1).await.as_deref(),
        Some("device:c-desktop")
    );
    sqlx::query("UPDATE sync_devices SET person_key = NULL WHERE device_id = 'device:c-desktop'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(executor(&pool, 1).await, None);
}

#[tokio::test]
async fn devices_with_different_writer_sets_pick_the_same_executor() {
    // The choice reads only the signed device set, so the writers each device has seen do not
    // change it.
    let first = migrated_pool().await;
    let second = migrated_pool().await;
    for pool in [&first, &second] {
        insert_device(pool, 1, "device:a-desktop", "desktop", 1).await;
        insert_device(pool, 2, "device:b-desktop", "desktop", 1).await;
    }
    sqlx::query(
        "INSERT INTO sync_writers
            (space_id, writer_id, public_key, device_id, certificate, state, stored_seq,
             applied_seq, head_hash, head_clock, created_at_ms)
         VALUES (?1, ?2, ?3, 'device:b-desktop', x'00', 'active', 1, 1, ?3, 1, 0)",
    )
    .bind(space().as_bytes().as_slice())
    .bind(vec![9_u8; 16])
    .bind(vec![9_u8; 32])
    .execute(&second)
    .await
    .unwrap();
    assert_eq!(executor(&first, 1).await, executor(&second, 1).await);
    assert_eq!(
        executor(&first, 1).await.as_deref(),
        Some("device:a-desktop")
    );
}

#[tokio::test]
async fn a_mention_names_no_executor_without_an_enrolled_desktop() {
    let pool = migrated_pool().await;
    insert_device(&pool, 2, "device:phone", "mobile", 1).await;
    assert_eq!(executor(&pool, 1).await, None);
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
