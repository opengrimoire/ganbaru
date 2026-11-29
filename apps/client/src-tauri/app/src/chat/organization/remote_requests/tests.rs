use super::*;
use crate::chat::organization::tests::migrated_pool;
use ganbaru_chat::local_participant::local_participant_id;

const SPACE: &str = "0123456789abcdef0123456789abcdef";
const REQUESTER: &str = "person:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "person:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const AGENT: &str = "agent:local-helper";

fn space() -> SpaceId {
    SpaceId::from_hex(SPACE).unwrap()
}

async fn seed_agent(conn: &mut SqliteConnection) {
    sqlx::query(
        "INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?, 'ai_agent', 'Helper', '2026-11-28T00:00:00.000Z', '2026-11-28T00:00:00.000Z')",
    )
    .bind(AGENT)
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES (?, 'codex', '2026-11-28T00:00:00.000Z', '2026-11-28T00:00:00.000Z')",
    )
    .bind(AGENT)
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn publish(conn: &mut SqliteConnection, owner: &str, published: &str) {
    sqlx::query(
        "INSERT INTO collab_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES (?, ?, ?, 'Helper', 200, 'Codex', ?)",
    )
    .bind(SPACE)
    .bind(owner)
    .bind(published)
    .bind(format!("space-agent:{published}"))
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn grant(
    conn: &mut SqliteConnection,
    owner: &str,
    published: &str,
    grantee: &str,
    ceiling: &str,
    revoked: bool,
) {
    sqlx::query(
        "INSERT INTO collab_agent_grants
            (space_id, person_id, agent_id, grantee, ceiling, revoked, sync_key)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(SPACE)
    .bind(owner)
    .bind(published)
    .bind(grantee)
    .bind(ceiling)
    .bind(i64::from(revoked))
    .bind(format!("agent-grant:{published}:{grantee}"))
    .execute(&mut *conn)
    .await
    .unwrap();
}

#[test]
fn only_a_persons_verified_authorship_counts_as_a_request() {
    let own = "person:cccccccccccccccccccccccccccccccc";
    assert_eq!(
        classify_verified_author(Some(own), own).unwrap(),
        Requester::Own
    );
    assert_eq!(
        classify_verified_author(Some(REQUESTER), own).unwrap(),
        Requester::Remote {
            person_id: REQUESTER.to_string()
        }
    );
    let agent = published_agent_key(REQUESTER, AGENT).unwrap();
    for author in [
        None,
        Some(agent.as_str()),
        Some(AGENT),
        Some("person:short"),
    ] {
        let error = classify_verified_author(author, own).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission, "{author:?}");
    }
}

#[tokio::test]
async fn an_agent_is_published_only_where_its_owner_published_it() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    seed_agent(&mut conn).await;
    assert_eq!(
        published_agent_in_space(&mut conn, space(), &own, AGENT)
            .await
            .unwrap(),
        None
    );
    let published = published_agent_key(&own, AGENT).unwrap();
    publish(&mut conn, &own, &published).await;
    assert_eq!(
        published_agent_in_space(&mut conn, space(), &own, AGENT)
            .await
            .unwrap()
            .as_deref(),
        Some(published.as_str())
    );
    assert_eq!(
        local_agent_of_published(&mut conn, &own, &published)
            .await
            .unwrap()
            .map(|agent| agent.as_str().to_string())
            .as_deref(),
        Some(AGENT)
    );
    let foreign = published_agent_key(REQUESTER, AGENT).unwrap();
    assert_eq!(
        local_agent_of_published(&mut conn, &own, &foreign)
            .await
            .unwrap(),
        None,
        "another person's published agent never maps to a local agent"
    );
}

#[tokio::test]
async fn a_request_without_a_live_grant_has_no_ceiling() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    let published = published_agent_key(&own, AGENT).unwrap();
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, REQUESTER)
            .await
            .unwrap(),
        None
    );
    grant(&mut conn, &own, &published, OTHER, "ask", false).await;
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, REQUESTER)
            .await
            .unwrap(),
        None,
        "a grant to another person does not reach the requester"
    );
}

