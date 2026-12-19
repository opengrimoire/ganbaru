//! Chat write rules with hostile writers: a message speaks for its writer or one of the
//! writer's published agents, a membership names a person or the writer's own agent, a mention
//! never names a device-local agent, removing another person's message needs
//! `manage_channels`, as does creating a channel, each person adds and removes only their own
//! reactions, only a member writes their published agents
//! and only an agent's owner writes its grants, a timeline row is created only under a key that
//! commits to its writer, and a personal Chat row, such as a work assignment, never enters a
//! shared space.

use ganbaru_sync_contracts::chat_agents::published_agent_key;
use ganbaru_sync_contracts::{AccessLevel, Capabilities, ChangeAction, Field, derived_key};

use super::super::block_on;
use super::super::notes::{CREATED, EDITED};
use super::super::people::guest;
use super::super::projects::{PROJECT, project_sql};
use super::super::replica::{Replica, committed, forge_changes, quoted, rank, sealed_change};
use super::{
    AGENT, AUTHORS, CONVERSATION, SALT, conversation_sql, deliver, denied, forger_source, held,
    last_change, last_op_changes, member, message_sql, participant_sql, receiver, seal, texts,
};
use crate::manifest::vault::chat::{
    ASSIGNMENTS_TABLE, ITEMS_TABLE, MEMBERSHIP_KEY_PREFIX, MEMBERSHIPS_TABLE, MESSAGES_TABLE,
    REACTION_KEY_PREFIX, REPLY_THREAD_KEY_PREFIX,
};
use crate::manifest::vault::collaboration::{
    AGENT_KEY_PREFIX, AGENTS_TABLE, GRANT_KEY_PREFIX, GRANTS_TABLE,
};
use crate::test_support;

/// The local agent every person in these tests publishes.
const LOCAL_AGENT: &str = "agent:0123456789abcdef0123456789abcdef";

/// The id `person` publishes [`LOCAL_AGENT`] under.
fn agent_of(person: &str) -> String {
    published_agent_key(person, LOCAL_AGENT).unwrap()
}

/// An anchor holding [`CONVERSATION`] on the project, with every id of `participants` shared
/// as a participant of the given kind, since members have no personal space here.
async fn chat_anchor(participants: &[(&str, &str)]) -> Replica {
    let mut anchor = Replica::anchor(0, SALT).await;
    let rows: String = participants
        .iter()
        .map(|(id, kind)| participant_sql(id, kind))
        .collect();
    anchor
        .exec(&format!("{}{}{rows}", project_sql(), conversation_sql()))
        .await;
    seal(&mut anchor).await;
    anchor
}

/// SQL adding `participant` to [`CONVERSATION`].
fn membership_sql(participant: &str) -> String {
    let key = derived_key(MEMBERSHIP_KEY_PREFIX, &[CONVERSATION, participant]).unwrap();
    format!(
        "INSERT INTO chat_conversation_memberships
            (conversation_id, participant_id, sync_key, created_at, updated_at)
         VALUES ({conversation}, {participant}, {key}, {created}, {created});",
        conversation = quoted(CONVERSATION),
        participant = quoted(participant),
        key = quoted(key.as_str()),
        created = quoted(CREATED),
    )
}

/// SQL posting message `item` by `author` whose first revision mentions `target`.
fn mention_sql(item: &str, author: &str, target: &str) -> String {
    let revision = format!("{item}:0");
    let reference = format!("{item}:mention");
    format!(
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ({item}, {conversation}, 'message', {order_key}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ({item}, {author}, {created}, 'Someone');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ({revision}, {item}, '@Helper look', {created});
         UPDATE chat_communication_messages SET current_revision_id = {revision}
         WHERE item_id = {item};
         INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ({reference}, {revision}, 'participant', '@Helper', '@Helper', 0, 7, 0,
                 {created});
         INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
         VALUES ({reference}, {target});",
        item = quoted(item),
        conversation = quoted(CONVERSATION),
        order_key = quoted(&rank(2)),
        author = quoted(author),
        revision = quoted(&revision),
        reference = quoted(&reference),
        target = quoted(target),
        created = quoted(CREATED),
    )
}

/// SQL publishing the agent `agent` of `person` in the space with id `space`.
fn agent_row_sql(space: &str, person: &str, agent: &str) -> String {
    let key = derived_key(AGENT_KEY_PREFIX, &[space, person, agent]).unwrap();
    format!(
        "INSERT INTO collaboration_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES ({space}, {person}, {agent}, 'Helper', 200, 'Codex', {key});",
        space = quoted(space),
        person = quoted(person),
        agent = quoted(agent),
        key = quoted(key.as_str()),
    )
}

/// SQL granting `grantee` the use of the agent `agent` of `person` in the space with id `space`.
fn grant_row_sql(space: &str, person: &str, agent: &str, grantee: &str) -> String {
    let key = derived_key(GRANT_KEY_PREFIX, &[space, person, agent, grantee]).unwrap();
    format!(
        "INSERT INTO collaboration_agent_grants
            (space_id, person_id, agent_id, grantee, ceiling, revoked, sync_key)
         VALUES ({space}, {person}, {agent}, {grantee}, 'read', 0, {key});",
        space = quoted(space),
        person = quoted(person),
        agent = quoted(agent),
        grantee = quoted(grantee),
        key = quoted(key.as_str()),
    )
}

const GRANTS: &str = "SELECT agent_id || ' ' || grantee FROM collaboration_agent_grants
     ORDER BY agent_id, grantee";

const MEMBERS: &str = "SELECT participant_id FROM chat_conversation_memberships
     ORDER BY participant_id";
const MENTIONS: &str = "SELECT participant_id FROM chat_participant_reference_targets
     ORDER BY participant_id";
const PUBLISHED: &str = "SELECT agent_id FROM collaboration_space_agents ORDER BY agent_id";

#[test]
fn a_chat_message_speaks_for_its_writer_or_their_published_agent() {
    block_on(async {
        let author = guest(0x61).public_key().contact_id();
        let other = guest(0x62).public_key().contact_id();
        let (own_agent, other_agent) = (agent_of(&author), agent_of(&other));
        let mut anchor = chat_anchor(&[
            (&author, "human"),
            (&own_agent, "ai_agent"),
            (&other_agent, "ai_agent"),
        ])
        .await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut writer) = member(&mut anchor, 0x61, 1, commenting).await;
        let item = committed("item-a", &author);

        // The writer's own published agent may post; the agent of someone else may not.
        writer
            .exec(&message_sql(&item, &own_agent, "ai_agent"))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer
            .exec(&message_sql(
                &committed("item-b", &author),
                &other_agent,
                "ai_agent",
            ))
            .await;
        assert!(seal(&mut writer).await.denied_changes >= 1);
        anchor.pull(&mut writer).await;
        let expected = vec![format!("{item}:{own_agent}")];
        assert_eq!(texts(&mut anchor, AUTHORS).await, expected);

        // Forged by the writer, a message in another person's agent's name is held.
        let mut source = forger_source(&mut anchor, 3).await;
        source
            .exec(&message_sql(
                &committed("item-c", &author),
                &other_agent,
                "ai_agent",
            ))
            .await;
        seal(&mut source).await;
        let forged = forge_changes(&mut writer, last_op_changes(&mut source).await).await;
        let mut replica = receiver(&mut anchor, 4).await;
        assert_eq!(deliver(&mut replica, &forged).await, 1);
        assert_eq!(texts(&mut replica, AUTHORS).await, expected);
    });
}

