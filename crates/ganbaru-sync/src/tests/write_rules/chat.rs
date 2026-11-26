//! Chat write rules with hostile writers: a message speaks for its writer or one of the
//! writer's published agents, a membership names a person or the writer's own agent, a mention
//! never names a device-local agent, removing another person's message needs
//! `manage_channels`, only a member writes their published agents, and a personal Chat row
//! never enters a shared space.

use ganbaru_sync_contracts::chat_agents::published_agent_key;
use ganbaru_sync_contracts::{AccessLevel, Capabilities, derived_key};

use super::super::block_on;
use super::super::notes::CREATED;
use super::super::people::guest;
use super::super::projects::project_sql;
use super::super::replica::{Replica, forge_changes, quoted, rank};
use super::{
    AGENT, AUTHORS, CONVERSATION, SALT, conversation_sql, deliver, denied, forger_source,
    last_change, last_op_changes, member, message_sql, participant_sql, receiver, seal, texts,
};
use crate::manifest::vault::chat::{
    ASSIGNMENTS_TABLE, MEMBERSHIP_KEY_PREFIX, MEMBERSHIPS_TABLE, REPLY_THREAD_KEY_PREFIX,
};
use crate::manifest::vault::collaboration::{AGENT_KEY_PREFIX, AGENTS_TABLE};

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
        "INSERT INTO collab_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES ({space}, {person}, {agent}, 'Helper', 200, 'Codex', {key});",
        space = quoted(space),
        person = quoted(person),
        agent = quoted(agent),
        key = quoted(key.as_str()),
    )
}

const MEMBERS: &str = "SELECT participant_id FROM chat_conversation_memberships
     ORDER BY participant_id";
const MENTIONS: &str = "SELECT participant_id FROM chat_participant_reference_targets
     ORDER BY participant_id";
const PUBLISHED: &str = "SELECT agent_id FROM collab_space_agents ORDER BY agent_id";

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

        // The writer's own published agent may post; the agent of someone else may not.
        writer
            .exec(&message_sql("item-a", &own_agent, "ai_agent"))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer
            .exec(&message_sql("item-b", &other_agent, "ai_agent"))
            .await;
        assert!(seal(&mut writer).await.denied_changes >= 1);
        anchor.pull(&mut writer).await;
        let expected = vec![format!("item-a:{own_agent}")];
        assert_eq!(texts(&mut anchor, AUTHORS).await, expected);

        // Forged, a message in another person's agent's name is held.
        let mut source = forger_source(&mut anchor, 3).await;
        source
            .exec(&message_sql("item-c", &other_agent, "ai_agent"))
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
            .exec(&mention_sql("item-a", &author, &other_agent))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer.exec(&mention_sql("item-b", &author, AGENT)).await;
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
        writer.exec(&message_sql("item-a", &author, "human")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let removal = "DELETE FROM chat_conversation_items WHERE id = 'item-a'";

        // A commenter may not remove it, a channel manager may.
        let (_, mut commenter) = member(&mut anchor, 0x68, 2, commenting).await;
        commenter.exec(removal).await;
        assert!(seal(&mut commenter).await.denied_changes >= 1);
        anchor.pull(&mut commenter).await;
        assert_eq!(
            texts(&mut anchor, AUTHORS).await,
            vec![format!("item-a:{author}")]
        );
        let (_, mut moderator) = member(&mut anchor, 0x69, 3, managing).await;
        moderator.exec(removal).await;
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
fn a_personal_chat_row_forged_into_a_shared_space_is_held() {
    block_on(async {
        let author = guest(0x6c).public_key().contact_id();
        let mut anchor = chat_anchor(&[(&author, "human")]).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut writer) = member(&mut anchor, 0x6c, 1, commenting).await;
        writer.exec(&message_sql("item-a", &author, "human")).await;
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
                 VALUES ({thread}, {conversation}, 'item-a', {created}, {created}, {created});
                 INSERT INTO chat_work_assignments
                    (id, reply_thread_id, agent_id, triggering_message_item_id,
                     executing_device_id, model_selection_schema_version, model_selection_data,
                     instructions, state, created_at, updated_at)
                 VALUES ('assignment-x', {thread}, {named}, 'item-a', 'device-1', 1,
                         '{{\"providerManagedModel\":false,\"modelId\":\"first\",\"modelOptions\":[]}}', '', 'queued',
                         {created}, {created});",
                agent = participant_sql(AGENT, "ai_agent"),
                conversation = quoted(CONVERSATION),
                named = quoted(AGENT),
                thread = quoted(&derived_key(REPLY_THREAD_KEY_PREFIX, &["item-a"]).unwrap().into_string()),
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
