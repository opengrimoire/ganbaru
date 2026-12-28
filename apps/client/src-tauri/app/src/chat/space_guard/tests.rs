//! Chat command guards against a migrated vault database: personal conversations pass, a shared
//! conversation needs the capability of this device's person, a space still being bound or a
//! device the space does not name refuses, and a shared space never names a local agent.

use super::*;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::test_support::migrated_memory_pool;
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
    require_conversation_capability(pool, device_id, CONVERSATION, Some(PROJECT), capability).await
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
async fn a_conversation_standing_says_in_place_what_the_guard_would_refuse() {
    async fn standing(pool: &SqlitePool, device_id: &str) -> HomeStanding {
        conversation_standing(
            pool,
            device_id,
            CONVERSATION,
            Some(PROJECT),
            Capability::Comment,
        )
        .await
        .unwrap()
    }
    let personal = migrated_memory_pool().await;
    assert_eq!(
        standing(&personal, COMMENTER_DEVICE).await,
        HomeStanding::Allowed(ConversationHome::Personal),
    );
    let pending = migrated_memory_pool().await;
    shared_project(&pending, "pending").await;
    assert_eq!(
        standing(&pending, OWNER_DEVICE).await,
        HomeStanding::Pending
    );
    let active = migrated_memory_pool().await;
    let shared = shared_project(&active, "active").await;
    assert_eq!(
        standing(&active, COMMENTER_DEVICE).await,
        HomeStanding::Allowed(ConversationHome::Shared(shared)),
    );
    let denied = standing(&active, "stranger.desktop").await;
    assert_eq!(denied, HomeStanding::Denied);
    assert_eq!(
        denied.into_result().unwrap_err().code,
        ChatErrorCode::Permission
    );
}

#[tokio::test]
async fn an_unknown_channel_is_not_found() {
    let pool = migrated_memory_pool().await;
    let refused = require_channel_capability(&pool, OWNER_DEVICE, "missing", Capability::Comment)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::NotFound);
}

/// A reference of `kind` carrying `target`, the fields of that kind's target.
fn reference(kind: &str, target: serde_json::Value) -> ChatMessageReference {
    let mut value = serde_json::json!({
        "kind": kind,
        "metadata": {
            "referenceId": "reference-2",
            "labelSnapshot": "#private",
            "startOffset": 0,
            "endOffset": 8,
            "plainTextProjection": "#private",
        },
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(target.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

#[tokio::test]
async fn a_shared_space_names_people_and_published_agents_but_never_a_local_agent() {
    let pool = migrated_memory_pool().await;
    let shared = ConversationHome::Shared(space(2));
    let person_id = person(1).contact_id();
    let published = published_agent_key(&person_id, "agent:0123456789abcdef0123456789abcdef")
        .expect("a person publishes an agent");
    let local = "agent:0123456789abcdef0123456789abcdef";
    let built_in = "agent:codex";

    for allowed in [&person_id, &published] {
        require_shareable_references(&pool, shared, &[mention(allowed, "human")])
            .await
            .unwrap();
        require_shareable_member(shared, &participant(allowed)).unwrap();
    }
    for refused in [local, built_in] {
        let error = require_shareable_references(&pool, shared, &[mention(refused, "ai_agent")])
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
        let error = require_shareable_member(shared, &participant(refused)).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }
    let truncated = format!("{}0", &published[..published.len() - 2]);
    assert!(require_shareable_member(shared, &participant(&truncated)).is_err());

    for any in [local, built_in] {
        let references = [mention(any, "ai_agent")];
        require_shareable_references(&pool, ConversationHome::Personal, &references)
            .await
            .unwrap();
        require_shareable_member(ConversationHome::Personal, &participant(any)).unwrap();
    }
}

#[tokio::test]
async fn a_shared_space_never_names_a_local_environment_or_a_channel_task_or_page_outside_it() {
    let pool = migrated_memory_pool().await;
    let shared = ConversationHome::Shared(space(2));
    let environment = reference(
        "executionEnvironment",
        serde_json::json!({ "executionEnvironmentId": "environment-1" }),
    );
    let personal_channel = reference(
        "channel",
        serde_json::json!({ "channelId": "channel-private" }),
    );
    let personal_task = reference("task", serde_json::json!({ "taskId": "task-private" }));
    let personal_page = reference("notesPage", serde_json::json!({ "pageId": "page-private" }));
    for refused in [
        &environment,
        &personal_channel,
        &personal_task,
        &personal_page,
    ] {
        let error = require_shareable_references(&pool, shared, std::slice::from_ref(refused))
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
        require_shareable_references(
            &pool,
            ConversationHome::Personal,
            std::slice::from_ref(refused),
        )
        .await
        .unwrap();
    }
}

/// Sources of the runtimes, which register every command.
const COMMAND_SOURCES: &[&str] = &[
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/runtime/desktop.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/runtime/mobile.rs"
    )),
];

/// Sources of the Chat modules whose commands write organizational rows.
const GUARD_SOURCES: &[&str] = &[
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat/channels.rs")),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/conflicts.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/access/settings.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/direct.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/message_edits.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/reactions.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/assignments.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/push_requests.rs"
    )),
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/chat/organization/scheduling.rs"
    )),
];