#[test]
fn a_chat_membership_names_a_person_or_the_writers_own_agent() {
    block_on(async {
        let manager_id = guest(0x63).public_key().contact_id();
        let other = guest(0x64).public_key().contact_id();
        let (own_agent, other_agent) = (agent_of(&manager_id), agent_of(&other));
        let mut anchor = chat_anchor(&[
            (&manager_id, "human"),
            (&other, "human"),
            (&own_agent, "ai_agent"),
            (&other_agent, "ai_agent"),
            (AGENT, "ai_agent"),
        ])
        .await;
        let commenting = AccessLevel::CanComment.capabilities();
        let managing = Capabilities::MANAGE_CHANNELS.union(commenting);
        let (_, mut manager) = member(&mut anchor, 0x63, 1, managing).await;
        let (_, mut commenter) = member(&mut anchor, 0x64, 2, commenting).await;

        // A manager adds any person and their own agent, never another person's agent or a
        // device-local one.
        for participant in [&other, &own_agent] {
            manager.exec(&membership_sql(participant)).await;
            assert_eq!(seal(&mut manager).await.denied_changes, 0, "{participant}");
        }
        for participant in [&other_agent, AGENT] {
            manager.exec(&membership_sql(participant)).await;
            assert_eq!(seal(&mut manager).await.denied_changes, 1, "{participant}");
        }

        // A commenter changes no membership, not even to add their own person.
        commenter.exec(&membership_sql(&other)).await;
        assert_eq!(seal(&mut commenter).await.denied_changes, 1);
        assert!(
            denied(&mut commenter)
                .await
                .iter()
                .all(|(table, _)| *table == MEMBERSHIPS_TABLE.0)
        );

        anchor.pull(&mut manager).await;
        anchor.pull(&mut commenter).await;
        let mut expected = vec![other.clone(), own_agent.clone()];
        expected.sort();
        assert_eq!(texts(&mut anchor, MEMBERS).await, expected);
    });
}

