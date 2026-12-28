//! Project rosters against a migrated vault database: which agents a person may add in a
//! personal and a shared project, who may remove them, and what removal takes with it.

use super::*;
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_db::test_support::migrated_memory_pool;

const PRIVATE: &str = "roster-private";
const SHARED: &str = "roster-shared";
const AT: &str = "2027-01-01T00:00:00.000Z";

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn local_agent_id(seed: u8) -> String {
    format!("agent:{}", format!("{seed:02x}").repeat(16))
}

fn published_agent_id(owner: u8, seed: u8) -> String {
    published_agent_key(&person(owner).contact_id(), &local_agent_id(seed)).unwrap()
}

fn space() -> SpaceId {
    SpaceId::from_slice(&[2; 16]).unwrap()
}

async fn run(pool: &SqlitePool, sql: String) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap();
}

/// Acts as person `who`; the tests switch people on one database, which the vault itself never
/// allows, so the immutability trigger is dropped here.
async fn insert_identity(pool: &SqlitePool, who: u8) {
    sqlx::query("DROP TRIGGER IF EXISTS contacts_local_identity_immutable_delete")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM contacts_local_identity")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, ?)",
    )
    .bind(person(who).to_text())
    .bind(AT)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_local_agent(pool: &SqlitePool, seed: u8, name: &str, archived: bool) {
    let id = local_agent_id(seed);
    let archived = if archived {
        format!("'{AT}'")
    } else {
        "NULL".into()
    };
    run(
        pool,
        format!(
            "INSERT INTO chat_participants
               (id, participant_kind, display_name, archived_at, created_at, updated_at)
             VALUES ('{id}', 'ai_agent', '{name}', {archived}, '{AT}', '{AT}');
             INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
             VALUES ('{id}', 'codex', '{AT}', '{AT}');"
        ),
    )
    .await;
}

async fn insert_project(pool: &SqlitePool, id: &str) {
    run(
        pool,
        format!(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('{id}', '{id}', '{AT}', '{AT}');
             INSERT INTO chat_conversations
               (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('{id}-conversation', '{id}', 'channel', '{AT}', '{AT}', '{AT}');
             INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
             VALUES ('{id}-channel', '{id}', '{id}-conversation', 'general', '{AT}', '{AT}');"
        ),
    )
    .await;
}

async fn join_channel(pool: &SqlitePool, project: &str, agent_id: &str) {
    run(
        pool,
        format!(
            "INSERT INTO chat_conversation_memberships
               (conversation_id, participant_id, sync_key, created_at, updated_at)
             VALUES ('{project}-conversation', '{agent_id}', '{project}-{agent_id}', '{AT}', '{AT}');"
        ),
    )
    .await;
}

/// A shared project where person 1 may view, person 3 may edit tasks, and person 4 may also
/// manage the space, with persons 3 and 4 each publishing one agent into it.
async fn shared_project(pool: &SqlitePool) {
    insert_project(pool, SHARED).await;
    let personal = [0xee_u8; 16];
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, membership, created_at_ms, anchor_device_id, local_device_id)
         VALUES (?, 'vault', 'personal', 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
    )
    .bind(personal.as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, 'vault', 'shared', ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
    )
    .bind(space().as_bytes().as_slice())
    .bind(personal.as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, 'active', 1)",
    )
    .bind(SHARED)
    .bind(space().as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    let edit = Capabilities::COMMENT.union(Capabilities::EDIT_TASKS);
    for (who, bits) in [
        (1, 0),
        (3, edit.bits()),
        (4, edit.union(Capabilities::MANAGE_SPACE).bits()),
    ] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
                 admitted_revision, removed_revision)
             VALUES (?, ?, 0, ?, NULL, 1, NULL)",
        )
        .bind(space().as_bytes().as_slice())
        .bind(person(who).as_bytes().as_slice())
        .bind(i64::from(bits))
        .execute(pool)
        .await
        .unwrap();
    }
    for (owner, seed, name) in [(3, 1, "Builder"), (4, 2, "Reviewer")] {
        sqlx::query(
            "INSERT INTO collaboration_space_agents
               (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
             VALUES (?, ?, ?, ?, 120, 'Codex', ?)",
        )
        .bind(space().to_hex())
        .bind(person(owner).contact_id())
        .bind(published_agent_id(owner, seed))
        .bind(name)
        .bind(format!("space-agent:{owner}:{seed}"))
        .execute(pool)
        .await
        .unwrap();
    }
}

fn ids(agents: &[ProjectRosterAgent]) -> Vec<String> {
    agents
        .iter()
        .map(|agent| agent.participant_id.clone())
        .collect()
}

