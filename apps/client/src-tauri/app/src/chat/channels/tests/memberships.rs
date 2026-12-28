//! Channel lists cost the same number of statements however many channels they hold, show the
//! members each conversation has on its own, and write nothing when no default is missing.

use super::super::{ChatDefaultsScope, LOCAL_PARTICIPANT_ID, ensure_chat_defaults, read_channels};
use crate::benchmark::seeded_vault::{SeedOptions, SeedProfile, seeded_database};
use crate::chat::organization::read_memberships_by_conversation;
use crate::chat::tests::attention::{SEEDED_AT, minutes_after_seed, seed_agent, seed_channel};
use crate::first_use_contracts::SqlTrace;
use ganbaru_chat_contracts::models::{ChatConversationMembershipRead, ChatParticipantKind};
use sqlx::SqlitePool;

const AGENT: &str = "participant:member-agent";
const REMOVED_AGENT: &str = "participant:removed-agent";

/// Writes the channel `name` with the local person as owner, joining after one agent that is in
/// the channel and one that was removed from it, and returns its conversation.
async fn seed_member_channel(pool: &SqlitePool, name: &str) -> String {
    let channel_id = format!("channel:{name}");
    let conversation = seed_channel(pool, "project-chat", &channel_id, name, false).await;
    sqlx::query("DELETE FROM chat_conversation_memberships WHERE conversation_id = ?")
        .bind(&conversation)
        .execute(pool)
        .await
        .unwrap();
    for (participant, role, minutes, removed_at) in [
        (REMOVED_AGENT, "member", 1, Some(SEEDED_AT)),
        (AGENT, "member", 2, None),
        (LOCAL_PARTICIPANT_ID, "owner", 3, None),
    ] {
        sqlx::query(
            "INSERT INTO chat_conversation_memberships
                (conversation_id, participant_id, sync_key, membership_role, removed_at,
                 created_at, updated_at)
             VALUES (?1, ?2, ?1 || '.' || ?2, ?3, ?4, ?5, ?5)",
        )
        .bind(&conversation)
        .bind(participant)
        .bind(role)
        .bind(removed_at)
        .bind(minutes_after_seed(minutes))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO chat_agent_channel_memberships
            (conversation_id, agent_id, sync_key, model_selection_schema_version,
             model_selection_data, created_at, updated_at)
         VALUES (?1, ?2, ?1 || '.agent.' || ?2, 1, '{\"modelId\":null,\"options\":[]}', ?3, ?3)",
    )
    .bind(&conversation)
    .bind(AGENT)
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    conversation
}

/// What a membership shows besides its participant's own fields.
type Shown = (String, String, u64, bool, bool);

/// The memberships of `conversation` read row by row, in the order a list shows them.
async fn reference_memberships(
    pool: &SqlitePool,
    conversation: &str,
    include_removed: bool,
) -> Vec<Shown> {
    let rows = sqlx::query_as::<_, (String, i64, Option<String>)>(
        "SELECT participant_id, revision, removed_at FROM chat_conversation_memberships
         WHERE conversation_id = ?1 AND (?2 OR removed_at IS NULL)
         ORDER BY membership_role = 'owner' DESC, created_at, participant_id",
    )
    .bind(conversation)
    .bind(include_removed)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut memberships = Vec::new();
    for (participant_id, revision, removed_at) in rows {
        let (kind, name) = sqlx::query_as::<_, (String, String)>(
            "SELECT participant_kind, display_name FROM chat_participants WHERE id = ?",
        )
        .bind(&participant_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let in_channel = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM chat_agent_channel_memberships
             WHERE conversation_id = ? AND agent_id = ? AND removed_at IS NULL",
        )
        .bind(conversation)
        .bind(&participant_id)
        .fetch_one(pool)
        .await
        .unwrap();
        memberships.push((
            participant_id,
            name,
            u64::try_from(revision).unwrap(),
            removed_at.is_some(),
            kind == "ai_agent" && removed_at.is_none() && in_channel > 0,
        ));
    }
    memberships
}

