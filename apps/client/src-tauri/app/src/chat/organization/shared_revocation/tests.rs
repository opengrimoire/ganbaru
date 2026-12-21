//! Revocation of shared work against a migrated vault database: work another person asked for
//! keeps running only while the owner's publication, the requester's grant, and their membership
//! cover what it holds.

use super::*;
use crate::chat::organization::tests::migrated_pool;
#[cfg(desktop)]
use crate::chat::organization::tests::{test_providers, test_providers_for};
use ganbaru_chat::local_participant::local_participant_id;
#[cfg(desktop)]
use ganbaru_chat_contracts::models::ProviderAccountUse;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_contracts::chat_agents::published_agent_key;
use sqlx::SqlitePool;

const NOW: &str = "2026-11-28T09:00:00.000Z";
const LATER: &str = "2026-11-28T09:05:00.000Z";
const PROJECT: &str = "project-shared";
const CONVERSATION: &str = "conversation-shared";
const AGENT: &str = "agent:local-helper";
const FOLDER: &str = "folder:shared";
const ENVIRONMENT: &str = "environment:shared";
const AUTHORIZATION: &str = "authorization:shared";

fn requester() -> String {
    PersonKeyPair::from_seed(&[2; 32])
        .unwrap()
        .public_key()
        .contact_id()
}

fn space() -> SpaceId {
    SpaceId::from_slice(&[2; 16]).unwrap()
}

/// A shared space holding [`PROJECT`] with the requester an active member, one channel in it,
/// the agent published there by this person, and work of the agent that the requester asked
/// for and that reads [`FOLDER`].
async fn shared_work(pool: &SqlitePool) -> String {
    shared_work_executed_by(pool, None).await
}

/// [`shared_work`] whose assignment names `executor` as its executing device.
async fn shared_work_executed_by(pool: &SqlitePool, executor: Option<&str>) -> String {
    let executor = executor.map_or_else(|| "NULL".to_string(), |device| format!("'{device}'"));
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    drop(conn);
    for (id, kind, parent) in [
        (SpaceId::from_slice(&[1; 16]).unwrap(), "personal", None),
        (space(), "shared", Some([1_u8; 16].to_vec())),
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
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
         VALUES (?, ?, 0, ?, 1)",
    )
    .bind(space().as_bytes().as_slice())
    .bind(
        PersonKeyPair::from_seed(&[2; 32])
            .unwrap()
            .public_key()
            .as_bytes()
            .as_slice(),
    )
    .bind(i64::from(
        ganbaru_sync_contracts::Capabilities::COMMENT.bits(),
    ))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, 'active', 1)",
    )
    .bind(PROJECT)
    .bind(space().as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    let published = published_agent_key(&own, AGENT).unwrap();
    let requester = requester();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO project_groups (id, name, order_key) VALUES ('group-shared', 'Shared', 'a0');
         INSERT INTO projects (id, name) VALUES ('{PROJECT}', 'Shared');
         INSERT INTO collaboration_placements (id, group_id, order_key)
         VALUES ('{PROJECT}', 'group-shared', 'a0');
         INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{CONVERSATION}', '{PROJECT}', 'channel', '{NOW}', '{NOW}', '{NOW}');
         INSERT INTO chat_channels
            (id, project_id, conversation_id, name, topic, agent_access, created_at, updated_at)
         VALUES ('channel:shared', '{PROJECT}', '{CONVERSATION}', 'shared', '', 'own',
                 '{NOW}', '{NOW}');
         INSERT INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES ('{AGENT}', 'ai_agent', 'Helper', '{NOW}', '{NOW}'),
                ('{requester}', 'human', 'Requester', '{NOW}', '{NOW}');
         INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES ('{AGENT}', 'codex', '{NOW}', '{NOW}');
         INSERT INTO collaboration_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES ('{space}', '{own}', '{published}', 'Helper', 200, 'Codex', 'space-agent:1');
         INSERT INTO collaboration_agent_grants
            (space_id, person_id, agent_id, grantee, ceiling, revoked, sync_key)
         VALUES ('{space}', '{own}', '{published}', '{requester}', 'read', 0, 'agent-grant:1');
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('item:ask', '{CONVERSATION}', 'message', 'c000', '{NOW}');
         INSERT INTO chat_communication_messages (item_id, author_participant_id, created_at)
         VALUES ('item:ask', '{requester}', '{NOW}');
         INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ('reply:ask', '{CONVERSATION}', 'item:ask', '{NOW}', '{NOW}', '{NOW}');
         INSERT INTO chat_work_assignments
            (id, reply_thread_id, agent_id, triggering_message_item_id, state,
             model_selection_schema_version, model_selection_data, executing_device_id,
             created_at, updated_at)
         VALUES ('assignment:ask', 'reply:ask', '{AGENT}', 'item:ask', 'working', 1, '{{}}',
                 {executor}, '{NOW}', '{NOW}');
         INSERT INTO project_working_folders (id, project_id, display_name, kind)
         VALUES ('{FOLDER}', '{PROJECT}', 'Code', 'external');
         INSERT INTO chat_execution_environments
            (id, working_folder_id, kind, display_name, created_at, updated_at)
         VALUES ('{ENVIRONMENT}', '{FOLDER}', 'current_folder', 'Code', '{NOW}', '{NOW}');
         INSERT INTO chat_assignment_authorization_revisions
            (id, assignment_id, revision, requester_participant_id,
             destination_conversation_id, execution_environment_id, working_folder_id,
             resolved_runtime_approval_policy, scope_digest, decision_state, created_at)
         VALUES ('{AUTHORIZATION}', 'assignment:ask', 1, '{requester}', '{CONVERSATION}',
                 '{ENVIRONMENT}', '{FOLDER}', 'ask', printf('%064d', 0), 'allowed', '{NOW}');
         INSERT INTO chat_assignment_authorized_folder_sources
            (authorization_revision_id, root_handle, working_folder_id, capability,
             is_execution_target, resolved_runtime_approval_policy, created_at)
         VALUES ('{AUTHORIZATION}', printf('%064d', 1), '{FOLDER}', 'read', 1, 'ask', '{NOW}');",
        space = space().to_hex(),
    )))
    .execute(pool)
    .await
    .unwrap();
    published
}

