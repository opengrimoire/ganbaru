//! Publishing agents and writing grants against a migrated vault database.

use super::*;
use crate::contacts::tests::migrated_memory_pool;
use ganbaru_contacts::PersonKeyPair;

const NOW: i64 = 1_800_000_000_000;
const AGENT: &str = "agent:local-helper";

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space() -> SpaceId {
    SpaceId::from_slice(&[2; 16]).unwrap()
}

/// A shared space owned by person 1, with person 2 an active member and person 3 removed.
async fn shared_space(pool: &SqlitePool) {
    for (id, kind, parent) in [
        (SpaceId::from_slice(&[1; 16]).unwrap(), "personal", None),
        (space(), "shared", Some([1u8; 16].to_vec())),
    ] {
        sqlx::query(
            "INSERT INTO sync_spaces
                (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
                 anchor_device_id, local_device_id)
             VALUES (?, 'vault', ?, ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
        )
        .bind(id.as_bytes().as_slice())
        .bind(kind)
        .bind(parent)
        .execute(pool)
        .await
        .unwrap();
    }
    for (seed, owner, removed) in [(1, 1, None), (2, 0, None), (3, 0, Some(2))] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, admitted_revision,
                 removed_revision)
             VALUES (?, ?, ?, ?, 1, ?)",
        )
        .bind(space().as_bytes().as_slice())
        .bind(person(seed).as_bytes().as_slice())
        .bind(owner)
        .bind((owner == 0).then(|| i64::from(ganbaru_sync_contracts::Capabilities::COMMENT.bits())))
        .bind(removed)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn local_agent(pool: &SqlitePool, id: &str) {
    sqlx::query(
        "INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?, 'ai_agent', 'Helper', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES (?, 'codex', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

fn publish(agent: &str, name: &str) -> PublishAgentRequest {
    PublishAgentRequest {
        space_id: space().to_hex(),
        agent_id: agent.to_string(),
        name: name.to_string(),
        hue: 200,
        provider_label: "Codex".to_string(),
    }
}

fn grant(grantee: &str, ceiling: &str) -> SetAgentGrantRequest {
    SetAgentGrantRequest {
        space_id: space().to_hex(),
        agent_id: AGENT.to_string(),
        grantee: grantee.to_string(),
        ceiling: ceiling.to_string(),
    }
}

fn kind(error: CollaborationError) -> &'static str {
    match error {
        CollaborationError::InvalidRequest(_) => "invalid",
        CollaborationError::Refused(_) => "refused",
        _ => "other",
    }
}

#[tokio::test]
async fn an_agent_publishes_under_its_owners_id_and_its_name_follows_a_rename() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    let published = publish_agent(&pool, &person(1), &publish(AGENT, "  Helper  "), NOW)
        .await
        .unwrap();
    let expected = published_agent_key(&person(1).contact_id(), AGENT).unwrap();
    assert_eq!(published.published_id, expected);
    assert_eq!(published.name, "Helper");
    publish_agent(&pool, &person(1), &publish(AGENT, "Builder"), NOW)
        .await
        .unwrap();
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT agent_id, name, sync_key FROM collab_space_agents")
            .fetch_all(&pool)
            .await
            .unwrap();
    let key = derived_key(
        AGENT_KEY_PREFIX,
        &[&space().to_hex(), &person(1).contact_id(), &expected],
    )
    .unwrap();
    assert_eq!(
        rows,
        vec![(expected, "Builder".to_string(), key.as_str().to_string())]
    );
}