fn shown(membership: &ChatConversationMembershipRead) -> Shown {
    (
        membership.participant.id.as_str().to_owned(),
        membership.participant.display_name.clone(),
        membership.revision,
        membership.removed_at.is_some(),
        membership.agent_in_channel,
    )
}

/// Asserts that one read of every conversation's memberships equals the reference of each, and
/// returns how many memberships there are.
async fn assert_memberships_match_reference(pool: &SqlitePool) -> usize {
    let mut conversations = sqlx::query_scalar::<_, String>("SELECT id FROM chat_conversations")
        .fetch_all(pool)
        .await
        .unwrap();
    conversations.push("conversation:unknown".to_owned());
    let mut count = 0;
    for include_removed in [false, true] {
        let memberships = read_memberships_by_conversation(pool, &conversations, include_removed)
            .await
            .unwrap();
        for conversation in &conversations {
            let read = memberships
                .get(conversation)
                .map(|memberships| memberships.iter().map(shown).collect::<Vec<_>>())
                .unwrap_or_default();
            assert_eq!(
                read,
                reference_memberships(pool, conversation, include_removed).await,
                "{conversation}"
            );
            count += read.len();
        }
    }
    count
}

#[tokio::test]
async fn a_list_shows_the_members_each_conversation_has_on_its_own() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    seed_agent(&pool, AGENT, "Member agent").await;
    seed_agent(&pool, REMOVED_AGENT, "Removed agent").await;
    for name in ["first", "second"] {
        seed_member_channel(&pool, name).await;
    }

    assert!(assert_memberships_match_reference(&pool).await >= 10);

    let channels = read_channels(&pool, Some("project-chat"), false)
        .await
        .unwrap();
    let first = channels
        .iter()
        .find(|channel| channel.id.as_str() == "channel:first")
        .unwrap();
    let members = first
        .memberships
        .iter()
        .map(|member| (member.participant.kind, member.agent_in_channel))
        .collect::<Vec<_>>();
    assert_eq!(
        members,
        [
            (ChatParticipantKind::LocalUser, false),
            (ChatParticipantKind::AiAgent, true)
        ]
    );
}

#[tokio::test]
async fn the_seeded_vault_lists_the_members_of_each_conversation() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = crate::runtime::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();
    assert!(assert_memberships_match_reference(&pool).await > 0);
    pool.close().await;
}

#[tokio::test]
async fn a_longer_channel_list_runs_the_same_statements() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    seed_agent(&pool, AGENT, "Member agent").await;
    seed_agent(&pool, REMOVED_AGENT, "Removed agent").await;
    seed_member_channel(&pool, "first").await;
    let mut statements = Vec::new();
    for more in [0, 12] {
        for index in 0..more {
            seed_member_channel(&pool, &format!("more{index}")).await;
        }
        let trace = SqlTrace::start(&pool).await;
        let channels = read_channels(&pool, Some("project-chat"), false)
            .await
            .unwrap();
        statements.push(trace.finish().await.statements.len());
        assert!(channels.len() > more);
    }
    assert_eq!(statements[0], statements[1]);
}

#[tokio::test]
async fn defaults_that_are_all_there_cost_one_read_and_no_write() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    ensure_chat_defaults(&pool, ChatDefaultsScope::AllProjects)
        .await
        .unwrap();
    let created: i64 =
        sqlx::query_scalar("SELECT count(*) FROM chat_channels WHERE is_default = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(created > 0, "a missing default is created");
    for scope in [
        ChatDefaultsScope::AllProjects,
        ChatDefaultsScope::Project("project-chat"),
        ChatDefaultsScope::Project("project-missing"),
    ] {
        let trace = SqlTrace::start(&pool).await;
        ensure_chat_defaults(&pool, scope).await.unwrap();
        let statements = trace.finish().await.statements;
        assert_eq!(statements.len(), 1, "{statements:?}");
        assert!(statements[0].trim_start().starts_with("SELECT"));
    }
}
