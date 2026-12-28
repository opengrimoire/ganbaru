//! The page reader equals the reference reader on every message, and a page costs the same
//! number of statements however many messages it holds.

use super::reference;
use super::*;
use crate::benchmark::seeded_vault::{SeedOptions, SeedProfile, seeded_database};
use crate::chat::tests::attention::{
    SEEDED_AT, SeedAssignment, seed_agent, seed_assignment, seed_channel, seed_reply_thread,
};
use crate::chat::tests::repository::pool_with_thread;
use crate::first_use_contracts::SqlTrace;

const LOCAL: &str = ganbaru_db::test_support::TEST_LOCAL_PARTICIPANT_ID;
const AGENT: &str = "participant:reader-agent";
const CHANNEL: &str = "channel:reader";
const CONVERSATION: &str = "conversation:channel:reader";

fn item(id: &str) -> ChatConversationItemId {
    ChatConversationItemId::new(id).unwrap()
}

/// Asserts that one read of `item_ids` equals the reference read of each, and returns it.
pub(in crate::chat::organization) async fn assert_page_matches_reference(
    pool: &SqlitePool,
    item_ids: &[ChatConversationItemId],
) -> Vec<ChatMessageRead> {
    let page = read_messages(pool, item_ids, &mut SharedAuthors::default())
        .await
        .unwrap();
    assert_eq!(page.len(), item_ids.len());
    for (item_id, read) in item_ids.iter().zip(&page) {
        let alone = reference::read_message_with(pool, item_id, &mut SharedAuthors::default())
            .await
            .unwrap();
        assert_eq!(*read, alone, "{}", item_id.as_str());
    }
    page
}