/// Modules whose registered commands the coverage test judges.
const ORGANIZATIONAL_MODULES: &[&str] = &[
    "chat::commands::channels",
    "chat::commands::conflicts",
    "chat::commands::organization",
    "chat::commands::organization::access",
    "chat::commands::organization::direct",
    "chat::commands::organization::message_edits",
    "chat::commands::organization::reactions",
    "chat::commands::organization::notices",
];

/// Commands that write rows a shared space holds, each with the function that guards it: the
/// command itself, or the helper it delegates to.
const GUARDED: &[(&str, &str)] = &[
    ("chat_create_channel", "chat_create_channel"),
    ("chat_update_channel_details", "chat_update_channel_details"),
    ("chat_archive_channel", "set_channel_archived"),
    ("chat_restore_channel", "set_channel_archived"),
    ("chat_delete_channel", "chat_delete_channel"),
    ("chat_resolve_conflict", "chat_resolve_conflict"),
    ("chat_post_message", "post_message"),
    ("chat_post_direct_message", "post_direct_message"),
    ("chat_edit_message", "edit_own_message"),
    ("chat_delete_message", "delete_own_message"),
    ("chat_toggle_message_reaction", "toggle_reaction"),
    ("chat_create_channel_note", "chat_create_channel_note"),
    ("chat_update_channel_note", "chat_update_channel_note"),
    ("chat_delete_channel_note", "chat_delete_channel_note"),
    ("chat_accept_note_proposal", "chat_accept_note_proposal"),
    ("chat_dismiss_note_proposal", "chat_dismiss_note_proposal"),
    ("chat_add_channel_agent", "chat_add_channel_agent"),
    ("chat_remove_channel_agent", "chat_remove_channel_agent"),
    (
        "chat_update_channel_agent_settings",
        "chat_update_channel_agent_settings",
    ),
    (
        "chat_update_project_agent_settings",
        "chat_update_project_agent_settings",
    ),
    ("chat_review_assignment", "review_assignment"),
    ("chat_confirm_push_request", "answer_push_request"),
    ("chat_send_scheduled_message_now", "post_stored_request"),
    (
        "chat_dispatch_due_scheduled_messages",
        "post_stored_request",
    ),
];

