use super::*;
use crate::chat::organization::access::add_agent_to_conversation;
use crate::chat::organization::tests::{chat_writers_of, migrated_pool, test_providers_for};
use crate::chat::organization::workflow::ChatWriters;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync::manifest::vault::VAULT_MANIFEST;
use ganbaru_sync::manifest::vault::chat::{CONVERSATIONS_TABLE, ITEMS_TABLE, MESSAGES_TABLE};
use ganbaru_sync_contracts::chat_agents::published_agent_key;
use ganbaru_sync_contracts::{Field, TableId, Value};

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

const NOW: &str = "2026-11-28T09:00:00.000Z";
const PROJECT: &str = "project-shared";
const CONVERSATION: &str = "conversation-shared";
const LOCAL_AGENT: &str = "agent:local-helper";
const MESSAGE: &str = "item:ask";
const REFERENCE: &str = "reference:ask";
const THIS_DEVICE: &str = "device:a-desktop";
/// The person seed of the requester, a member of the shared space.
const REQUESTER: u8 = 2;
/// Writer of the requester's desktop, which signed the mentioning message.
const REQUESTER_WRITER: u8 = 5;

/// Stores the merge state an applied copy of row `key` of `table` holds: a live row that
/// `writer` created, with one version of every column group carrying the domain row's values.
/// The space resolver and the signed author check read this state, not the domain row alone.
async fn seal_row(pool: &SqlitePool, table: TableId, key: &str, writer: u8) {
    let spec = VAULT_MANIFEST.table(table).unwrap();
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state) VALUES (?, ?, ?, 'live')",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .bind(space().as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_row_creations (table_id, row_key, writer_id, seq) VALUES (?, ?, ?, 1)",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .bind([writer; 16].as_slice())
    .execute(pool)
    .await
    .unwrap();
    for group in spec
        .groups
        .iter()
        .filter(|group| group.owned_tables().is_empty())
    {
        let mut fields = Vec::new();
        for column in group.columns() {
            let sql = format!(
                "SELECT typeof(\"{column}\"), \"{column}\" FROM \"{table}\" WHERE \"{key_column}\" = ?",
                column = column.name,
                table = spec.name,
                key_column = spec.key_column,
            );
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(key)
                .fetch_one(pool)
                .await
                .unwrap();
            let kind: String = row.get(0);
            fields.push(match kind.as_str() {
                "null" => Field::Null,
                "integer" => Field::Integer(row.get(1)),
                "text" => Field::Text(row.get(1)),
                _ => Field::Blob(row.get(1)),
            });
        }
        let value = Value::new(fields).unwrap();
        sqlx::query(
            "INSERT INTO sync_register_versions
                (table_id, row_key, group_id, writer_id, seq, clock, value_hash, value)
             VALUES (?, ?, ?, ?, 1, 0, ?, ?)",
        )
        .bind(i64::from(table.0))
        .bind(key)
        .bind(i64::from(group.id.get()))
        .bind([writer; 16].as_slice())
        .bind(value.hash(table, group.id).as_slice())
        .bind(value.encode())
        .execute(pool)
        .await
        .unwrap();
    }
}

/// The public key bytes of the test vault's local person.
fn own_person_key() -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(ganbaru_db::test_support::TEST_LOCAL_PERSON_PUBLIC_KEY)
        .unwrap()
}

/// Enrolls desktop `device_id` of this person in the shared space.
async fn insert_own_desktop(pool: &SqlitePool, index: u8, device_id: &str) {
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
             person_key)
         VALUES (?1, ?2, ?3, ?3, 'desktop', 'member', 0, ?4)",
    )
    .bind(space().as_bytes().as_slice())
    .bind(device_id)
    .bind(vec![index; 32])
    .bind(own_person_key())
    .execute(pool)
    .await
    .unwrap();
}