#[tokio::test]
async fn a_personal_project_adds_only_this_persons_agents_that_are_not_archived() {
    let pool = migrated_memory_pool().await;
    insert_project(&pool, PRIVATE).await;
    insert_local_agent(&pool, 1, "Builder", false).await;
    insert_local_agent(&pool, 2, "Retired", true).await;

    add(&pool, PRIVATE, &local_agent_id(1)).await.unwrap();
    for refused in [
        local_agent_id(2),
        local_agent_id(9),
        published_agent_id(4, 2),
    ] {
        assert_eq!(
            add(&pool, PRIVATE, &refused).await,
            Err(NOT_OWN_AGENT.to_string()),
            "{refused}"
        );
    }
    let listed = roster(&pool, PRIVATE).await.unwrap();
    assert_eq!(ids(&listed), vec![local_agent_id(1)]);
    assert_eq!(listed[0].name.as_deref(), Some("Builder"));
    assert_eq!(listed[0].local_agent_id, Some(local_agent_id(1)));
    assert!(listed[0].available && listed[0].removable);

    sqlx::query("UPDATE chat_participants SET archived_at = ? WHERE id = ?")
        .bind(AT)
        .bind(local_agent_id(1))
        .execute(&pool)
        .await
        .unwrap();
    let listed = roster(&pool, PRIVATE).await.unwrap();
    assert!(
        !listed[0].available,
        "an archived agent stays listed, unavailable"
    );
}

#[tokio::test]
async fn removing_an_agent_takes_it_out_of_the_projects_channels_only() {
    let pool = migrated_memory_pool().await;
    insert_project(&pool, PRIVATE).await;
    insert_project(&pool, "roster-other").await;
    insert_local_agent(&pool, 1, "Builder", false).await;
    add(&pool, PRIVATE, &local_agent_id(1)).await.unwrap();
    join_channel(&pool, PRIVATE, &local_agent_id(1)).await;
    join_channel(&pool, "roster-other", &local_agent_id(1)).await;

    let mut connection = pool.acquire().await.unwrap();
    assert_eq!(
        channels_with_agent(&mut connection, PRIVATE, &local_agent_id(1))
            .await
            .unwrap(),
        1
    );
    drop(connection);
    assert_eq!(remove(&pool, PRIVATE, &local_agent_id(1)).await, Ok(1));
    assert!(roster(&pool, PRIVATE).await.unwrap().is_empty());
    let present: Vec<String> = sqlx::query_scalar(
        "SELECT conversation_id FROM chat_conversation_memberships
         WHERE participant_id = ? AND removed_at IS NULL",
    )
    .bind(local_agent_id(1))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(present, vec!["roster-other-conversation".to_string()]);
    assert!(remove(&pool, PRIVATE, &local_agent_id(1)).await.is_err());
}

#[tokio::test]
async fn a_shared_project_adds_the_agents_a_member_who_edits_published() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool).await;
    insert_local_agent(&pool, 1, "Builder", false).await;

    insert_identity(&pool, 1).await;
    assert_eq!(
        add(&pool, SHARED, &published_agent_id(1, 1)).await,
        Err(guard::NOT_PERMITTED.to_string())
    );
    insert_identity(&pool, 3).await;
    assert_eq!(
        add(&pool, SHARED, &local_agent_id(1)).await,
        Ok(published_agent_id(3, 1)),
        "an own agent is added under the id it is published under"
    );
    add(&pool, SHARED, &published_agent_id(3, 1)).await.unwrap();
    insert_local_agent(&pool, 5, "Unpublished", false).await;
    for refused in [local_agent_id(5), published_agent_id(4, 2)] {
        assert_eq!(
            add(&pool, SHARED, &refused).await,
            Err(NOT_OWN_AGENT.to_string()),
            "{refused}"
        );
    }
    insert_identity(&pool, 4).await;
    add(&pool, SHARED, &published_agent_id(4, 2)).await.unwrap();

    insert_identity(&pool, 3).await;
    let listed = roster(&pool, SHARED).await.unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|agent| (
                agent.name.clone(),
                agent.owner_person_id.clone(),
                agent.local_agent_id.clone(),
                agent.removable
            ))
            .collect::<Vec<_>>(),
        vec![
            (
                Some("Builder".to_string()),
                Some(person(3).contact_id()),
                Some(local_agent_id(1)),
                true
            ),
            (
                Some("Reviewer".to_string()),
                Some(person(4).contact_id()),
                None,
                false
            ),
        ]
    );
}

#[tokio::test]
async fn only_an_agents_owner_or_a_manager_removes_it_from_a_shared_project() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool).await;
    insert_identity(&pool, 4).await;
    add(&pool, SHARED, &published_agent_id(4, 2)).await.unwrap();
    insert_identity(&pool, 3).await;
    add(&pool, SHARED, &published_agent_id(3, 1)).await.unwrap();

    assert_eq!(
        remove(&pool, SHARED, &published_agent_id(4, 2)).await,
        Err(guard::NOT_PERMITTED.to_string())
    );
    assert_eq!(
        remove(&pool, SHARED, &published_agent_id(3, 1)).await,
        Ok(0)
    );
    add(&pool, SHARED, &published_agent_id(3, 1)).await.unwrap();
    insert_identity(&pool, 4).await;
    assert_eq!(
        remove(&pool, SHARED, &published_agent_id(3, 1)).await,
        Ok(0)
    );
    assert_eq!(
        ids(&roster(&pool, SHARED).await.unwrap()),
        vec![published_agent_id(4, 2)]
    );
}