#[test]
fn a_chat_mention_never_names_a_device_local_agent() {
    block_on(async {
        let author = guest(0x65).public_key().contact_id();
        let other_agent = agent_of(&guest(0x66).public_key().contact_id());
        let mut anchor = chat_anchor(&[(&author, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut writer) = member(&mut anchor, 0x65, 1, commenting).await;

        // Anyone's published agent may be mentioned, a device-local agent id may not.
        writer
            .exec(&mention_sql(
                &committed("item-a", &author),
                &author,
                &other_agent,
            ))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer
            .exec(&mention_sql(&committed("item-b", &author), &author, AGENT))
            .await;
        assert!(seal(&mut writer).await.denied_changes >= 1);
        anchor.pull(&mut writer).await;
        assert_eq!(texts(&mut anchor, MENTIONS).await, vec![other_agent]);
    });
}

#[test]
fn removing_another_persons_chat_message_needs_manage_channels() {
    block_on(async {
        let author = guest(0x67).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&author, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let managing = Capabilities::MANAGE_CHANNELS.union(commenting);
        let (_, mut writer) = member(&mut anchor, 0x67, 1, commenting).await;
        let item = committed("item-a", &author);
        writer.exec(&message_sql(&item, &author, "human")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let removal = format!(
            "DELETE FROM chat_conversation_items WHERE id = {}",
            quoted(&item)
        );

        // A commenter may not remove it, a channel manager may.
        let (_, mut commenter) = member(&mut anchor, 0x68, 2, commenting).await;
        commenter.exec(&removal).await;
        assert!(seal(&mut commenter).await.denied_changes >= 1);
        anchor.pull(&mut commenter).await;
        assert_eq!(
            texts(&mut anchor, AUTHORS).await,
            vec![format!("{item}:{author}")]
        );
        let (_, mut moderator) = member(&mut anchor, 0x69, 3, managing).await;
        moderator.exec(&removal).await;
        assert_eq!(seal(&mut moderator).await.denied_changes, 0);
        anchor.pull(&mut moderator).await;
        assert_eq!(texts(&mut anchor, AUTHORS).await, Vec::<String>::new());
    });
}

#[test]
fn only_a_member_publishes_their_chat_agents_in_a_space() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let viewing = AccessLevel::CanView.capabilities();
        let (holder, mut replica) = member(&mut anchor, 0x6a, 1, viewing).await;
        let own = holder.public_key().contact_id();
        let other = guest(0x6b).public_key().contact_id();
        let space = replica.ctx.space.to_hex();

        // A member publishes their own agent, never one in another person's name.
        replica
            .exec(&agent_row_sql(&space, &own, &agent_of(&own)))
            .await;
        replica
            .exec(&agent_row_sql(&space, &other, &agent_of(&other)))
            .await;
        let report = seal(&mut replica).await;
        assert_eq!((report.changes, report.denied_changes), (1, 1));
        anchor.pull(&mut replica).await;
        assert_eq!(texts(&mut anchor, PUBLISHED).await, vec![agent_of(&own)]);

        // The table refuses an agent id that names someone other than the row's person.
        assert!(
            !replica
                .try_exec(&agent_row_sql(&space, &own, &agent_of(&other)))
                .await
        );

        // Forged by someone else, the other person's row is held.
        let mut source = forger_source(&mut anchor, 2).await;
        source
            .exec(&agent_row_sql(&space, &other, &agent_of(&other)))
            .await;
        seal(&mut source).await;
        let key = derived_key(AGENT_KEY_PREFIX, &[&space, &other, &agent_of(&other)]).unwrap();
        let change = last_change(&mut source, AGENTS_TABLE, key.as_str()).await;
        let forged = forge_changes(&mut replica, vec![change]).await;
        let mut target = receiver(&mut anchor, 3).await;
        assert_eq!(deliver(&mut target, &forged).await, 1);
        assert_eq!(texts(&mut target, PUBLISHED).await, vec![agent_of(&own)]);
    });
}

#[test]
fn only_an_agents_owner_grants_its_use_in_a_space() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let viewing = AccessLevel::CanView.capabilities();
        let (holder, mut replica) = member(&mut anchor, 0x6d, 1, viewing).await;
        let own = holder.public_key().contact_id();
        let other = guest(0x6e).public_key().contact_id();
        let space = replica.ctx.space.to_hex();

        // A member grants their own agent, never another person's.
        replica
            .exec(&grant_row_sql(&space, &own, &agent_of(&own), &other))
            .await;
        replica
            .exec(&grant_row_sql(&space, &other, &agent_of(&other), &own))
            .await;
        let report = seal(&mut replica).await;
        assert_eq!((report.changes, report.denied_changes), (1, 1));
        anchor.pull(&mut replica).await;
        let granted = format!("{} {other}", agent_of(&own));
        assert_eq!(texts(&mut anchor, GRANTS).await, vec![granted.clone()]);

        // The table refuses a grant of someone else's agent, a grant to the owner, and own.
        assert!(
            !replica
                .try_exec(&grant_row_sql(&space, &own, &agent_of(&other), &other))
                .await
        );
        assert!(
            !replica
                .try_exec(&grant_row_sql(&space, &own, &agent_of(&own), &own))
                .await
        );
        let own_ceiling =
            grant_row_sql(&space, &own, &agent_of(&own), "everyone").replace("'read'", "'own'");
        assert!(!replica.try_exec(&own_ceiling).await);

        // Forged by someone else, the other person's grant is held.
        let mut source = forger_source(&mut anchor, 2).await;
        source
            .exec(&grant_row_sql(
                &space,
                &other,
                &agent_of(&other),
                "everyone",
            ))
            .await;
        seal(&mut source).await;
        let key = derived_key(
            GRANT_KEY_PREFIX,
            &[&space, &other, &agent_of(&other), "everyone"],
        )
        .unwrap();
        let change = last_change(&mut source, GRANTS_TABLE, key.as_str()).await;
        let forged = forge_changes(&mut replica, vec![change]).await;
        let mut target = receiver(&mut anchor, 3).await;
        assert_eq!(deliver(&mut target, &forged).await, 1);
        assert_eq!(texts(&mut target, GRANTS).await, vec![granted]);
    });
}