/// A shared space holding [`PROJECT`] with the requester an active member, one channel in it,
/// this person's agent published there and granted to the requester at `talk`, and a message
/// of the requester, signed by the requester's desktop, that mentions the published agent.
/// [`THIS_DEVICE`] is this person's only desktop, so it executes the mention.
async fn granted_mention(pool: &SqlitePool) {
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
             VALUES (?, 'vault', ?, ?, 'explicit', 0, 'anchor.desktop', ?)",
        )
        .bind(id.as_bytes().as_slice())
        .bind(kind)
        .bind(parent)
        .bind(THIS_DEVICE)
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
    .bind(person(REQUESTER).public_key().as_bytes().as_slice())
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
    let published = published_agent_key(&own, LOCAL_AGENT).unwrap();
    let requester = person(REQUESTER).public_key().contact_id();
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
         VALUES ('{LOCAL_AGENT}', 'ai_agent', 'Helper', '{NOW}', '{NOW}'),
                ('{requester}', 'human', 'Requester', '{NOW}', '{NOW}');
         INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES ('{LOCAL_AGENT}', 'codex', '{NOW}', '{NOW}');
         INSERT INTO collaboration_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES ('{space}', '{own}', '{published}', 'Helper', 200, 'Codex', 'space-agent:1');
         INSERT INTO collaboration_agent_grants
            (space_id, person_id, agent_id, grantee, ceiling, revoked, sync_key)
         VALUES ('{space}', '{own}', '{published}', '{requester}', 'talk', 0, 'agent-grant:1');
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('{MESSAGE}', '{CONVERSATION}', 'message', 'c000', '{NOW}');
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES ('{MESSAGE}', '{requester}', 'Requester', '{NOW}');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ('revision:ask', '{MESSAGE}', '@Helper look', '{NOW}');
         UPDATE chat_communication_messages SET current_revision_id = 'revision:ask'
         WHERE item_id = '{MESSAGE}';
         INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ('{REFERENCE}', 'revision:ask', 'participant', 'Helper', '@Helper', 0, 7, 0,
                 '{NOW}');
         INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
         VALUES ('{REFERENCE}', '{published}');
         INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ('reply:ask', '{CONVERSATION}', '{MESSAGE}', '{NOW}', '{NOW}', '{NOW}');",
        space = space().to_hex(),
    )))
    .execute(pool)
    .await
    .unwrap();
    let mut conn = pool.acquire().await.unwrap();
    add_agent_to_conversation(
        &mut conn,
        &ChatParticipantId::new(LOCAL_AGENT).unwrap(),
        CONVERSATION,
        &now_timestamp().unwrap(),
    )
    .await
    .unwrap();
    drop(conn);
    insert_own_desktop(pool, 1, THIS_DEVICE).await;
    insert_device(
        pool,
        REQUESTER_WRITER,
        "device:requester",
        "desktop",
        REQUESTER,
    )
    .await;
    sqlx::query(
        "INSERT INTO sync_writers
            (space_id, writer_id, public_key, device_id, certificate, state, stored_seq,
             applied_seq, head_hash, head_clock, created_at_ms)
         VALUES (?1, ?2, ?3, 'device:requester', x'00', 'active', 1, 1, ?3, 0, 0)",
    )
    .bind(space().as_bytes().as_slice())
    .bind([REQUESTER_WRITER; 16].as_slice())
    .bind([REQUESTER_WRITER; 32].as_slice())
    .execute(pool)
    .await
    .unwrap();
    seal_row(pool, CONVERSATIONS_TABLE, CONVERSATION, REQUESTER_WRITER).await;
    seal_row(pool, ITEMS_TABLE, MESSAGE, REQUESTER_WRITER).await;
    seal_row(pool, MESSAGES_TABLE, MESSAGE, REQUESTER_WRITER).await;
}

async fn start_on_this_device(pool: &SqlitePool) -> Option<ChatWorkAssignmentId> {
    start_with_writers(pool, chat_writers_of(&[THIS_DEVICE])).await
}

/// [`start_on_this_device`] with provider accounts that may serve whom `account_use` says.
async fn start_with_account(
    pool: &SqlitePool,
    account_use: ProviderAccountUse,
) -> Option<ChatWorkAssignmentId> {
    let writers = chat_writers_of(&[THIS_DEVICE]).with_providers(test_providers_for(account_use));
    start_with_writers(pool, writers).await
}

async fn start_with_writers(
    pool: &SqlitePool,
    writers: ChatWriters,
) -> Option<ChatWorkAssignmentId> {
    start_granted_mention(
        pool,
        REFERENCE,
        PostingDevice {
            id: THIS_DEVICE,
            can_execute: true,
            chat_writers: &writers,
        },
    )
    .await
    .unwrap()
}

async fn assignments(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT id FROM chat_work_assignments ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn mention_assignment() -> ChatWorkAssignmentId {
    work_assignment_id(
        &ChatConversationItemId::new(MESSAGE).unwrap(),
        &ChatParticipantId::new(LOCAL_AGENT).unwrap(),
        None,
    )
    .unwrap()
}

#[tokio::test]
async fn the_granted_mention_fixture_reaches_the_grant_check() {
    // Every refusal below returns no assignment, so the fixture must get past the checks
    // before the grant: the conversation resolves to the shared space, the signed author is
    // the requester, and this device executes the mention.
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    let mut conn = pool.acquire().await.unwrap();
    assert!(matches!(
        conversation_home_on(&mut conn, CONVERSATION).await.unwrap(),
        ConversationHome::Shared(found) if found == space()
    ));
    let own = local_participant_id(&mut *conn).await.unwrap();
    let requester = person(REQUESTER).public_key().contact_id();
    assert!(matches!(
        message_requester(&mut conn, space(), MESSAGE, &own).await.unwrap(),
        Requester::Remote { person_id } if person_id == requester
    ));
    assert_eq!(
        mention_executor(&mut conn, space(), &own).await.unwrap(),
        Some(THIS_DEVICE.to_string())
    );
}

#[tokio::test]
async fn a_granted_mention_starts_one_assignment_under_the_id_of_its_message() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    assert_eq!(
        start_on_this_device(&pool).await,
        Some(mention_assignment())
    );
    assert_eq!(assignments(&pool).await, [mention_assignment().as_str()]);
    assert_eq!(
        start_on_this_device(&pool).await,
        None,
        "a mention whose work started starts nothing more"
    );
    assert_eq!(assignments(&pool).await.len(), 1);
    let steered: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_work_assignment_inputs WHERE routing_kind = 'steer'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        steered, 0,
        "a message of another person never enters a running turn"
    );
}

