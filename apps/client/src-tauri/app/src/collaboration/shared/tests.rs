//! The shared roots read against a migrated vault database: owned and joined roots, a pending
//! root, a closed space, a removed person, and a root held without its project.

use super::*;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_sync_contracts::{Capabilities, ServerMode};

const NOW: i64 = 1_800_000_000_000;

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

/// A shared space `tag` in `state` under personal space 1, bound to `root` of `kind`.
async fn shared_root(pool: &SqlitePool, tag: u8, state: &str, kind: &str, root: &str, bound: bool) {
    for (id, space_kind, parent, space_state) in [
        (space(1), "personal", None, "active"),
        (space(tag), "shared", Some(space(1)), state),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces
                (space_id, vault_id, kind, parent_space_id, membership, state, created_at_ms)
             VALUES (?, ?, ?, ?, 'explicit', ?, 0)",
        )
        .bind(id.as_bytes().as_slice())
        .bind(format!("vault-{}", id.as_bytes()[0]))
        .bind(space_kind)
        .bind(parent.map(|parent: SpaceId| parent.as_bytes().to_vec()))
        .bind(space_state)
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(kind)
    .bind(root)
    .bind(space(tag).as_bytes().as_slice())
    .bind(if bound { "active" } else { "pending" })
    .bind(bound.then_some(1_i64))
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_person(
    pool: &SqlitePool,
    tag: u8,
    key: &PersonPublicKey,
    owner: bool,
    capabilities: Option<Capabilities>,
    removed: bool,
) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, admitted_revision,
             removed_revision)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(space(tag).as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(owner))
    .bind(capabilities.map(|mask| i64::from(mask.bits())))
    .bind(if owner { 0_i64 } else { 1 })
    .bind(removed.then_some(2_i64))
    .execute(pool)
    .await
    .unwrap();
}

async fn read(pool: &SqlitePool, own: &PersonPublicKey) -> serde_json::Value {
    serde_json::to_value(shared_scopes(pool, own, NOW).await.unwrap()).unwrap()
}

#[tokio::test]
async fn a_vault_without_shared_roots_lists_nothing() {
    let pool = migrated_memory_pool().await;
    assert_eq!(read(&pool, &person(1)).await, serde_json::json!([]));
}

#[tokio::test]
async fn an_owned_root_counts_the_other_active_people_and_names_its_title() {
    let pool = migrated_memory_pool().await;
    sqlx::query("INSERT INTO projects (id, name) VALUES ('p1', 'Garden')")
        .execute(&pool)
        .await
        .unwrap();
    shared_root(&pool, 2, "active", "project", "p1", true).await;
    let (alice, bob, carol) = (person(1), person(2), person(3));
    insert_person(&pool, 2, &alice, true, None, false).await;
    insert_person(&pool, 2, &bob, false, Some(Capabilities::EDIT_TASKS), false).await;
    insert_person(&pool, 2, &carol, false, Some(Capabilities::COMMENT), true).await;

    let view = read(&pool, &alice).await;
    assert_eq!(view.as_array().unwrap().len(), 1, "{view}");
    let root = &view[0];
    assert_eq!(root["kind"], "project");
    assert_eq!(root["rootKey"], "p1");
    assert_eq!(root["sharing"], "shared");
    assert_eq!(root["isOwner"], true);
    assert_eq!(root["ownStatus"], "active");
    assert_eq!(root["otherPeople"], 1, "a removed person is not counted");
    assert_eq!(root["title"], "Garden");
    assert_eq!(root["heldWithoutParent"], false);
    assert!(
        root["ownCapabilities"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("manage_space")),
        "{root}"
    );
}

#[tokio::test]
async fn a_joined_root_reads_as_not_owned_with_the_granted_capabilities() {
    let pool = migrated_memory_pool().await;
    shared_root(&pool, 2, "active", "chat_channel", "c1", true).await;
    let (alice, bob) = (person(1), person(2));
    insert_person(&pool, 2, &alice, true, None, false).await;
    insert_person(&pool, 2, &bob, false, Some(Capabilities::COMMENT), false).await;
    sqlx::query(
        "INSERT INTO collaboration_shells (root_id, root_kind, context_kind, context_title)
         VALUES ('c1', 'chat_channel', 'project', 'Garden')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let root = &read(&pool, &bob).await[0];
    assert_eq!(root["isOwner"], false);
    assert_eq!(root["ownStatus"], "active");
    assert_eq!(root["ownCapabilities"], serde_json::json!(["comment"]));
    assert_eq!(root["otherPeople"], 1);
    assert_eq!(root["heldWithoutParent"], true);
    assert_eq!(root["contextTitle"], "Garden");
    assert_eq!(
        root["title"],
        serde_json::Value::Null,
        "the channel row is not held"
    );
}

#[tokio::test]
async fn a_removed_person_keeps_the_root_listed_with_no_capabilities() {
    let pool = migrated_memory_pool().await;
    shared_root(&pool, 2, "active", "notes_page", "n1", true).await;
    let (alice, bob) = (person(1), person(2));
    insert_person(&pool, 2, &alice, true, None, false).await;
    insert_person(&pool, 2, &bob, false, Some(Capabilities::EDIT_NOTES), true).await;

    let root = &read(&pool, &bob).await[0];
    assert_eq!(root["ownStatus"], "removed");
    assert_eq!(root["ownCapabilities"], serde_json::json!([]));
    assert_eq!(root["isOwner"], false);
}

#[tokio::test]
async fn a_pending_root_lists_no_standing_and_a_closed_space_is_left_out() {
    let pool = migrated_memory_pool().await;
    shared_root(&pool, 2, "active", "project", "p1", false).await;
    shared_root(&pool, 3, "closed", "project", "p2", true).await;
    insert_person(&pool, 3, &person(1), true, None, false).await;

    let view = read(&pool, &person(1)).await;
    assert_eq!(view.as_array().unwrap().len(), 1, "{view}");
    assert_eq!(view[0]["rootKey"], "p1");
    assert_eq!(view[0]["sharing"], "pending");
    assert_eq!(view[0]["ownStatus"], serde_json::Value::Null);
    assert_eq!(view[0]["isOwner"], false);
    assert_eq!(view[0]["otherPeople"], 0);
}

#[tokio::test]
async fn a_person_the_space_does_not_record_reads_as_without_standing() {
    let pool = migrated_memory_pool().await;
    shared_root(&pool, 2, "active", "project", "p1", true).await;
    insert_person(&pool, 2, &person(1), true, None, false).await;

    let root = &read(&pool, &person(9)).await[0];
    assert_eq!(root["ownStatus"], serde_json::Value::Null);
    assert_eq!(root["otherPeople"], 1);
}

#[tokio::test]
async fn a_vault_without_a_server_delivers_no_share() {
    let pool = migrated_memory_pool().await;
    shared_root(&pool, 2, "active", "project", "p1", true).await;
    assert_eq!(delivered_scopes(&pool, "vault-1").await.unwrap(), []);
}

#[test]
fn a_share_is_delivered_by_the_server_whose_certificate_it_names() {
    let server = |endpoint: &str, tag: u8| Server {
        mode: ServerMode::Relay,
        endpoints: vec![endpoint.to_string()],
        certificate_fingerprint: [tag; 32],
        companion: None,
    };
    let own = server("home.example:43824", 1);
    assert!(delivers_through(Some(&own), &own));
    assert!(
        delivers_through(Some(&server("old.example:43824", 1)), &own),
        "an earlier address of the same server"
    );
    assert!(!delivers_through(
        Some(&server("home.example:43824", 2)),
        &own
    ));
    assert!(!delivers_through(None, &own));
}