#[test]
fn a_personal_chat_row_forged_into_a_shared_space_is_held() {
    block_on(async {
        let author = guest(0x6c).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&author, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut writer) = member(&mut anchor, 0x6c, 1, commenting).await;
        let item = committed("item-a", &author);
        writer.exec(&message_sql(&item, &author, "human")).await;
        seal(&mut writer).await;
        anchor.pull(&mut writer).await;

        // The owner's vault seals a work assignment; a member forging it is held.
        let mut source = forger_source(&mut anchor, 2).await;
        source
            .exec(&format!(
                "{agent}
                 INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
                 VALUES ({named}, 'codex', {created}, {created});
                 INSERT INTO chat_reply_threads
                    (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
                 VALUES ({thread}, {conversation}, {item}, {created}, {created}, {created});
                 INSERT INTO chat_work_assignments
                    (id, reply_thread_id, agent_id, triggering_message_item_id,
                     executing_device_id, model_selection_schema_version, model_selection_data,
                     instructions, state, created_at, updated_at)
                 VALUES ('assignment-x', {thread}, {named}, {item}, 'device-1', 1,
                         '{{\"providerManagedModel\":false,\"modelId\":\"first\",\"modelOptions\":[]}}', '', 'queued',
                         {created}, {created});",
                agent = participant_sql(AGENT, "ai_agent"),
                conversation = quoted(CONVERSATION),
                named = quoted(AGENT),
                item = quoted(&item),
                thread = quoted(&thread_of(&item)),
                created = quoted(CREATED),
            ))
            .await;
        seal(&mut source).await;
        let change = last_change(&mut source, ASSIGNMENTS_TABLE, "assignment-x").await;
        let forged = forge_changes(&mut writer, vec![change]).await;
        let mut target = receiver(&mut anchor, 3).await;
        assert_eq!(deliver(&mut target, &forged).await, 1);
        assert_eq!(
            target
                .count("SELECT count(*) FROM chat_work_assignments")
                .await,
            0
        );
    });
}

/// SQL posting message `item` by `author` in [`CONVERSATION`] as the post command writes it:
/// the item in reply thread `thread` when given, the message, its first revision, a mention of
/// `target`, and the conversation's activity.
fn post_sql(item: &str, author: &str, thread: Option<&str>, target: &str, at: &str) -> String {
    let revision = format!("{item}:0");
    let reference = format!("{item}:mention");
    format!(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES ({item}, {conversation}, {thread}, 'message', {order_key}, {at});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ({item}, {author}, {at}, 'Someone');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ({revision}, {item}, '@Someone look', {at});
         INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ({reference}, {revision}, 'participant', '@Someone', '@Someone', 0, 8, 0, {at});
         INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
         VALUES ({reference}, {target});
         UPDATE chat_communication_messages SET current_revision_id = {revision}
         WHERE item_id = {item};
         UPDATE chat_conversations SET last_activity_at = {at}, updated_at = {at}
         WHERE id = {conversation};",
        item = quoted(item),
        conversation = quoted(CONVERSATION),
        thread = thread.map_or_else(|| "NULL".to_string(), quoted),
        order_key = quoted(&rank(at.len() as u32 + item.len() as u32)),
        author = quoted(author),
        revision = quoted(&revision),
        reference = quoted(&reference),
        target = quoted(target),
        at = quoted(at),
    )
}

/// The reply thread under timeline item `root`.
fn thread_of(root: &str) -> String {
    derived_key(REPLY_THREAD_KEY_PREFIX, &[root])
        .unwrap()
        .into_string()
}

/// SQL opening the reply thread under `root` in [`CONVERSATION`].
fn open_thread_sql(root: &str, at: &str) -> String {
    format!(
        "INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ({thread}, {conversation}, {root}, {at}, {at}, {at});",
        thread = quoted(&thread_of(root)),
        conversation = quoted(CONVERSATION),
        root = quoted(root),
        at = quoted(at),
    )
}

/// SQL marking activity in the reply thread under `root`, as a later reply does.
fn bump_thread_sql(root: &str, at: &str) -> String {
    format!(
        "UPDATE chat_reply_threads SET last_activity_at = {at}, updated_at = {at}
         WHERE id = {thread};",
        thread = quoted(&thread_of(root)),
        at = quoted(at),
    )
}

/// SQL saving note `id` in the shared channel from `source` proposed by `proposer`, edited by
/// `editor`.
fn note_sql(id: &str, source: &str, proposer: &str, editor: &str) -> String {
    format!(
        "INSERT INTO chat_channel_notes
            (id, channel_id, source_item_id, proposed_by_participant_id, body,
             edited_by_participant_id, created_at, updated_at)
         VALUES ({id}, 'channel-shared', {source}, {proposer}, 'Remember this', {editor},
                 {created}, {created});",
        id = quoted(id),
        source = quoted(source),
        proposer = quoted(proposer),
        editor = quoted(editor),
        created = quoted(CREATED),
    )
}

/// Operations `to` holds after storing and applying what `from` has and it lacks.
async fn pull_held(to: &mut Replica, from: &mut Replica) -> usize {
    let known = to.stored_vector().await;
    let ops = from.ops_since(&known).await;
    to.receive(&ops).await;
    held(&to.apply_all().await.unwrap())
}

const ITEMS: &str = "SELECT id || ':' || coalesce(reply_thread_id, '') FROM chat_conversation_items
     ORDER BY id";
const NOTES: &str = "SELECT id || ':' || body || ':' || coalesce(edited_by_participant_id, '')
     FROM chat_channel_notes ORDER BY id";

