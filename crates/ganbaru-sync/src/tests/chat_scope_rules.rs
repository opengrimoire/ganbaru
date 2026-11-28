//! Chat channel and conversation projects. The project is fixed at creation for every writer, so
//! no update files either under a project or takes it out of one. In a space hung from a channel
//! only the owner creates either, a member filing one under a project is refused for the project
//! the space does not carry and one filing it under none for the root it leaves to the owner,
//! while a project space judges the same creates by capability alone.

use ganbaru_sync_contracts::{
    Capabilities, Change, ChangeAction, Field, GroupId, GroupValue, RowKey, ScopeKind, TableId,
    Value,
};

use super::block_on;
use super::notes_scope_rules::{judged_under, root};
use super::people::guest;
use super::projects::{PROJECT, project_sql};
use super::replica::{Replica, quoted};
use super::write_rules::{CONVERSATION, SALT, conversation_sql, last_change};
use crate::Engine;
use crate::enforce::{ANCHORED, ROOT_CREATE, SpaceRoots};
use crate::manifest::vault::chat::{
    CHANNELS_TABLE, CONVERSATIONS_TABLE, channel_group, conversation_group,
};

/// The channel of [`CONVERSATION`].
const CHANNEL: &str = "channel-shared";
const CREATED: &str = "2026-01-01T00:00:00.000Z";

/// SQL creating conversation `conversation` with its channel `channel`, filed under `project`,
/// a quoted key or `NULL`.
fn channel_sql(conversation: &str, channel: &str, project: &str) -> String {
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ({conversation}, {project}, 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ({channel}, {project}, {conversation}, 'other', {created}, {created});",
        conversation = quoted(conversation),
        channel = quoted(channel),
        created = quoted(CREATED),
    )
}

/// The anchor holding the shared channel on the project, sealed.
async fn fixture() -> Replica {
    let mut anchor = Replica::anchor(0, SALT).await;
    anchor
        .exec(&format!("{}{}", project_sql(), conversation_sql()))
        .await;
    anchor.seal().await.unwrap();
    anchor
}

/// A Write of the `project` group of row `row` of `table` filing it under `project`.
fn project_write(table: TableId, row: &str, group: GroupId, project: Field) -> Change {
    Change {
        table,
        row: RowKey::new(row).unwrap(),
        action: ChangeAction::Write,
        groups: vec![GroupValue::new(
            table,
            group,
            Value::new(vec![project]).unwrap(),
        )],
        replaced_by: None,
        cause: None,
    }
}

#[test]
fn no_writer_rewrites_the_project_of_a_channel_or_conversation() {
    block_on(async {
        let mut anchor = fixture().await;
        let engine = Engine::vault();
        for project in [Field::Null, Field::Text(PROJECT.to_string())] {
            for (table, row, group) in [
                (
                    CONVERSATIONS_TABLE,
                    CONVERSATION,
                    conversation_group::PROJECT,
                ),
                (CHANNELS_TABLE, CHANNEL, channel_group::PROJECT),
            ] {
                let write = project_write(table, row, group, project.clone());
                assert_eq!(
                    crate::validate::change(&engine, &write),
                    Err("immutable group write"),
                    "{write:?}"
                );
            }
        }
        for table in ["chat_conversations", "chat_channels"] {
            let unfiled = anchor
                .try_exec(&format!("UPDATE {table} SET project_id = NULL;"))
                .await;
            assert!(!unfiled, "a local write keeps the {table} project");
        }
    });
}

#[test]
fn a_channel_space_leaves_channel_and_conversation_creates_to_its_owner() {
    block_on(async {
        let mut anchor = fixture().await;
        anchor
            .exec(&channel_sql(
                "conversation-filed",
                "channel-filed",
                &quoted(PROJECT),
            ))
            .await;
        anchor.seal().await.unwrap();
        let filed_conversation =
            last_change(&mut anchor, CONVERSATIONS_TABLE, "conversation-filed").await;
        let filed_channel = last_change(&mut anchor, CHANNELS_TABLE, "channel-filed").await;
        anchor
            .exec(&channel_sql("conversation-loose", "channel-loose", "NULL"))
            .await;
        anchor.seal().await.unwrap();
        let loose_conversation =
            last_change(&mut anchor, CONVERSATIONS_TABLE, "conversation-loose").await;
        let loose_channel = last_change(&mut anchor, CHANNELS_TABLE, "channel-loose").await;
        let member = guest(0x88).public_key();
        let filed: [&Change; 2] = [&filed_conversation, &filed_channel];
        let loose: [&Change; 2] = [&loose_conversation, &loose_channel];

        root(&mut anchor, "chat_channel", CHANNEL).await;
        let channel_roots = SpaceRoots::hung_from(ScopeKind::ChatChannel, CHANNEL);
        for change in filed {
            assert_eq!(
                judged_under(
                    &mut anchor,
                    member,
                    Capabilities::ALL,
                    channel_roots.clone(),
                    change
                )
                .await,
                Some(ANCHORED),
                "{change:?}"
            );
        }
        for change in loose {
            assert_eq!(
                judged_under(
                    &mut anchor,
                    member,
                    Capabilities::ALL,
                    channel_roots.clone(),
                    change
                )
                .await,
                Some(ROOT_CREATE),
                "{change:?}"
            );
        }

        anchor.exec("DELETE FROM sync_scopes;").await;
        root(&mut anchor, "project", PROJECT).await;
        let project_roots = SpaceRoots::hung_from(ScopeKind::Project, PROJECT);
        for change in filed.into_iter().chain(loose) {
            assert_eq!(
                judged_under(
                    &mut anchor,
                    member,
                    Capabilities::ALL,
                    project_roots.clone(),
                    change
                )
                .await,
                None,
                "{change:?}"
            );
        }
    });
}