/// Writes message `id` by `author` with one revision per text, the last of them current.
async fn seed_message(
    pool: &SqlitePool,
    id: &str,
    thread_id: Option<&str>,
    author: Option<&str>,
    order_key: &str,
    texts: &[&str],
) {
    sqlx::query(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES (?, ?, ?, 'message', ?, ?)",
    )
    .bind(id)
    .bind(CONVERSATION)
    .bind(thread_id)
    .bind(order_key)
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, current_revision_id,
             edited_at, created_at)
         VALUES (?, ?, 'Label', ?, ?, ?)",
    )
    .bind(id)
    .bind(author)
    .bind(format!("{id}.{}", texts.len()))
    .bind((texts.len() > 1).then_some(SEEDED_AT))
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    for (index, text) in texts.iter().enumerate() {
        sqlx::query(
            "INSERT INTO chat_communication_message_revisions
                (id, message_item_id, normalized_markdown, created_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(format!("{id}.{}", index + 1))
        .bind(id)
        .bind(text)
        .bind(SEEDED_AT)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Writes the reply thread `thread_id` under `root`, with one reply per entry of `authors`.
async fn seed_replies(pool: &SqlitePool, thread_id: &str, root: &str, authors: &[Option<&str>]) {
    sqlx::query(
        "INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?4)",
    )
    .bind(thread_id)
    .bind(CONVERSATION)
    .bind(root)
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    for (index, author) in authors.iter().enumerate() {
        let id = format!("{thread_id}.{index}");
        let order_key = format!("a{}", index + 1);
        seed_message(pool, &id, Some(thread_id), *author, &order_key, &["reply"]).await;
    }
}

/// Writes one reference of each kind on the revision `revision_id`, plus links to a channel, a
/// task, and a page this device does not hold, an archived task, a trashed page, and mentions of
/// an agent and a person without a row here.
async fn seed_references(pool: &SqlitePool, revision_id: &str) {
    sqlx::raw_sql(AssertSqlSafe(format!(
        "INSERT INTO project_sections (id, project_id, name, order_key)
         VALUES ('section:reader', 'project-chat', 'Work', 'a1');
         INSERT INTO project_statuses (id, project_id, name, category, order_key)
         VALUES ('status:reader', 'project-chat', 'Open', 'not_started', 'a1');
         INSERT INTO project_tasks
            (id, project_id, section_id, status_id, title, section_order_key,
             status_order_key, archived_at)
         VALUES ('task:open', 'project-chat', 'section:reader', 'status:reader', 'Open task',
                 'a1', 'a1', NULL),
                ('task:archived', 'project-chat', 'section:reader', 'status:reader', 'Archived',
                 'a2', 'a2', '{SEEDED_AT}');
         INSERT INTO notes_pages (id, project_id, title, in_trash, trashed_time)
         VALUES ('page:open', 'project-chat', 'Open page', 0, NULL),
                ('page:trashed', 'project-chat', 'Trashed', 1, '{SEEDED_AT}');"
    )))
    .execute(pool)
    .await
    .unwrap();
    let conversation = format!("'{CONVERSATION}', '{CONVERSATION}'");
    let targets = [
        (
            "participant",
            "participant",
            "participant_id",
            format!("'{AGENT}'"),
        ),
        (
            "participant",
            "participant",
            "participant_id",
            "'participant:gone'".into(),
        ),
        (
            "participant",
            "participant",
            "participant_id",
            "'person:Gone'".into(),
        ),
        (
            "channel",
            "channel",
            "channel_id, source_conversation_id, destination_conversation_id",
            format!("'{CHANNEL}', {conversation}"),
        ),
        (
            "channel",
            "channel",
            "channel_id, source_conversation_id, destination_conversation_id",
            format!("'channel:gone', {conversation}"),
        ),
        (
            "working_folder",
            "working_folder",
            "working_folder_id",
            "'folder:one'".into(),
        ),
        (
            "workspace_path",
            "workspace_path",
            "working_folder_id, path_kind, relative_path",
            "'folder:two', 'file', 'src/main.rs'".into(),
        ),
        (
            "workspace_path",
            "workspace_path",
            "working_folder_id, path_kind, relative_path",
            "'folder:two', 'folder', 'src'".into(),
        ),
        ("task", "task", "task_id", "'task:open'".into()),
        ("task", "task", "task_id", "'task:archived'".into()),
        ("task", "task", "task_id", "'task:gone'".into()),
        ("notes_page", "notes_page", "page_id", "'page:open'".into()),
        (
            "notes_page",
            "notes_page",
            "page_id",
            "'page:trashed'".into(),
        ),
        ("notes_page", "notes_page", "page_id", "'page:gone'".into()),
        (
            "execution_environment",
            "execution_environment",
            "execution_environment_id",
            "'environment:one'".into(),
        ),
    ];
    // Ordinals run against the insertion order, so a read in stored order would differ.
    for (index, (kind, table, columns, values)) in targets.iter().enumerate() {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO chat_message_references
                (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
                 start_offset, end_offset, ordinal, created_at)
             VALUES ('{revision_id}.ref{index}', '{revision_id}', '{kind}', 'label{index}',
                     '#label{index}', {index}, {index} + 1, {}, '{SEEDED_AT}');
             INSERT INTO chat_{table}_reference_targets (reference_id, {columns})
             VALUES ('{revision_id}.ref{index}', {values});",
            targets.len() - index
        )))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn seed_attachments(pool: &SqlitePool, revision_id: &str, attachment_ids: &[&str]) {
    for (ordinal, attachment_id) in attachment_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO chat_communication_attachment_references
                (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
                 original_display_name, mime_type, byte_size, sha256)
             VALUES (?, ?, ?, 'folder:one', 'image', 'shot.png', 'image/png', 1, ?)",
        )
        .bind(revision_id)
        .bind(i64::try_from(ordinal).unwrap())
        .bind(attachment_id)
        .bind("0".repeat(64))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn seed_reaction(pool: &SqlitePool, item_id: &str, person: &str, emoji: &str, at: &str) {
    sqlx::query(
        "INSERT INTO chat_message_reactions (message_item_id, person_id, emoji, sync_key, created_at)
         VALUES (?1, ?2, ?3, ?1 || ?3 || substr(?2, 1, 12), ?4)",
    )
    .bind(item_id)
    .bind(person)
    .bind(emoji)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
}

/// A channel holding one message per way a message can read differently, and their item ids.
async fn rich_channel(pool: &SqlitePool) -> Vec<ChatConversationItemId> {
    seed_agent(pool, AGENT, "Reader agent").await;
    for name in ["second", "third", "fourth"] {
        seed_agent(pool, &format!("participant:{name}"), name).await;
    }
    seed_channel(pool, "project-chat", CHANNEL, "reader", false).await;
    seed_message(pool, "item:plain", None, Some(LOCAL), "b01", &["plain"]).await;
    seed_message(
        pool,
        "item:edited",
        None,
        Some(LOCAL),
        "b02",
        &["one", "two", "three"],
    )
    .await;
    seed_message(pool, "item:linked", None, Some(AGENT), "b03", &["links"]).await;
    seed_references(pool, "item:linked.1").await;
    seed_attachments(pool, "item:linked.1", &["attachment:z", "attachment:a"]).await;
    seed_attachments(pool, "item:edited.1", &["attachment:older"]).await;
    for (person, emoji, at) in [
        (LOCAL, "+1", "2026-10-20T12:00:03.000Z"),
        ("person:B", "heart", "2026-10-20T12:00:02.000Z"),
        ("person:C", "+1", "2026-10-20T12:00:01.000Z"),
    ] {
        seed_reaction(pool, "item:linked", person, emoji, at).await;
    }
    seed_message(pool, "item:authorless", None, None, "b04", &["who"]).await;
    seed_message(pool, "item:deleted", None, Some(LOCAL), "b05", &["gone"]).await;
    seed_attachments(pool, "item:deleted.1", &["attachment:gone"]).await;
    seed_reaction(pool, "item:deleted", LOCAL, "+1", SEEDED_AT).await;
    seed_replies(
        pool,
        "thread:deleted",
        "item:deleted",
        &[Some(AGENT), Some(LOCAL)],
    )
    .await;
    sqlx::query(
        "UPDATE chat_communication_messages SET deleted_at = ?
         WHERE item_id IN ('item:deleted', 'thread:deleted.0')",
    )
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    let authors = [
        Some(AGENT),
        Some("participant:second"),
        None,
        Some("participant:third"),
        Some("participant:fourth"),
    ];
    seed_replies(pool, "thread:many", "item:plain", &authors).await;
    seed_replies(pool, "thread:own", "item:edited", &[Some(LOCAL)]).await;

    // A thread whose newest work settled while older work waits, and one whose work failed.
    for (thread, works) in [
        (
            "thread:waiting",
            [("work:1", "ready_for_review"), ("work:2", "completed")],
        ),
        (
            "thread:failed",
            [("work:3", "completed"), ("work:4", "failed")],
        ),
    ] {
        seed_reply_thread(pool, CONVERSATION, thread).await;
        for (minutes, (id, state)) in (1_i64..).zip(works) {
            seed_assignment(
                pool,
                &SeedAssignment::new(id, thread, AGENT, state, minutes),
            )
            .await;
        }
        sqlx::query(
            "INSERT INTO chat_communication_message_revisions
                (id, message_item_id, normalized_markdown, created_at)
             VALUES (?, ?, 'work', ?)",
        )
        .bind(format!("item:root:{thread}.1"))
        .bind(format!("item:root:{thread}"))
        .bind(SEEDED_AT)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE chat_communication_messages SET current_revision_id = item_id || '.1'
             WHERE item_id = ?",
        )
        .bind(format!("item:root:{thread}"))
        .execute(pool)
        .await
        .unwrap();
    }
    [
        "item:deleted",
        "item:linked",
        "thread:many.2",
        "item:plain",
        "item:root:thread:waiting",
        "item:edited",
        "thread:deleted.0",
        "item:authorless",
        "item:root:thread:failed",
    ]
    .map(item)
    .to_vec()
}

#[tokio::test]
async fn a_page_reads_every_message_as_on_its_own() {
    let pool = pool_with_thread().await;
    let item_ids = rich_channel(&pool).await;

    let page = assert_page_matches_reference(&pool, &item_ids).await;

    let read = |id: &str| {
        page.iter()
            .find(|read| read.item_id.as_str() == id)
            .unwrap()
    };
    let linked = read("item:linked");
    assert_eq!(linked.references.len(), 15);
    let titles = linked
        .reference_targets
        .iter()
        .filter_map(|target| target.title.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(linked.reference_targets.len(), 8);
    assert_eq!(titles, ["Open page", "Open task", "reader"]);
    let reactions = linked
        .reactions
        .iter()
        .map(|reaction| (reaction.value.as_str(), reaction.people.len()))
        .collect::<Vec<_>>();
    assert_eq!(reactions, [("+1", 2), ("heart", 1)]);
    let attachments = linked.attachment_ids.iter().map(ChatAttachmentId::as_str);
    assert_eq!(
        attachments.collect::<Vec<_>>(),
        ["attachment:z", "attachment:a"]
    );
    assert_eq!(read("item:edited").revision, 3);
    let deleted = read("item:deleted");
    assert_eq!((deleted.revision, deleted.attachment_ids.len()), (0, 0));
    assert_eq!(deleted.reactions.len(), 0);
    assert_eq!(deleted.reply_thread.as_ref().unwrap().reply_count, 1);
    let many = read("item:plain").reply_thread.as_ref().unwrap();
    assert_eq!((many.reply_count, many.unread), (5, true));
    assert_eq!(many.participants.len(), 3);
    let waiting = read("item:root:thread:waiting")
        .reply_thread
        .as_ref()
        .unwrap();
    assert_eq!(
        waiting.work_state,
        Some(ChatWorkAssignmentState::ReadyForReview)
    );
    for thread in [
        "thread:many",
        "thread:deleted",
        "thread:own",
        "thread:failed",
    ] {
        let thread = ChatReplyThreadId::new(thread).unwrap();
        assert_eq!(
            read_reply_thread_summary(&pool, &thread).await.unwrap(),
            reference::read_reply_thread_summary(&pool, &thread)
                .await
                .unwrap()
        );
    }
}

#[tokio::test]
async fn a_message_this_device_cannot_show_fails_its_page() {
    let pool = pool_with_thread().await;
    let item_ids = rich_channel(&pool).await;
    let mut authors = SharedAuthors::default();
    let missing = [item_ids[1].clone(), item("item:missing")];
    let error = read_messages(&pool, &missing, &mut authors)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::NotFound);

    seed_message(&pool, "item:unheld", None, Some(LOCAL), "b11", &["text"]).await;
    sqlx::query("DELETE FROM chat_communication_message_revisions WHERE id = 'item:unheld.1'")
        .execute(&pool)
        .await
        .unwrap();
    let error = read_messages(&pool, &[item("item:unheld")], &mut authors)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::NotFound);

    seed_message(
        &pool,
        "item:untargeted",
        None,
        Some(LOCAL),
        "b12",
        &["text"],
    )
    .await;
    sqlx::query(
        "INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ('reference:untargeted', 'item:untargeted.1', 'task', 'x', '#x', 0, 2, 0, ?)",
    )
    .bind(SEEDED_AT)
    .execute(&pool)
    .await
    .unwrap();
    let error = read_messages(&pool, &[item("item:untargeted")], &mut authors)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Persistence);
}