#[test]
fn commenters_post_mention_reply_in_each_others_threads_and_keep_notes() {
    block_on(async {
        let ana = guest(0x80).public_key().contact_id();
        let bob = guest(0x81).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&ana, "human"), (&bob, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut ana_device) = member(&mut anchor, 0x80, 1, commenting).await;
        let (_, mut bob_device) = member(&mut anchor, 0x81, 2, commenting).await;

        let (ana_item, ana_reply, bob_item) = (
            committed("item-ana", &ana),
            committed("item-ana-2", &ana),
            committed("item-bob", &bob),
        );
        ana_device
            .exec(&post_sql(&ana_item, &ana, None, &bob, CREATED))
            .await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);
        assert_eq!(pull_held(&mut bob_device, &mut anchor).await, 0);

        // Bob opens a thread under Ana's message, and Ana replies in it.
        let thread = thread_of(&ana_item);
        bob_device
            .exec(&format!(
                "{}{}",
                open_thread_sql(&ana_item, EDITED),
                post_sql(&bob_item, &bob, Some(&thread), &ana, EDITED)
            ))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut bob_device).await, 0);
        assert_eq!(pull_held(&mut ana_device, &mut anchor).await, 0);
        let later = "2027-01-03T00:00:00.000Z";
        ana_device
            .exec(&format!(
                "{}{}",
                bump_thread_sql(&ana_item, later),
                post_sql(&ana_reply, &ana, Some(&thread), &bob, later)
            ))
            .await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);

        // Bob keeps a note from his message, and Ana edits it.
        assert_eq!(pull_held(&mut bob_device, &mut anchor).await, 0);
        bob_device
            .exec(&note_sql("note-a", &bob_item, &bob, &bob))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut bob_device).await, 0);
        assert_eq!(pull_held(&mut ana_device, &mut anchor).await, 0);
        ana_device
            .exec(&format!(
                "UPDATE chat_channel_notes SET body = 'Remember that',
                    edited_by_participant_id = {ana}, updated_at = {later}
                 WHERE id = 'note-a'",
                ana = quoted(&ana),
                later = quoted(later),
            ))
            .await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);

        let mut fresh = Replica::new(3, SALT).await;
        assert_eq!(pull_held(&mut fresh, &mut anchor).await, 0);
        // Sorted by id, as the query orders them.
        let mut rows = vec![
            (ana_item, String::new()),
            (ana_reply, thread.clone()),
            (bob_item, thread),
        ];
        rows.sort();
        let items: Vec<String> = rows
            .into_iter()
            .map(|(id, reply)| format!("{id}:{reply}"))
            .collect();
        assert_eq!(texts(&mut fresh, ITEMS).await, items);
        assert_eq!(texts(&mut fresh, MENTIONS).await.len(), 3);
        assert_eq!(
            texts(&mut fresh, NOTES).await,
            vec![format!("note-a:Remember that:{ana}")]
        );
    });
}

/// Asserts that `writer` seals none of what `sql` writes, and that the same changes, forged as
/// `writer`'s, are held on a receiver. `index` and the next index name the forging and the
/// receiving installations.
async fn refused_everywhere(anchor: &mut Replica, writer: &mut Replica, sql: &str, index: usize) {
    writer.exec(sql).await;
    assert!(seal(writer).await.denied_changes >= 1, "{sql}");
    anchor.pull(writer).await;
    let mut source = forger_source(anchor, index).await;
    source.exec(sql).await;
    seal(&mut source).await;
    let forged = forge_changes(writer, last_op_changes(&mut source).await).await;
    let mut replica = receiver(anchor, index + 1).await;
    assert_eq!(deliver(&mut replica, &forged).await, 1, "{sql}");
}

/// SQL adding to revision `revision` a reference `reference` of `kind`, followed by `target`.
fn reference_sql(reference: &str, revision: &str, kind: &str, target: &str) -> String {
    format!(
        "INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ({reference}, {revision}, {kind}, '#x', '#x', 0, 2, 5, {created});
         {target}",
        reference = quoted(reference),
        revision = quoted(revision),
        kind = quoted(kind),
        created = quoted(CREATED),
    )
}

/// SQL targeting `reference` at participant `participant`.
fn participant_target_sql(reference: &str, participant: &str) -> String {
    format!(
        "INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
         VALUES ({}, {});",
        quoted(reference),
        quoted(participant)
    )
}

/// SQL targeting `reference` at channel `channel` with conversation `conversation`.
fn channel_target_sql(reference: &str, channel: &str, conversation: &str) -> String {
    format!(
        "INSERT INTO chat_channel_reference_targets
            (reference_id, channel_id, source_conversation_id, destination_conversation_id)
         VALUES ({}, {}, {}, {});",
        quoted(reference),
        quoted(channel),
        quoted(conversation),
        quoted(CONVERSATION)
    )
}

/// The key of the message `person` posts as `item-{name}`.
fn item_of(name: &str, person: &str) -> String {
    committed(&format!("item-{name}"), person)
}

/// An anchor holding Ana's message `item_of("ana", ana)` and the reply thread she opened
/// under it, and the installation of Bob, a commenter who pulled both.
async fn ana_posted(ana: &str, bob: &str) -> (Replica, Replica) {
    let (anchor, _, bob_device) = ana_posted_from(ana, bob).await;
    (anchor, bob_device)
}

/// The anchor of [`ana_posted`] with the installations of Ana and of Bob.
async fn ana_posted_from(ana: &str, bob: &str) -> (Replica, Replica, Replica) {
    let mut anchor = chat_anchor(&[(ana, "human"), (bob, "human")]).await;
    let commenting = AccessLevel::CanComment.capabilities();
    let (_, mut ana_device) = member(&mut anchor, 0x90, 1, commenting).await;
    let (_, mut bob_device) = member(&mut anchor, 0x91, 2, commenting).await;
    let item = item_of("ana", ana);
    ana_device
        .exec(&format!(
            "{}{}",
            post_sql(&item, ana, None, bob, CREATED),
            open_thread_sql(&item, CREATED)
        ))
        .await;
    assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
    assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);
    assert_eq!(pull_held(&mut bob_device, &mut anchor).await, 0);
    (anchor, ana_device, bob_device)
}

/// Ana and Bob, the people [`ana_posted`] admits.
fn ana_and_bob() -> (String, String) {
    (
        guest(0x90).public_key().contact_id(),
        guest(0x91).public_key().contact_id(),
    )
}