/// The replies of the agent in the request's thread.
async fn agent_replies(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT message.author_participant_id, revision.normalized_markdown
         FROM chat_conversation_items item
         JOIN chat_communication_messages message ON message.item_id = item.id
         JOIN chat_communication_message_revisions revision
           ON revision.id = message.current_revision_id
         WHERE item.reply_thread_id = 'reply:ask'",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_agent_on_its_owners_account_says_once_that_only_its_owner_can_prompt_it() {
    for account_use in [
        ProviderAccountUse::OwnerOnly,
        ProviderAccountUse::Subscription,
        ProviderAccountUse::Unknown,
    ] {
        let pool = migrated_pool().await;
        granted_mention(&pool).await;
        assert_eq!(start_with_account(&pool, account_use).await, None);
        assert_eq!(start_with_account(&pool, account_use).await, None);
        assert!(assignments(&pool).await.is_empty());
        let replies = agent_replies(&pool).await;
        assert_eq!(replies.len(), 1, "{account_use:?}");
        assert_eq!(replies[0].1, owner_only_error().message);
        assert_eq!(
            start_on_this_device(&pool).await,
            None,
            "a refused request stays refused when the account changes later"
        );
        assert!(assignments(&pool).await.is_empty());
    }
}

#[tokio::test]
async fn retried_or_changed_work_of_another_person_is_refused_on_its_owners_account() {
    // Retry, Request changes, and a follow-up freeze the access of the message again.
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    let conversation = ChatConversationId::new(CONVERSATION).unwrap();
    let message = ChatConversationItemId::new(MESSAGE).unwrap();
    let agent = ChatParticipantId::new(LOCAL_AGENT).unwrap();
    for (account_use, refused) in [
        (ProviderAccountUse::ServesOthers, false),
        (ProviderAccountUse::Subscription, true),
        (ProviderAccountUse::OwnerOnly, true),
        (ProviderAccountUse::Unknown, true),
    ] {
        let mut transaction = pool.begin().await.unwrap();
        let access = crate::chat::organization::context::read_assignment_access(
            &mut transaction,
            &conversation,
            &message,
            &agent,
            &test_providers_for(account_use),
        )
        .await;
        match access {
            Ok(_) => assert!(!refused, "{account_use:?}"),
            Err(error) => {
                assert!(refused, "{account_use:?}: {}", error.message);
                assert_eq!(error.details, owner_only_error().details);
            }
        }
    }
}

#[tokio::test]
async fn an_agent_on_its_owners_account_says_nothing_to_someone_without_a_grant() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    sqlx::query("UPDATE collaboration_agent_grants SET revoked = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        start_with_account(&pool, ProviderAccountUse::Subscription).await,
        None
    );
    assert!(agent_replies(&pool).await.is_empty());
}

#[tokio::test]
async fn a_mention_without_a_grant_starts_nothing() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    sqlx::query("DELETE FROM collaboration_agent_grants")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(start_on_this_device(&pool).await, None);
    assert!(assignments(&pool).await.is_empty());
}

#[tokio::test]
async fn a_mention_under_a_revoked_grant_starts_nothing() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    sqlx::query("UPDATE collaboration_agent_grants SET revoked = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(start_on_this_device(&pool).await, None);
    assert!(assignments(&pool).await.is_empty());
}

#[tokio::test]
async fn a_granted_mention_starts_nothing_on_a_device_that_does_not_execute_it() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;
    // A lower desktop of this person executes the mention instead.
    insert_own_desktop(&pool, 9, "device:0-desktop").await;
    assert_eq!(start_on_this_device(&pool).await, None);
    assert!(assignments(&pool).await.is_empty());
}

#[tokio::test]
async fn a_page_of_a_shared_conversation_names_the_verified_author() {
    let pool = migrated_pool().await;
    granted_mention(&pool).await;

    let page = crate::chat::organization::message_reads::reference::assert_page_matches_reference(
        &pool,
        &[ChatConversationItemId::new(MESSAGE).unwrap()],
    )
    .await;

    let author = page[0].shared_author.as_ref().unwrap();
    assert_eq!(
        author.participant_id,
        Some(person(REQUESTER).public_key().contact_id())
    );
}