async fn sweep(pool: &SqlitePool) -> BTreeSet<String> {
    let mut conn = pool.acquire().await.unwrap();
    revoke_uncovered_shared_work(&mut conn, LATER)
        .await
        .unwrap()
}

async fn state(pool: &SqlitePool) -> String {
    sqlx::query_scalar(
        "SELECT decision_state FROM chat_assignment_authorization_revisions WHERE id = ?",
    )
    .bind(AUTHORIZATION)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn agents() -> BTreeSet<String> {
    BTreeSet::from([AGENT.to_string()])
}

#[tokio::test]
async fn granted_work_keeps_running_and_a_revoked_grant_revokes_it_once() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    assert!(sweep(&pool).await.is_empty());
    assert_eq!(state(&pool).await, "allowed");

    sqlx::query("UPDATE collaboration_agent_grants SET revoked = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
    assert_eq!(state(&pool).await, "revoked");
    assert!(
        sweep(&pool).await.is_empty(),
        "a repeated pass revokes nothing"
    );
}

#[tokio::test]
async fn a_grant_narrowed_to_talk_revokes_work_that_reads_files() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE collaboration_agent_grants SET ceiling = 'talk'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
    assert_eq!(state(&pool).await, "revoked");
}

#[tokio::test]
async fn the_narrowest_of_grant_and_channel_access_decides() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE collaboration_agent_grants SET ceiling = 'ask'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE chat_channels SET agent_access = 'talk'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
}

#[tokio::test]
async fn unpublishing_the_agent_or_losing_the_requesters_membership_revokes_the_work() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("DELETE FROM collaboration_space_agents")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());

    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE sync_people SET removed_revision = 2")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
}

#[tokio::test]
async fn a_membership_with_a_time_limit_never_covers_work_whatever_the_clock_reads() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    // An expiry far in the future still counts: the check reads the log, never a clock.
    sqlx::query("UPDATE sync_people SET direct_expires_at_ms = ?")
        .bind(i64::MAX - 1)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
}

#[cfg(desktop)]
const THIS_DEVICE: &str = "device:a-desktop";

#[cfg(desktop)]
async fn gate(pool: &SqlitePool, device: &str) -> TurnGate {
    gate_with(pool, device, &test_providers()).await
}