#[tokio::test]
async fn publishing_is_refused_for_strangers_unknown_agents_bad_labels_and_past_the_cap() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    for seed in [3, 9] {
        let error = publish_agent(&pool, &person(seed), &publish(AGENT, "Helper"), NOW)
            .await
            .unwrap_err();
        assert_eq!(
            kind(error),
            "refused",
            "person {seed} is not an active member"
        );
    }
    let error = publish_agent(&pool, &person(1), &publish("agent:absent", "Helper"), NOW)
        .await
        .unwrap_err();
    assert_eq!(kind(error), "refused");
    for name in ["   ", &"x".repeat(41)] {
        let error = publish_agent(&pool, &person(1), &publish(AGENT, name), NOW)
            .await
            .unwrap_err();
        assert_eq!(kind(error), "invalid");
    }
    let mut hue = publish(AGENT, "Helper");
    hue.hue = 360;
    assert_eq!(
        kind(
            publish_agent(&pool, &person(1), &hue, NOW)
                .await
                .unwrap_err()
        ),
        "invalid"
    );
    for index in 0..MAX_PUBLISHED_AGENTS_PER_PERSON {
        let id = format!("agent:cap-{index}");
        local_agent(&pool, &id).await;
        publish_agent(&pool, &person(1), &publish(&id, "Helper"), NOW)
            .await
            .unwrap();
    }
    let error = publish_agent(&pool, &person(1), &publish(AGENT, "Helper"), NOW)
        .await
        .unwrap_err();
    assert_eq!(kind(error), "refused", "a ninth agent is past the cap");
}

#[tokio::test]
async fn a_grant_names_a_member_or_everyone_and_a_revoke_keeps_the_row() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    let owner = person(1);
    assert_eq!(
        kind(
            set_agent_grant(&pool, &owner, &grant(GRANTEE_EVERYONE, "talk"), NOW)
                .await
                .unwrap_err()
        ),
        "refused",
        "an unpublished agent takes no grant"
    );
    publish_agent(&pool, &owner, &publish(AGENT, "Helper"), NOW)
        .await
        .unwrap();
    let member = person(2).to_text();
    set_agent_grant(&pool, &owner, &grant(&member, "read"), NOW)
        .await
        .unwrap();
    set_agent_grant(&pool, &owner, &grant(GRANTEE_EVERYONE, "talk"), NOW)
        .await
        .unwrap();
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].grants,
        vec![
            AgentGrantView {
                grantee: GRANTEE_EVERYONE.to_string(),
                ceiling: "talk".to_string(),
            },
            AgentGrantView {
                grantee: person(2).contact_id(),
                ceiling: "read".to_string(),
            },
        ]
    );
    revoke_agent_grant(
        &pool,
        &owner,
        &RevokeAgentGrantRequest {
            space_id: space().to_hex(),
            agent_id: AGENT.to_string(),
            grantee: member.clone(),
        },
        NOW,
    )
    .await
    .unwrap();
    let revoked: i64 =
        sqlx::query_scalar("SELECT revoked FROM collab_agent_grants WHERE grantee = ?")
            .bind(person(2).contact_id())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        revoked, 1,
        "the revoked row stays so it outranks a concurrent grant"
    );
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    assert_eq!(listed[0].grants.len(), 1);
    set_agent_grant(&pool, &owner, &grant(&member, "ask"), NOW)
        .await
        .unwrap();
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    assert_eq!(
        listed[0].grants.len(),
        2,
        "a later grant lifts the revocation"
    );
}

#[tokio::test]
async fn grants_of_own_to_the_owner_or_to_non_members_are_refused() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    let owner = person(1);
    publish_agent(&pool, &owner, &publish(AGENT, "Helper"), NOW)
        .await
        .unwrap();
    let cases = [
        (grant(GRANTEE_EVERYONE, "own"), "invalid"),
        (grant("Everyone", "talk"), "invalid"),
        (grant(&owner.to_text(), "talk"), "invalid"),
        (grant(&person(3).to_text(), "talk"), "refused"),
        (grant(&person(9).to_text(), "talk"), "refused"),
    ];
    for (request, expected) in cases {
        let error = set_agent_grant(&pool, &owner, &request, NOW)
            .await
            .unwrap_err();
        assert_eq!(
            kind(error),
            expected,
            "{} {}",
            request.grantee,
            request.ceiling
        );
    }
    // Another member cannot grant work from the owner's agent: its published id names the
    // owner, so the agent is not published by them.
    local_agent(&pool, "agent:other").await;
    let mut foreign = grant(GRANTEE_EVERYONE, "talk");
    foreign.agent_id = AGENT.to_string();
    assert_eq!(
        kind(
            set_agent_grant(&pool, &person(2), &foreign, NOW)
                .await
                .unwrap_err()
        ),
        "refused"
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM collab_agent_grants")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}