/// Commands that only read, or write only personal rows (participants, agents, vault settings,
/// cursors, scheduled messages, assignments with their inputs, and approvals), which a shared
/// space never holds. The primary working folder is a Projects row the Projects write rules
/// judge.
const UNGUARDED: &[&str] = &[
    "chat_list_channels",
    "chat_list_navigation_channels",
    "chat_search_reference_items",
    "chat_read_channel",
    "chat_read_local_participant_id",
    "chat_set_channel_read",
    "chat_set_direct_conversation_read",
    "chat_list_personal_notices",
    "chat_conflicts",
    "chat_list_assignment_targets",
    "chat_preview_channel_membership_removal",
    "chat_read_app_agent_settings",
    "chat_read_channel_agent_settings",
    "chat_read_channel_roster",
    "chat_read_project_agent_settings",
    "chat_update_app_agent_settings",
    "chat_archive_agent",
    "chat_cancel_assignment",
    "chat_cancel_assignment_input",
    "chat_cancel_scheduled_message",
    "chat_confirm_schedule_proposal",
    "chat_create_agent",
    "chat_dismiss_schedule_proposal",
    "chat_edit_assignment_input",
    "chat_list_agents",
    "chat_list_assignment_inputs",
    "chat_list_channel_notes",
    "chat_list_push_approvals",
    "chat_list_remembered_approvals",
    "chat_list_review_queue",
    "chat_list_scheduled_direct_messages",
    "chat_list_scheduled_messages",
    "chat_read_agent",
    "chat_read_channel_page",
    "chat_read_direct_conversation_page",
    "chat_read_mobile_channel_roster",
    "chat_read_note_proposal_states",
    "chat_read_project_primary_working_folder",
    "chat_read_push_request_states",
    "chat_read_reply_thread_page",
    "chat_read_schedule_proposal_states",
    "chat_recover_assignment_dispatch_jobs",
    "chat_remove_custom_agent",
    "chat_reorder_assignment_inputs",
    "chat_restore_custom_agent",
    "chat_retry_assignment",
    "chat_retry_scheduled_message",
    "chat_revoke_push_approval",
    "chat_revoke_remembered_approval",
    "chat_schedule_direct_message",
    "chat_schedule_message",
    "chat_search_messages",
    "chat_set_agent_policy",
    "chat_set_assignment_input_held",
    "chat_set_project_primary_working_folder",
    "chat_start_mentioned_assignment",
    "chat_steer_assignment_input",
    "chat_update_scheduled_message",
];

/// The registered commands of the organizational Chat modules.
fn organizational_commands() -> std::collections::BTreeSet<String> {
    COMMAND_SOURCES
        .iter()
        .flat_map(|source| source.lines())
        .map(|line| line.trim().trim_end_matches(','))
        .filter_map(|path| {
            let (module, command) = path.rsplit_once("::")?;
            (command.starts_with("chat_") && ORGANIZATIONAL_MODULES.contains(&module))
                .then(|| command.to_owned())
        })
        .collect()
}

/// The body of function `name` in the guard sources, from its signature to its closing brace.
fn function_body(name: &str) -> &'static str {
    let signature = format!("fn {name}(");
    GUARD_SOURCES
        .iter()
        .find_map(|source| {
            let start = source.find(&signature)?;
            let end = start + source[start..].find("\n}\n")?;
            Some(&source[start..end])
        })
        .unwrap_or_else(|| panic!("function {name} is in a guard source"))
}

#[test]
fn every_organizational_chat_command_is_guarded_or_writes_nothing_shared() {
    let commands = organizational_commands();
    let mut classified = std::collections::BTreeSet::new();
    for command in GUARDED.iter().map(|(command, _)| command).chain(UNGUARDED) {
        assert!(classified.insert(*command), "{command} is classified twice");
    }
    let unclassified: Vec<_> = commands
        .iter()
        .filter(|command| !classified.contains(command.as_str()))
        .collect();
    assert!(
        unclassified.is_empty(),
        "classify these Chat commands as guarded or unguarded: {unclassified:?}"
    );
    let stale: Vec<_> = classified
        .iter()
        .filter(|command| !commands.contains(**command))
        .collect();
    assert!(
        stale.is_empty(),
        "unregistered commands are classified: {stale:?}"
    );

    for (command, guard) in GUARDED {
        let body = function_body(guard);
        assert!(
            body.contains("space_guard::") || body.contains("post_message("),
            "{command} writes shared rows without a space guard in {guard}"
        );
    }
}