#[test]
fn only_the_author_adds_parts_to_a_chat_message() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut bob_device) = ana_posted(&ana, &bob).await;

        // Bob mentions Ana's agent in Ana's revision, appends a revision to her message, and
        // removes her mention.
        // Bob's own rows carry keys committed to him, so the author rule refuses them.
        let item = item_of("ana", &ana);
        let reference = committed("ref-bob", &bob);
        let target = participant_target_sql(&reference, &agent_of(&ana));
        let mention = reference_sql(&reference, &format!("{item}:0"), "participant", &target);
        refused_everywhere(&mut anchor, &mut bob_device, &mention, 10).await;
        let revision = format!(
            "INSERT INTO chat_communication_message_revisions
                (id, message_item_id, normalized_markdown, created_at)
             VALUES ({}, {}, 'Bob was here', '2027-01-05T00:00:00.000Z')",
            quoted(&format!("{}:1", item_of("bob", &bob))),
            quoted(&item)
        );
        refused_everywhere(&mut anchor, &mut bob_device, &revision, 12).await;
        let removal = format!(
            "DELETE FROM chat_message_references WHERE id = {}",
            quoted(&format!("{item}:mention"))
        );
        refused_everywhere(&mut anchor, &mut bob_device, &removal, 14).await;

        assert_eq!(texts(&mut anchor, MENTIONS).await, vec![bob.clone()]);
    });
}

#[test]
fn only_the_author_edits_or_clears_a_chat_message() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut bob_device) = ana_posted(&ana, &bob).await;

        // Bob marks Ana's message edited and clears its current revision; both are hers alone.
        let item = item_of("ana", &ana);
        let edit = format!(
            "UPDATE chat_communication_messages
             SET current_revision_id = NULL, edited_at = '2027-01-05T00:00:00.000Z'
             WHERE item_id = {}",
            quoted(&item)
        );
        refused_everywhere(&mut anchor, &mut bob_device, &edit, 10).await;
        let content = "SELECT coalesce(current_revision_id, '') || ':' || coalesce(edited_at, '')
             FROM chat_communication_messages";
        assert_eq!(
            texts(&mut anchor, content).await,
            vec![format!("{item}:0:")]
        );
    });
}

#[test]
fn only_the_author_deletes_a_chat_message_and_its_revisions() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut ana_device, mut bob_device) = ana_posted_from(&ana, &bob).await;
        let item = item_of("ana", &ana);
        let mark = format!(
            "UPDATE chat_communication_messages SET deleted_at = '2027-01-05T00:00:00.000Z'
             WHERE item_id = {}",
            quoted(&item)
        );
        let clear = format!(
            "DELETE FROM chat_communication_message_revisions WHERE message_item_id = {}",
            quoted(&item)
        );
        let deleted = "SELECT item_id || ':' || coalesce(deleted_at, '')
             FROM chat_communication_messages";
        let revisions = "SELECT id FROM chat_communication_message_revisions";

        // Bob marks Ana's message deleted and removes its revisions; both are hers alone.
        refused_everywhere(&mut anchor, &mut bob_device, &mark, 10).await;
        refused_everywhere(&mut anchor, &mut bob_device, &clear, 12).await;
        assert_eq!(texts(&mut anchor, deleted).await, vec![format!("{item}:")]);
        assert_eq!(
            texts(&mut anchor, revisions).await,
            vec![format!("{item}:0")]
        );

        // Ana deletes her message: it stays as a placeholder with its reply thread, without
        // the revision that held its text and links.
        ana_device.exec(&format!("{mark};{clear}")).await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);
        assert_eq!(
            texts(&mut anchor, deleted).await,
            vec![format!("{item}:2027-01-05T00:00:00.000Z")]
        );
        assert_eq!(texts(&mut anchor, revisions).await, Vec::<String>::new());
        assert_eq!(texts(&mut anchor, MENTIONS).await, Vec::<String>::new());
        assert_eq!(
            texts(&mut anchor, "SELECT root_item_id FROM chat_reply_threads").await,
            vec![item]
        );
    });
}

#[test]
fn a_chat_reference_names_only_rows_of_its_space() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut bob_device) = ana_posted(&ana, &bob).await;
        let post = |item: &str| post_sql(item, &bob, None, &ana, EDITED);

        // A channel of the space may be referenced, an execution environment may not. A
        // channel of another space is covered by the containment tests, since this vault is
        // one space.
        let (first, second) = (item_of("bob", &bob), item_of("bob-3", &bob));
        let (shared_ref, environment_ref) = (
            committed("ref-shared", &bob),
            committed("ref-environment", &bob),
        );
        let shared = channel_target_sql(&shared_ref, "channel-shared", CONVERSATION);
        bob_device
            .exec(&format!(
                "{}{}",
                post(first.as_str()),
                reference_sql(&shared_ref, &format!("{first}:0"), "channel", &shared)
            ))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        bob_device
            .exec(&format!(
                "{}{}",
                post(second.as_str()),
                reference_sql(
                    &environment_ref,
                    &format!("{second}:0"),
                    "execution_environment",
                    ""
                )
            ))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        anchor.pull(&mut bob_device).await;
        let environment = format!(
            "INSERT INTO chat_execution_environment_reference_targets
                (reference_id, execution_environment_id)
             VALUES ({}, 'worktree-local')",
            quoted(&environment_ref)
        );
        refused_everywhere(&mut anchor, &mut bob_device, &environment, 12).await;
    });
}

