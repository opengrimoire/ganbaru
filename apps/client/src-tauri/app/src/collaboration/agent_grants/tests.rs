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

#[tokio::test]
async fn a_replicated_agent_row_past_the_cap_counts_as_unpublished_whatever_its_arrival_order() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    let owner = person(1);
    let owner_id = owner.contact_id();
    let mut agents = Vec::new();
    for index in 0..=MAX_PUBLISHED_AGENTS_PER_PERSON {
        let id = format!("agent:hostile-{index}");
        local_agent(&pool, &id).await;
        let published = published_agent_key(&owner_id, &id).unwrap();
        agents.push((published, id));
    }
    agents.sort();
    let (past_cap, past_cap_local) = agents.last().cloned().unwrap();
    // A client that skips the publish command seals a ninth row, which arrives first here.
    for (index, (published, _)) in agents.iter().enumerate().rev() {
        sqlx::query(
            "INSERT INTO collaboration_space_agents
               (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
             VALUES (?, ?, ?, 'Helper', 10, 'Codex', ?)",
        )
        .bind(space().to_hex())
        .bind(&owner_id)
        .bind(published)
        .bind(format!("hostile-{index}"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    assert_eq!(listed.len(), 8);
    assert!(listed.iter().all(|agent| agent.published_id != past_cap));
    let mut request = grant(GRANTEE_EVERYONE, "talk");
    request.agent_id = past_cap_local;
    let error = set_agent_grant(&pool, &owner, &request, NOW)
        .await
        .unwrap_err();
    assert_eq!(
        kind(error),
        "refused",
        "the row past the cap takes no grant"
    );
    let within: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT agent_id FROM collaboration_space_agents agent WHERE {} ORDER BY agent_id",
        published_agent_within_cap_sql("agent")
    )))
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected: Vec<String> = agents[..8].iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(within, expected);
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
        sqlx::query_as("SELECT agent_id, name, sync_key FROM collaboration_space_agents")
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
        sqlx::query_scalar("SELECT revoked FROM collaboration_agent_grants WHERE grantee = ?")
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
async fn a_grant_revokes_by_the_person_id_it_lists() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    let owner = person(1);
    publish_agent(&pool, &owner, &publish(AGENT, "Helper"), NOW)
        .await
        .unwrap();
    set_agent_grant(&pool, &owner, &grant(&person(2).to_text(), "talk"), NOW)
        .await
        .unwrap();
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    revoke_agent_grant(
        &pool,
        &owner,
        &RevokeAgentGrantRequest {
            space_id: space().to_hex(),
            agent_id: AGENT.to_string(),
            grantee: listed[0].grants[0].grantee.clone(),
        },
        NOW,
    )
    .await
    .unwrap();
    let listed = agent_grants(&pool, &owner, &space().to_hex())
        .await
        .unwrap();
    assert!(
        listed[0].grants.is_empty(),
        "a grant to someone the space no longer lists stays revocable"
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
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM collaboration_agent_grants")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn agent_access_lists_every_listed_person_with_their_standing_and_own_grants() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    local_agent(&pool, AGENT).await;
    publish_agent(&pool, &person(1), &publish(AGENT, "Helper"), NOW)
        .await
        .unwrap();
    sqlx::query("INSERT INTO projects (id, name) VALUES ('p1', 'Garden')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', 'p1', ?, 'active', 1)",
    )
    .bind(space().as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let sources = PeopleSources::default();
    let view = agent_access(&pool, &person(1), space(), &sources, NOW)
        .await
        .unwrap();
    assert!(view.can_manage);
    assert_eq!(view.home, AgentAccessHome::Shared);
    assert_eq!(view.space_title.as_deref(), Some("Garden"));
    assert_eq!(view.published.len(), 1);
    let mut statuses: Vec<(String, &str, bool)> = view
        .members
        .iter()
        .map(|member| (member.person_id.clone(), member.status, member.is_self))
        .collect();
    statuses.sort();
    let mut expected = vec![
        (person(1).contact_id(), "active", true),
        (person(2).contact_id(), "active", false),
        (person(3).contact_id(), "removed", false),
    ];
    expected.sort();
    assert_eq!(statuses, expected);

    let removed = agent_access(&pool, &person(3), space(), &sources, NOW)
        .await
        .unwrap();
    assert!(!removed.can_manage);
    assert!(removed.published.is_empty());
}

#[test]
fn an_agent_published_while_sharing_takes_the_hue_the_interface_draws_its_key_with() {
    assert_eq!(key_hue("agent:local-helper"), 125);
    assert_eq!(key_hue("agent:fedcba9876543210fedcba9876543210"), 149);
    assert_eq!(key_hue("é😀"), 252, "the hue folds UTF-16 code units");
}

/// The local agent id numbered `n`, in the shape a roster accepts.
fn roster_agent(n: u32) -> String {
    format!("agent:{n:032x}")
}

#[tokio::test]
async fn sharing_publishes_the_sharers_roster_agents_up_to_the_cap() {
    let pool = migrated_memory_pool().await;
    shared_space(&pool).await;
    sqlx::query(
        "INSERT INTO projects (id, name, created_at, updated_at)
         VALUES ('p', 'p', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let owner = person(1);
    let total = u32::try_from(MAX_PUBLISHED_AGENTS_PER_PERSON).unwrap() + 2;
    for n in 0..total {
        let id = roster_agent(n);
        local_agent(&pool, &id).await;
        ganbaru_projects::agents::add_project_agent(&pool, "p", &id, None)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE chat_participants SET archived_at = '2026-01-02T00:00:00Z' WHERE id = ?")
        .bind(roster_agent(0))
        .execute(&pool)
        .await
        .unwrap();

    let chosen = roster_agents_to_publish(&pool, &owner, "p").await.unwrap();
    let expected: Vec<String> = (1..=8).map(roster_agent).collect();
    assert_eq!(
        chosen, expected,
        "an archived agent stays out and the cap keeps the oldest on the roster"
    );
    let mut conn = pool.acquire().await.unwrap();
    ganbaru_projects::carry_agents_into_space(&mut conn, "p", &owner.contact_id(), &chosen)
        .await
        .unwrap();
    drop(conn);
    assert!(
        roster_agents_to_publish(&pool, &owner, "p")
            .await
            .unwrap()
            .is_empty(),
        "agents already carried fill the cap"
    );

    for _ in 0..2 {
        let published = publish_founded_project_agents(&pool, &space(), &owner, "p")
            .await
            .unwrap();
        assert_eq!(published, chosen.len());
    }
    let mut rows: Vec<(String, String, i64, String, String)> = sqlx::query_as(
        "SELECT agent_id, name, hue, provider_label, person_id FROM collaboration_space_agents",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    rows.sort();
    let mut expected: Vec<(String, String, i64, String, String)> = chosen
        .iter()
        .map(|local| {
            (
                published_agent_key(&owner.contact_id(), local).unwrap(),
                "Helper".to_string(),
                key_hue(local),
                "Codex CLI".to_string(),
                owner.contact_id(),
            )
        })
        .collect();
    expected.sort();
    assert_eq!(rows, expected, "publishing again changes nothing");
    let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM collaboration_agent_grants")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(grants, 0, "a share publishes with no grants");
}
