//! Chat command guards against a migrated vault database: personal conversations pass, a shared
//! conversation needs the capability of this device's person, a space still being bound or a
//! device the space does not name refuses, and a shared space never names a local agent.

use super::*;
use crate::contacts::tests::migrated_memory_pool;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::chat_agents::published_agent_key;

const OWNER_DEVICE: &str = "owner.desktop";
const COMMENTER_DEVICE: &str = "commenter.desktop";
const PROJECT: &str = "p1";
const CONVERSATION: &str = "conversation-1";

fn person(seed: u8) -> ganbaru_contacts::PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

async fn insert_space(pool: &SqlitePool, id: SpaceId, parent: Option<SpaceId>) {
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, ?, ?, ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
    )
    .bind(id.as_bytes().as_slice())
    .bind(format!("vault-{}", id.as_bytes()[0]))
    .bind(if parent.is_some() {
        "shared"
    } else {
        "personal"
    })
    .bind(parent.map(|parent| parent.as_bytes().to_vec()))
    .execute(pool)
    .await
    .unwrap();
}

async fn bind_project(pool: &SqlitePool, id: SpaceId, state: &str) {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, ?, CASE WHEN ? = 'active' THEN 1 END)",
    )
    .bind(PROJECT)
    .bind(id.as_bytes().as_slice())
    .bind(state)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_person(pool: &SqlitePool, id: SpaceId, seed: u8, owner: bool, bits: Option<u32>) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
             admitted_revision, removed_revision)
         VALUES (?, ?, ?, ?, NULL, 0, NULL)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(person(seed).as_bytes().as_slice())
    .bind(i64::from(owner))
    .bind(bits.map(i64::from))
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_device(pool: &SqlitePool, id: SpaceId, device_id: &str, seed: u8) {
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
             person_key)
         VALUES (?, ?, ?, ?, 'desktop', 'member', 0, ?)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(device_id)
    .bind([seed; 32].as_slice())
    .bind([seed; 32].as_slice())
    .bind(person(seed).as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
}

/// A shared space holding project `p1`, owned by person 1 on [`OWNER_DEVICE`], with person 2 on
/// [`COMMENTER_DEVICE`] granted `comment` only.
async fn shared_project(pool: &SqlitePool, state: &str) -> SpaceId {
    insert_space(pool, space(1), None).await;
    insert_space(pool, space(2), Some(space(1))).await;
    bind_project(pool, space(2), state).await;
    insert_person(pool, space(2), 1, true, None).await;
    sqlx::query("INSERT INTO sync_space_owners (space_id, revision, person_key) VALUES (?, 0, ?)")
        .bind(space(2).as_bytes().as_slice())
        .bind(person(1).as_bytes().as_slice())
        .execute(pool)
        .await
        .unwrap();
    insert_device(pool, space(2), OWNER_DEVICE, 1).await;
    insert_person(
        pool,
        space(2),
        2,
        false,
        Some(ganbaru_sync_contracts::Capabilities::COMMENT.bits()),
    )
    .await;
    insert_device(pool, space(2), COMMENTER_DEVICE, 2).await;
    // The judge reads the access history the selected chain derives, at its latest revision.
    sqlx::query(
        "INSERT INTO sync_person_access (space_id, person_key, revision, capabilities, member)
         VALUES (?, ?, 1, ?, 1)",
    )
    .bind(space(2).as_bytes().as_slice())
    .bind(person(2).as_bytes().as_slice())
    .bind(i64::from(
        ganbaru_sync_contracts::Capabilities::COMMENT.bits(),
    ))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_auth_selected
            (space_id, revision, epoch, entry_hash, proposal_hash, envelope_hash)
         VALUES (?, 1, 0, zeroblob(32), zeroblob(32), zeroblob(32))",
    )
    .bind(space(2).as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    space(2)
}

