//! Chat channel and conversation roots judged in a shared space that holds no project: only the
//! owner files either under a project or takes it out of one, and anyone with the capability
//! creates them under none, while a project space judges the same writes by capability alone.

use ganbaru_sync_contracts::{Capabilities, Change};

use super::block_on;
use super::notes_scope_rules::{judged_with, root, sealed};
use super::people::guest;
use super::projects::{PROJECT, project_sql};
use super::replica::{Replica, quoted};
use super::write_rules::{CONVERSATION, SALT, conversation_sql};
use crate::enforce::ANCHORED;
use crate::manifest::vault::chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE};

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

#[test]
fn only_the_owner_files_a_channel_or_conversation_under_a_project_through_a_space_without_one() {
    block_on(async {
        let mut anchor = fixture().await;
        let unfile_channel = sealed(
            &mut anchor,
            &format!(
                "UPDATE chat_channels SET project_id = NULL WHERE id = {};",
                quoted(CHANNEL)
            ),
            CHANNELS_TABLE,
            CHANNEL,
        )
        .await;
        let unfile_conversation = sealed(
            &mut anchor,
            &format!(
                "UPDATE chat_conversations SET project_id = NULL WHERE id = {};",
                quoted(CONVERSATION)
            ),
            CONVERSATIONS_TABLE,
            CONVERSATION,
        )
        .await;
        anchor
            .exec(&channel_sql(
                "conversation-filed",
                "channel-filed",
                &quoted(PROJECT),
            ))
            .await;
        anchor.seal().await.unwrap();
        let filed_conversation =
            super::write_rules::last_change(&mut anchor, CONVERSATIONS_TABLE, "conversation-filed")
                .await;
        let filed_channel =
            super::write_rules::last_change(&mut anchor, CHANNELS_TABLE, "channel-filed").await;
        anchor
            .exec(&channel_sql("conversation-loose", "channel-loose", "NULL"))
            .await;
        anchor.seal().await.unwrap();
        let loose_conversation =
            super::write_rules::last_change(&mut anchor, CONVERSATIONS_TABLE, "conversation-loose")
                .await;
        let loose_channel =
            super::write_rules::last_change(&mut anchor, CHANNELS_TABLE, "channel-loose").await;
        let member = guest(0x88).public_key();
        let anchored: [&Change; 4] = [
            &unfile_channel,
            &unfile_conversation,
            &filed_conversation,
            &filed_channel,
        ];
        let loose: [&Change; 2] = [&loose_conversation, &loose_channel];

        root(&mut anchor, "chat_channel", CHANNEL).await;
        for change in anchored {
            assert_eq!(
                judged_with(&mut anchor, member, Capabilities::ALL, change).await,
                Some(ANCHORED),
                "{change:?}"
            );
        }
        for change in loose {
            assert_eq!(
                judged_with(&mut anchor, member, Capabilities::ALL, change).await,
                None,
                "{change:?}"
            );
        }

        anchor.exec("DELETE FROM sync_scopes;").await;
        root(&mut anchor, "project", PROJECT).await;
        for change in anchored.into_iter().chain(loose) {
            assert_eq!(
                judged_with(&mut anchor, member, Capabilities::ALL, change).await,
                None,
                "{change:?}"
            );
        }
    });
}