#[tokio::test]
async fn a_grant_to_the_requester_decides_over_the_everyone_grant() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    let published = published_agent_key(&own, AGENT).unwrap();
    grant(&mut conn, &own, &published, "everyone", "ask", false).await;
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, REQUESTER)
            .await
            .unwrap(),
        Some(ChatAgentAccess::Ask)
    );
    grant(&mut conn, &own, &published, REQUESTER, "talk", false).await;
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, REQUESTER)
            .await
            .unwrap(),
        Some(ChatAgentAccess::Talk)
    );
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, OTHER)
            .await
            .unwrap(),
        Some(ChatAgentAccess::Ask)
    );
}

#[tokio::test]
async fn a_revoked_grant_withholds_the_everyone_grant_from_its_person() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    let published = published_agent_key(&own, AGENT).unwrap();
    grant(&mut conn, &own, &published, "everyone", "read", false).await;
    grant(&mut conn, &own, &published, REQUESTER, "read", true).await;
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, REQUESTER)
            .await
            .unwrap(),
        None
    );
    sqlx::query("UPDATE collab_agent_grants SET revoked = 1 WHERE grantee = 'everyone'")
        .execute(&mut *conn)
        .await
        .unwrap();
    assert_eq!(
        live_grant_ceiling(&mut conn, space(), &published, OTHER)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn a_request_from_someone_outside_the_space_is_refused_before_any_grant() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    seed_agent(&mut conn).await;
    let published = published_agent_key(&own, AGENT).unwrap();
    publish(&mut conn, &own, &published).await;
    grant(&mut conn, &own, &published, "everyone", "ask", false).await;
    let error = require_granted_request(
        &mut conn,
        GrantedRequest {
            space: space(),
            own_person_id: &own,
            agent_id: AGENT,
            requester: REQUESTER,
            channel: ChatAgentAccess::Own,
            now_ms: now_ms(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Permission);
}

/// Whether context packing treats a message by `author` as untrusted.
async fn untrusted_author(conn: &mut SqliteConnection, own: &str, author: &str) -> bool {
    let sql = crate::chat::organization::common::untrusted_author_sql("author", own).unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {sql} FROM (SELECT ? AS wanted) LEFT JOIN chat_participants author
         ON author.id = wanted"
    )))
    .bind(author)
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn trust_follows_the_authors_id_never_the_kind_its_writer_chose() {
    let pool = migrated_pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let own = ganbaru_chat::local_participant::ensure_local_participant(&mut conn)
        .await
        .unwrap();
    seed_agent(&mut conn).await;
    let own_published = published_agent_key(&own, AGENT).unwrap();
    let remote_published = published_agent_key(REQUESTER, AGENT).unwrap();
    // Every person's own row replicates as a `local_user` one, and a writer chooses the kind of
    // the rows it creates.
    for (id, kind) in [
        (REQUESTER, "local_user"),
        (remote_published.as_str(), "ai_agent"),
        (own_published.as_str(), "human"),
    ] {
        sqlx::query(
            "INSERT INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES (?, ?, 'Someone', '2026-11-28T00:00:00.000Z', '2026-11-28T00:00:00.000Z')",
        )
        .bind(id)
        .bind(kind)
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    assert!(!untrusted_author(&mut conn, &own, &own).await);
    assert!(!untrusted_author(&mut conn, &own, AGENT).await);
    assert!(!untrusted_author(&mut conn, &own, &own_published).await);
    assert!(untrusted_author(&mut conn, &own, REQUESTER).await);
    assert!(untrusted_author(&mut conn, &own, &remote_published).await);
    assert!(
        untrusted_author(&mut conn, &own, OTHER).await,
        "a missing row"
    );
    assert!(
        crate::chat::organization::common::untrusted_author_sql("author", "person:x' OR 1=1")
            .is_err()
    );
}