async fn conversation(
    pool: &SqlitePool,
    device_id: &str,
    capability: Capability,
) -> ChatResult<ConversationHome> {
    require_conversation_capability(pool, device_id, CONVERSATION, PROJECT, capability).await
}

fn mention(participant_id: &str, kind: &str) -> ChatMessageReference {
    serde_json::from_value(serde_json::json!({
        "kind": "participant",
        "metadata": {
            "referenceId": "reference-1",
            "labelSnapshot": "Someone",
            "startOffset": 0,
            "endOffset": 8,
            "plainTextProjection": "@Someone",
        },
        "participantId": participant_id,
        "participantKind": kind,
    }))
    .unwrap()
}

fn participant(value: &str) -> ChatParticipantId {
    ChatParticipantId::new(value).unwrap()
}

#[tokio::test]
async fn a_conversation_outside_any_shared_space_is_personal() {
    let pool = migrated_memory_pool().await;
    let home = conversation(&pool, "any.desktop", Capability::ManageChannels)
        .await
        .unwrap();
    assert_eq!(home, ConversationHome::Personal);
    let home = require_project_capability(&pool, "any.desktop", PROJECT, Capability::Comment)
        .await
        .unwrap();
    assert_eq!(home, ConversationHome::Personal);
}

#[tokio::test]
async fn a_shared_conversation_needs_the_capability_of_this_devices_person() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, "active").await;
    for capability in [Capability::Comment, Capability::ManageChannels] {
        assert_eq!(
            conversation(&pool, OWNER_DEVICE, capability).await.unwrap(),
            ConversationHome::Shared(shared),
        );
    }
    assert_eq!(
        conversation(&pool, COMMENTER_DEVICE, Capability::Comment)
            .await
            .unwrap(),
        ConversationHome::Shared(shared),
    );
    let refused = conversation(&pool, COMMENTER_DEVICE, Capability::ManageChannels)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::Permission);
    let refused =
        require_project_capability(&pool, COMMENTER_DEVICE, PROJECT, Capability::ManageChannels)
            .await
            .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::Permission);
}

#[tokio::test]
async fn a_device_the_space_does_not_name_holds_nothing() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    let refused = conversation(&pool, "stranger.desktop", Capability::Comment)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::Permission);
    assert!(!refused.recoverable);
}

#[tokio::test]
async fn a_space_still_being_bound_refuses_until_it_is_active() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "pending").await;
    let refused = conversation(&pool, OWNER_DEVICE, Capability::Comment)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::Permission);
    assert!(refused.recoverable);
}

#[tokio::test]
async fn an_unknown_channel_is_not_found() {
    let pool = migrated_memory_pool().await;
    let refused = require_channel_capability(&pool, OWNER_DEVICE, "missing", Capability::Comment)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::NotFound);
}

#[test]
fn a_shared_space_names_people_and_published_agents_but_never_a_local_agent() {
    let shared = ConversationHome::Shared(space(2));
    let person_id = person(1).contact_id();
    let published = published_agent_key(&person_id, "agent:0123456789abcdef0123456789abcdef")
        .expect("a person publishes an agent");
    let local = "agent:0123456789abcdef0123456789abcdef";
    let built_in = "agent:codex";

    for allowed in [&person_id, &published] {
        require_shareable_references(shared, &[mention(allowed, "human")]).unwrap();
        require_shareable_member(shared, &participant(allowed)).unwrap();
    }
    for refused in [local, built_in] {
        let error =
            require_shareable_references(shared, &[mention(refused, "ai_agent")]).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
        let error = require_shareable_member(shared, &participant(refused)).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }
    let truncated = format!("{}0", &published[..published.len() - 2]);
    assert!(require_shareable_member(shared, &participant(&truncated)).is_err());

    for any in [local, built_in] {
        require_shareable_references(ConversationHome::Personal, &[mention(any, "ai_agent")])
            .unwrap();
        require_shareable_member(ConversationHome::Personal, &participant(any)).unwrap();
    }
}