#[tokio::test]
async fn a_shared_conversation_is_read_by_its_active_members_and_mentions_only_them() {
    use crate::chat::shared_authors::{conversation_people, require_conversation_reader_on};
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, '{owner}', '2026-08-04T10:00:00.000Z');
         INSERT INTO project_groups (id, name, order_key) VALUES ('group:test', 'Test', 'a1');
         INSERT INTO projects (id, name) VALUES ('{PROJECT}', 'Shared');
         INSERT INTO collaboration_placements (id, group_id, order_key)
         VALUES ('{PROJECT}', 'group:test', 'a1');
         INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{CONVERSATION}', '{PROJECT}', 'channel', '2026-08-04T10:00:00.000Z',
                 '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z');",
        owner = person(1).to_text(),
    )))
    .execute(&pool)
    .await
    .unwrap();

    let people = conversation_people(&pool, CONVERSATION).await.unwrap();
    let listed: Vec<_> = people
        .iter()
        .map(|person| (person.participant_id.clone(), person.is_self))
        .collect();
    assert_eq!(
        listed,
        [
            (person(1).contact_id(), true),
            (person(2).contact_id(), false)
        ],
        "the local person comes first, then every active member"
    );
    assert_eq!(
        people[0].person_key, None,
        "the local person draws their own picture"
    );
    assert_eq!(
        people[1].person_key,
        Some(person(2).to_text()),
        "another person carries the key that picks their contact color"
    );
    assert!(people[1].hue.is_some_and(|hue| hue < 360));

    let mut conn = pool.acquire().await.unwrap();
    require_conversation_reader_on(&mut conn, CONVERSATION, &person(2).contact_id())
        .await
        .unwrap();
    let error = require_conversation_reader_on(&mut conn, CONVERSATION, &person(3).contact_id())
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Validation);

    sqlx::query("UPDATE sync_people SET removed_revision = 1 WHERE person_key = ?")
        .bind(person(2).as_bytes().as_slice())
        .execute(&mut *conn)
        .await
        .unwrap();
    let error = require_conversation_reader_on(&mut conn, CONVERSATION, &person(2).contact_id())
        .await
        .unwrap_err();
    assert_eq!(
        error.code,
        ChatErrorCode::Validation,
        "a removed member no longer reads the conversation"
    );
}

#[tokio::test]
async fn a_contact_shows_the_name_they_publish_in_the_space_beside_their_contact_name() {
    use crate::chat::shared_authors::conversation_people;
    let pool = migrated_memory_pool().await;
    let space = shared_project(&pool, "active").await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, '{owner}', '2026-08-04T10:00:00.000Z');
         INSERT INTO contacts (public_key, id, display_name, created_at, updated_at)
         VALUES ('{bea}', 'contact-{bea}', 'Bee', '2026-08-04T10:00:00.000Z',
                 '2026-08-04T10:00:00.000Z');
         INSERT INTO collaboration_space_members (space_id, person_id, name, hue, full_name, sync_key)
         VALUES ('{space}', '{bea_id}', 'Beatriz', 120, 'Beatriz Ruiz', 'member:bea');
         INSERT INTO project_groups (id, name, order_key) VALUES ('group:test', 'Test', 'a1');
         INSERT INTO projects (id, name) VALUES ('{PROJECT}', 'Shared');
         INSERT INTO collaboration_placements (id, group_id, order_key)
         VALUES ('{PROJECT}', 'group:test', 'a1');
         INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{CONVERSATION}', '{PROJECT}', 'channel', '2026-08-04T10:00:00.000Z',
                 '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z');",
        owner = person(1).to_text(),
        bea = person(2).to_text(),
        bea_id = person(2).contact_id(),
        space = space.to_hex(),
    )))
    .execute(&pool)
    .await
    .unwrap();

    let people = conversation_people(&pool, CONVERSATION).await.unwrap();
    assert_eq!(
        people[0].published_name, None,
        "the local person needs no published name"
    );
    assert_eq!(
        people[1].display_name.as_deref(),
        Some("Bee"),
        "the contact name comes first"
    );
    assert_eq!(
        people[1].published_name.as_deref(),
        Some("Beatriz"),
        "the name published in the space shows beside it"
    );
    assert_eq!(
        people[1].full_name.as_deref(),
        Some("Beatriz Ruiz"),
        "the full name shared in the space shows on the card"
    );
    assert_eq!(people[0].full_name, None);
}