/// The newest `limit` root messages of every conversation of the seeded vault, and its replies.
async fn seeded_item_ids(pool: &SqlitePool, limit: i64) -> Vec<Vec<ChatConversationItemId>> {
    let mut pages: std::collections::BTreeMap<String, Vec<ChatConversationItemId>> =
        std::collections::BTreeMap::new();
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT scope, id FROM (
             SELECT coalesce(item.reply_thread_id, item.conversation_id) AS scope, item.id,
                    ROW_NUMBER() OVER (
                        PARTITION BY coalesce(item.reply_thread_id, item.conversation_id)
                        ORDER BY item.order_key DESC, item.id DESC
                    ) AS place
             FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             WHERE item.item_kind = 'message'
         ) WHERE place <= ? ORDER BY scope, place",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .unwrap();
    for (scope, id) in rows {
        pages.entry(scope).or_default().push(item(&id));
    }
    pages.into_values().collect()
}

#[tokio::test]
async fn the_seeded_vault_reads_every_page_as_its_messages_alone() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = crate::runtime::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();
    let pages = seeded_item_ids(&pool, 50).await;
    let mut threads = 0;
    for page in &pages {
        let reads = assert_page_matches_reference(&pool, page).await;
        threads += reads
            .iter()
            .filter(|read| read.reply_thread.is_some())
            .count();
    }
    assert!(threads > 0, "the seeded vault has reply threads");
    pool.close().await;
}

#[tokio::test]
async fn a_page_runs_one_read_per_kind_of_child() {
    let pool = pool_with_thread().await;
    let item_ids = rich_channel(&pool).await;
    for index in 0..40 {
        let id = format!("item:more{index}");
        seed_message(
            &pool,
            &id,
            None,
            Some(AGENT),
            &format!("c{}", index + 100),
            &["more"],
        )
        .await;
    }
    let mut many = item_ids.clone();
    many.extend((0..40).map(|index| item(&format!("item:more{index}"))));
    let mut counts = Vec::new();
    for page in [&item_ids, &many] {
        let trace = SqlTrace::start(&pool).await;
        read_messages(&pool, page, &mut SharedAuthors::default())
            .await
            .unwrap();
        counts.push(trace.finish().await.statements.len());
    }
    assert_eq!(counts[0], counts[1]);
    assert!(counts[1] <= 10, "{} statements", counts[1]);
}