#[test]
fn a_chat_note_is_proposed_only_in_its_writers_name() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut bob_device) = ana_posted(&ana, &bob).await;

        // Bob keeps a note from Ana's message in his own name, never in hers.
        let item = item_of("ana", &ana);
        bob_device
            .exec(&note_sql("note-own", &item, &bob, &bob))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        let forged = note_sql("note-ana", &item, &ana, &bob);
        refused_everywhere(&mut anchor, &mut bob_device, &forged, 10).await;
    });
}

#[test]
fn only_the_creator_reorders_or_moves_chat_timeline_rows() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut bob_device) = ana_posted(&ana, &bob).await;

        let item = item_of("ana", &ana);
        let reorder = format!(
            "UPDATE chat_conversation_items SET order_key = {}, created_at = {}
             WHERE id = {}",
            quoted(&rank(1)),
            quoted("2026-06-01T00:00:00.000Z"),
            quoted(&item)
        );
        refused_everywhere(&mut anchor, &mut bob_device, &reorder, 10).await;
        let backdate = format!(
            "UPDATE chat_reply_threads SET created_at = '2026-06-01T00:00:00.000Z' WHERE id = {}",
            quoted(&thread_of(&item))
        );
        refused_everywhere(&mut anchor, &mut bob_device, &backdate, 12).await;

        // Marking activity in Ana's thread stays open to every commenter.
        bob_device
            .exec(&bump_thread_sql(&item, "2027-02-01T00:00:00.000Z"))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
    });
}

#[test]
fn channel_agent_instructions_stay_out_of_a_shared_space() {
    block_on(async {
        let manager = guest(0x92).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&manager, "human")]).await;
        let managing = Capabilities::MANAGE_CHANNELS.union(AccessLevel::CanComment.capabilities());
        let (_, mut manager_device) = member(&mut anchor, 0x92, 1, managing).await;

        // A channel manager renames the channel, but its instructions stay personal.
        manager_device
            .exec("UPDATE chat_channels SET name = 'review' WHERE id = 'channel-shared'")
            .await;
        assert_eq!(seal(&mut manager_device).await.denied_changes, 0);
        let instructions = "UPDATE chat_channels SET agent_instructions = 'Use my keys'
             WHERE id = 'channel-shared'";
        refused_everywhere(&mut anchor, &mut manager_device, instructions, 10).await;
    });
}

/// A forged Create of a message under a key that commits to another person is held, though the
/// forger never saw the original, so the creator's message arrives later as written.
#[test]
fn a_chat_message_created_under_another_persons_key_is_held() {
    block_on(async {
        let ana = guest(0x92).public_key().contact_id();
        let bob = guest(0x93).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&ana, "human"), (&bob, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut ana_device) = member(&mut anchor, 0x92, 1, commenting).await;
        let (_, mut bob_device) = member(&mut anchor, 0x93, 2, commenting).await;
        bob_device.pull(&mut anchor).await;
        let own = item_of("bob", &bob);
        bob_device.exec(&message_sql(&own, &bob, "human")).await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut bob_device).await, 0);
        let mut replica = receiver(&mut anchor, 3).await;

        // Ana posts without the others seeing it; Bob forges her item and message in his name.
        let item = item_of("ana", &ana);
        ana_device.exec(&message_sql(&item, &ana, "human")).await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        let created =
            sealed_change(&mut ana_device, ITEMS_TABLE, &item, ChangeAction::Create).await;
        let posted =
            sealed_change(&mut ana_device, MESSAGES_TABLE, &item, ChangeAction::Create).await;
        let posted = test_support::rewritten(
            anchor.engine.manifest().table(MESSAGES_TABLE).unwrap(),
            posted,
            &[("author_participant_id", Field::Text(bob.clone()))],
        );
        let forged = forge_changes(&mut bob_device, vec![created, posted]).await;
        let bobs = vec![format!("{own}:{bob}")];
        for target in [&mut anchor, &mut replica] {
            assert_eq!(deliver(target, &forged).await, 1);
            assert_eq!(texts(target, AUTHORS).await, bobs);
        }

        // Ana's own message then lands as she wrote it.
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);
        assert_eq!(pull_held(&mut replica, &mut anchor).await, 0);
        let mut expected = vec![format!("{own}:{bob}"), format!("{item}:{ana}")];
        expected.sort();
        for target in [&mut anchor, &mut replica] {
            assert_eq!(texts(target, AUTHORS).await, expected);
        }
        assert_eq!(anchor.domain_dump().await, replica.domain_dump().await);
    });
}

#[test]
fn a_commenter_creates_no_chat_channel_or_conversation() {
    block_on(async {
        let author = guest(0x94).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&author, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut commenter) = member(&mut anchor, 0x94, 1, commenting).await;

        // Creating a channel and its conversation needs `manage_channels`, though the writer may
        // comment in every channel of the project.
        let create = format!(
            "INSERT INTO chat_conversations
                (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('conversation-new', {project}, 'channel', {created}, {created}, {created});
             INSERT INTO chat_channels
                (id, project_id, conversation_id, name, created_at, updated_at)
             VALUES ('channel-new', {project}, 'conversation-new', 'side', {created}, {created});",
            project = quoted(PROJECT),
            created = quoted(CREATED),
        );
        refused_everywhere(&mut anchor, &mut commenter, &create, 10).await;
        assert_eq!(
            texts(&mut anchor, "SELECT id FROM chat_channels ORDER BY id").await,
            vec!["channel-shared".to_string()]
        );
    });
}