#[cfg(desktop)]
async fn gate_with(pool: &SqlitePool, device: &str, providers: &DeviceProviders) -> TurnGate {
    shared_turn_gate(pool, "assignment:ask", device, providers, LATER)
        .await
        .unwrap()
}

#[cfg(desktop)]
#[tokio::test]
async fn an_account_only_for_its_owner_holds_the_next_turn_of_another_person() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    let owner_only = test_providers_for(ProviderAccountUse::Subscription);
    assert_eq!(
        gate_with(&pool, THIS_DEVICE, &owner_only).await,
        TurnGate::AccountRefused
    );
    assert_eq!(
        state(&pool).await,
        "allowed",
        "the grant is paused, not revoked"
    );
    assert_eq!(
        gate(&pool, THIS_DEVICE).await,
        TurnGate::Proceed,
        "the work goes on once the account may serve others"
    );

    // The same work asked for by the owner is not another person's.
    let mut conn = pool.acquire().await.unwrap();
    let own = local_participant_id(&mut *conn).await.unwrap();
    drop(conn);
    sqlx::raw_sql("DROP TRIGGER chat_assignment_authorization_scope_immutable")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE chat_assignment_authorization_revisions SET requester_participant_id = ?")
        .bind(own)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        gate_with(&pool, THIS_DEVICE, &owner_only).await,
        TurnGate::Proceed
    );
}

#[cfg(desktop)]
#[tokio::test]
async fn a_revoked_grant_is_revoked_even_when_the_account_also_refuses() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE collaboration_agent_grants SET revoked = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        gate_with(
            &pool,
            THIS_DEVICE,
            &test_providers_for(ProviderAccountUse::Unknown)
        )
        .await,
        TurnGate::Revoked
    );
}

#[cfg(desktop)]
#[tokio::test]
async fn a_revoke_observed_at_a_turn_boundary_yields_no_further_turn() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    assert_eq!(gate(&pool, THIS_DEVICE).await, TurnGate::Proceed);
    assert_eq!(state(&pool).await, "allowed");
    // The revoke arrives while the run works, after the work froze under the grant.
    sqlx::query("UPDATE collaboration_agent_grants SET revoked = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(gate(&pool, THIS_DEVICE).await, TurnGate::Revoked);
    assert_eq!(state(&pool).await, "revoked");
    assert_eq!(
        gate(&pool, THIS_DEVICE).await,
        TurnGate::Proceed,
        "the revoked authorization is no active one, so launch refuses it instead"
    );
}

#[cfg(desktop)]
#[tokio::test]
async fn a_removed_requester_fails_the_gate_closed() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE sync_people SET removed_revision = 2")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(gate(&pool, THIS_DEVICE).await, TurnGate::Revoked);
    assert_eq!(state(&pool).await, "revoked");
}

#[cfg(desktop)]
#[tokio::test]
async fn only_the_executor_the_merge_kept_proceeds_after_divergent_views_converge() {
    // Two devices of the owner each saw a different device set and created the mention's work
    // naming itself. The merge keeps one executing device; the column never changes in place,
    // so the merged view is a replica holding the kept row.
    let before_merge = migrated_pool().await;
    shared_work_executed_by(&before_merge, Some("device:b-desktop")).await;
    assert_eq!(
        gate(&before_merge, "device:b-desktop").await,
        TurnGate::Proceed
    );
    let first = migrated_pool().await;
    let second = migrated_pool().await;
    for pool in [&first, &second] {
        shared_work_executed_by(pool, Some("device:a-desktop")).await;
    }
    assert_eq!(gate(&first, "device:a-desktop").await, TurnGate::Proceed);
    assert_eq!(
        gate(&second, "device:b-desktop").await,
        TurnGate::AnotherExecutor,
        "the device that lost the merge stops before its next turn"
    );
    assert_eq!(
        state(&second).await,
        "allowed",
        "the losing device writes no replicated state"
    );
}

#[tokio::test]
async fn a_space_still_being_bound_revokes_rather_than_trusting_the_work() {
    let pool = migrated_pool().await;
    shared_work(&pool).await;
    sqlx::query("UPDATE sync_scopes SET state = 'pending', bound_revision = NULL")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, agents());
}