#[test]
fn a_grantee_raises_no_ceiling_on_the_owners_grant() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (owner, mut owner_device) = member(&mut anchor, 0x95, 1, commenting).await;
        let (grantee, mut grantee_device) = member(&mut anchor, 0x96, 2, commenting).await;
        let (owner, grantee) = (
            owner.public_key().contact_id(),
            grantee.public_key().contact_id(),
        );
        let space = owner_device.ctx.space.to_hex();
        owner_device
            .exec(&grant_row_sql(&space, &owner, &agent_of(&owner), &grantee))
            .await;
        assert_eq!(seal(&mut owner_device).await.denied_changes, 0);
        anchor.pull(&mut owner_device).await;
        grantee_device.pull(&mut anchor).await;

        // Only the agent's owner writes its grants, so the grantee cannot widen the ceiling.
        let widen = format!(
            "UPDATE collaboration_agent_grants SET ceiling = 'ask' WHERE agent_id = {}",
            quoted(&agent_of(&owner))
        );
        refused_everywhere(&mut anchor, &mut grantee_device, &widen, 10).await;
        let ceilings = "SELECT grantee || ' ' || ceiling FROM collaboration_agent_grants";
        assert_eq!(
            texts(&mut anchor, ceilings).await,
            vec![format!("{grantee} read")]
        );
    });
}

#[test]
fn a_work_assignment_for_another_persons_published_agent_is_held() {
    block_on(async {
        let author = guest(0x97).public_key().contact_id();
        let published = agent_of(&guest(0x98).public_key().contact_id());
        let mut anchor = chat_anchor(&[(&author, "human"), (&published, "ai_agent")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut writer) = member(&mut anchor, 0x97, 1, commenting).await;
        let item = committed("item-a", &author);
        writer.exec(&mention_sql(&item, &author, &published)).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;

        // The writer mentions another person's published agent, but only the owner's vault
        // runs it: a work assignment never enters a shared space, so a forged one is held.
        let mut source = forger_source(&mut anchor, 2).await;
        source
            .exec(&format!(
                "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
                 VALUES ({agent}, 'codex', {created}, {created});
                 INSERT INTO chat_reply_threads
                    (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
                 VALUES ({thread}, {conversation}, {item}, {created}, {created}, {created});
                 INSERT INTO chat_work_assignments
                    (id, reply_thread_id, agent_id, triggering_message_item_id,
                     executing_device_id, model_selection_schema_version, model_selection_data,
                     instructions, state, created_at, updated_at)
                 VALUES ('assignment-y', {thread}, {agent}, {item}, 'device-1', 1,
                         '{{\"providerManagedModel\":false,\"modelId\":\"first\",\"modelOptions\":[]}}', '', 'queued',
                         {created}, {created});",
                agent = quoted(&published),
                conversation = quoted(CONVERSATION),
                item = quoted(&item),
                thread = quoted(&thread_of(&item)),
                created = quoted(CREATED),
            ))
            .await;
        seal(&mut source).await;
        let change = last_change(&mut source, ASSIGNMENTS_TABLE, "assignment-y").await;
        let forged = forge_changes(&mut writer, vec![change]).await;
        let mut target = receiver(&mut anchor, 3).await;
        assert_eq!(deliver(&mut target, &forged).await, 1);
        assert_eq!(
            target
                .count("SELECT count(*) FROM chat_work_assignments")
                .await,
            0
        );
        assert_eq!(texts(&mut target, MENTIONS).await, vec![published]);
    });
}

/// SQL adding `person`'s `emoji` reaction to message `item`, under its derived key.
fn reaction_sql(item: &str, person: &str, emoji: &str) -> String {
    let key = derived_key(REACTION_KEY_PREFIX, &[item, person, emoji]).unwrap();
    format!(
        "INSERT INTO chat_message_reactions
            (message_item_id, person_id, emoji, sync_key, created_at)
         VALUES ({}, {}, {}, {}, {});",
        quoted(item),
        quoted(person),
        quoted(emoji),
        quoted(key.as_str()),
        quoted(CREATED)
    )
}

#[test]
fn each_person_adds_and_removes_only_their_own_reactions() {
    block_on(async {
        let (ana, bob) = ana_and_bob();
        let (mut anchor, mut ana_device, mut bob_device) = ana_posted_from(&ana, &bob).await;
        let item = item_of("ana", &ana);
        let reactions = "SELECT person_id || ':' || emoji FROM chat_message_reactions
             ORDER BY person_id, emoji";

        // Ana and Bob each react to Ana's message as themselves.
        ana_device
            .exec(&reaction_sql(&item, &ana, "emoji:👍"))
            .await;
        assert_eq!(seal(&mut ana_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut ana_device).await, 0);
        assert_eq!(pull_held(&mut bob_device, &mut anchor).await, 0);
        bob_device
            .exec(&reaction_sql(&item, &bob, "emoji:🎉"))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        assert_eq!(pull_held(&mut anchor, &mut bob_device).await, 0);

        // Bob reacts in Ana's name and removes her reaction; both are hers alone.
        refused_everywhere(
            &mut anchor,
            &mut bob_device,
            &reaction_sql(&item, &ana, "emoji:🎉"),
            10,
        )
        .await;
        let removal = format!(
            "DELETE FROM chat_message_reactions WHERE person_id = {}",
            quoted(&ana)
        );
        refused_everywhere(&mut anchor, &mut bob_device, &removal, 12).await;

        let mut expected = vec![format!("{ana}:emoji:👍"), format!("{bob}:emoji:🎉")];
        expected.sort();
        assert_eq!(texts(&mut anchor, reactions).await, expected);
    });
}
