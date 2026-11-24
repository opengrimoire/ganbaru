//! Write rules at apply and seal: a change its writer's person lacks the capability for, an
//! author column naming someone else, a rewrite of another person's comment, and a change of
//! another person's row are held on every replica that receives them, which converge; an
//! honest writer drops what the rules deny at seal and records it for recovery, an unknown
//! capability bit grants nothing, and `can` answers what a device holds.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, Change, ChangeAction, Content, Envelope, TableId, derived_key,
};

use super::block_on;
use super::notes::{CREATED, EDITED, PAGE, page_sql};
use super::people::{admit, guest, join, propose};
use super::projects::{project_sql, task_sql};
use super::replica::{
    Identity, Replica, anchor_device_key, device_key, forge_change, person, quoted, sealed_change,
};
use crate::manifest::scopes::Capability;
use crate::manifest::vault::notes::{COMMENTS_TABLE, REACTION_KEY_PREFIX, REACTIONS_TABLE};
use crate::manifest::vault::projects::TASKS_TABLE;
use crate::{ApplyReport, SealReport, SpaceRecovery};

const SALT: u64 = 631;
const THREAD: &str = "thread-a";

/// A person admitted with `capabilities` and the installation of their device `index`, which
/// holds the anchor's log.
async fn member(
    anchor: &mut Replica,
    seed: u8,
    index: usize,
    capabilities: Capabilities,
) -> (PersonKeyPair, Replica) {
    let holder = guest(seed);
    let owner = anchor_device_key(&person());
    propose(
        anchor,
        &owner,
        admit(&holder.public_key(), capabilities, None),
    )
    .await
    .unwrap();
    let device = format!("guest-{seed}.desktop");
    join(anchor, &holder, &device, index).await;
    let mut replica = Replica::new(index, SALT).await;
    replica.identity = Identity::new([seed; 32], &device_key(&holder, index), &device, None);
    replica.device_id = device;
    replica.pull(anchor).await;
    (holder, replica)
}

/// Operations held across `reports`.
fn held(reports: &[ApplyReport]) -> usize {
    reports.iter().map(|report| report.held).sum()
}

/// Stores `forged` on `replica` and applies it, returning how many operations it held.
async fn deliver(replica: &mut Replica, forged: &[u8]) -> usize {
    replica.receive(&[forged.to_vec()]).await;
    let reports = replica.apply_all().await.unwrap();
    held(&reports)
}

async fn seal(replica: &mut Replica) -> SealReport {
    replica.seal().await.unwrap()
}

/// The denied edits `replica` lists for recovery, as table and row key.
async fn denied(replica: &mut Replica) -> Vec<(u16, String)> {
    replica
        .engine
        .space_recoveries(&mut replica.conn)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|entry| match entry {
            SpaceRecovery::DeniedEdit { table, row_key, .. } => Some((table.0, row_key)),
            _ => None,
        })
        .collect()
}

/// SQL adding comment `id` by `author` to the thread.
fn comment_sql(id: &str, author: &str, content: &str) -> String {
    format!(
        "INSERT INTO notes_comments
             (id, thread_id, rich_text, plain_text, created_by, created_time, last_edited_time)
         VALUES ({id}, {thread}, '[]', {plain}, {author}, {created}, {created});",
        id = quoted(id),
        thread = quoted(THREAD),
        plain = quoted(content),
        author = quoted(author),
        created = quoted(CREATED),
    )
}

/// SQL editing the body of comment `id`.
fn edit_sql(id: &str, content: &str) -> String {
    format!(
        "UPDATE notes_comments SET plain_text = {plain}, last_edited_time = {edited}
         WHERE id = {id};",
        id = quoted(id),
        plain = quoted(content),
        edited = quoted(EDITED),
    )
}

fn reaction_key(comment: &str, author: &str) -> String {
    derived_key(REACTION_KEY_PREFIX, &[comment, author, "+1"])
        .unwrap()
        .as_str()
        .to_owned()
}

/// SQL adding the `+1` reaction of `author` to comment `comment`.
fn reaction_sql(comment: &str, author: &str) -> String {
    format!(
        "INSERT INTO notes_comment_reactions (comment_id, created_by, emoji, sync_key, created_time)
         VALUES ({comment}, {author}, '+1', {key}, {created});",
        comment = quoted(comment),
        author = quoted(author),
        key = quoted(&reaction_key(comment, author)),
        created = quoted(CREATED),
    )
}

/// The page with a thread on its first block, sealed by the owner.
async fn commented_page(anchor: &mut Replica) {
    anchor
        .exec(&format!(
            "{page}
             INSERT INTO notes_comment_threads
                 (id, page_id, parent_type, parent_block_id, created_time, last_edited_time)
             VALUES ({thread}, {page_id}, 'block_id', 'block-a', {created}, {created});",
            page = page_sql(),
            thread = quoted(THREAD),
            page_id = quoted(PAGE),
            created = quoted(CREATED),
        ))
        .await;
    seal(anchor).await;
}

async fn texts(replica: &mut Replica, sql: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut replica.conn)
        .await
        .unwrap()
}

/// The latest change `replica` sealed for the row `key` of `table`, whatever its action.
async fn last_change(replica: &mut Replica, table: TableId, key: &str) -> Change {
    let mut found = None;
    for action in [
        ChangeAction::Create,
        ChangeAction::Write,
        ChangeAction::Tombstone,
    ] {
        let ops = replica.own_ops().await;
        let position = ops.iter().rposition(|bytes| {
            matches!(
                Envelope::decode(bytes).unwrap().operation().unwrap().content,
                Content::Changes(changes) if changes.iter().any(|change| {
                    change.table == table && change.row.as_str() == key && change.action == action
                })
            )
        });
        if let Some(position) = position
            && found.as_ref().is_none_or(|(at, _)| position > *at)
        {
            found = Some((position, sealed_change(replica, table, key, action).await));
        }
    }
    found.expect("the row has a sealed change").1
}

/// An owner installation of the shared vault that never shares, holding what `source` holds,
/// so changes it seals are what a modified client would forge. The owner is exempt from the
/// write rules in the personal space, so it seals anything.
async fn forger_source(source: &mut Replica, index: usize) -> Replica {
    let mut replica = Replica::new(index, SALT).await;
    replica.pull(source).await;
    replica
}

#[test]
fn a_change_its_person_lacks_the_capability_for_is_held_on_every_replica() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        anchor
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "First", 1)
            ))
            .await;
        seal(&mut anchor).await;
        let viewing = AccessLevel::CanView.capabilities();
        let (_, mut viewer) = member(&mut anchor, 0x71, 1, viewing).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (_, mut commenter) = member(&mut anchor, 0x72, 2, commenting).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // Honest writers drop what the rules deny and list it, so their chains stay applicable.
        let rename = "UPDATE project_tasks SET title = 'Renamed' WHERE id = 'task-a'";
        for replica in [&mut viewer, &mut commenter] {
            replica.exec(rename).await;
            let report = seal(replica).await;
            assert_eq!((report.changes, report.denied_changes), (0, 1));
            assert_eq!(
                denied(replica).await,
                vec![(TASKS_TABLE.0, "task-a".to_string())]
            );
        }

        // A modified client carries the edits anyway: every receiver holds them.
        let mut source = forger_source(&mut anchor, 4).await;
        source.exec(rename).await;
        source.exec(&task_sql("task-b", "Second", 2)).await;
        seal(&mut source).await;
        let write = last_change(&mut source, TASKS_TABLE, "task-a").await;
        let create = last_change(&mut source, TASKS_TABLE, "task-b").await;
        assert_eq!(create.action, ChangeAction::Create);
        let forged = [
            forge_change(&mut viewer, write).await,
            forge_change(&mut commenter, create).await,
        ];
        for receiver in [&mut anchor, &mut follower] {
            receiver.pull(&mut viewer).await;
            receiver.pull(&mut commenter).await;
        }
        for forged in &forged {
            assert_eq!(deliver(&mut anchor, forged).await, 1);
            assert_eq!(deliver(&mut follower, forged).await, 1);
        }
        let titles = "SELECT id || ':' || title FROM project_tasks ORDER BY id";
        assert_eq!(texts(&mut anchor, titles).await, vec!["task-a:First"]);
        assert_eq!(texts(&mut follower, titles).await, vec!["task-a:First"]);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn an_author_column_names_its_writer_and_only_the_author_rewrites_it() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (author, mut writer) = member(&mut anchor, 0x73, 1, commenting).await;
        let editing = AccessLevel::CanEdit.capabilities();
        let (editor, mut other) = member(&mut anchor, 0x74, 2, editing).await;
        let author_id = author.public_key().contact_id();
        let editor_id = editor.public_key().contact_id();

        // The author comments and edits their own comment; nothing is denied.
        writer
            .exec(&comment_sql("comment-a", &author_id, "mine"))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer.exec(&edit_sql("comment-a", "mine, edited")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        other.pull(&mut anchor).await;
        let body = "SELECT plain_text FROM notes_comments WHERE id = 'comment-a'";
        assert_eq!(texts(&mut anchor, body).await, vec!["mine, edited"]);

        // An editor's honest seal never carries a rewrite of someone else's comment.
        other.exec(&edit_sql("comment-a", "rewritten")).await;
        assert_eq!(seal(&mut other).await.denied_changes, 1);
        other
            .exec(&comment_sql("comment-x", &editor_id, "theirs"))
            .await;
        assert_eq!(seal(&mut other).await.denied_changes, 0);
        anchor.pull(&mut other).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // A rewrite by the editor and a comment by the author naming the editor are held.
        let mut source = forger_source(&mut anchor, 4).await;
        source.exec(&edit_sql("comment-a", "rewritten")).await;
        source
            .exec(&comment_sql("comment-b", &editor_id, "forged"))
            .await;
        seal(&mut source).await;
        let rewrite = last_change(&mut source, COMMENTS_TABLE, "comment-a").await;
        let impersonation = last_change(&mut source, COMMENTS_TABLE, "comment-b").await;
        let forged = [
            forge_change(&mut other, rewrite).await,
            forge_change(&mut writer, impersonation).await,
        ];
        for forged in &forged {
            assert_eq!(deliver(&mut anchor, forged).await, 1);
            assert_eq!(deliver(&mut follower, forged).await, 1);
        }
        let comments = "SELECT id || ':' || plain_text FROM notes_comments ORDER BY id";
        let expected = vec!["comment-a:mine, edited", "comment-x:theirs"];
        assert_eq!(texts(&mut anchor, comments).await, expected);
        assert_eq!(texts(&mut follower, comments).await, expected);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn a_person_bound_row_changes_only_by_its_person() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let (first, mut reactor) = member(&mut anchor, 0x75, 1, Capabilities::COMMENT).await;
        let (second, mut other) = member(&mut anchor, 0x76, 2, Capabilities::COMMENT).await;
        let first_id = first.public_key().contact_id();
        let second_id = second.public_key().contact_id();
        reactor
            .exec(&comment_sql("comment-a", &first_id, "hello"))
            .await;
        reactor.exec(&reaction_sql("comment-a", &first_id)).await;
        assert_eq!(seal(&mut reactor).await.denied_changes, 0);
        anchor.pull(&mut reactor).await;
        other.pull(&mut anchor).await;
        other.exec(&reaction_sql("comment-a", &second_id)).await;
        assert_eq!(seal(&mut other).await.denied_changes, 0);
        anchor.pull(&mut other).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // Removing someone else's reaction is denied at seal.
        let first_key = reaction_key("comment-a", &first_id);
        let remove = format!(
            "DELETE FROM notes_comment_reactions WHERE sync_key = {}",
            quoted(&first_key)
        );
        other.exec(&remove).await;
        assert_eq!(seal(&mut other).await.denied_changes, 1);

        // Forged, the removal and a reaction in someone else's name are held.
        let mut source = forger_source(&mut anchor, 4).await;
        source.exec(&remove).await;
        let third = guest(0x79).public_key().contact_id();
        source.exec(&reaction_sql("comment-a", &third)).await;
        seal(&mut source).await;
        let removal = last_change(&mut source, REACTIONS_TABLE, &first_key).await;
        let foreign = reaction_key("comment-a", &third);
        let foreign = last_change(&mut source, REACTIONS_TABLE, &foreign).await;
        let forged = [
            forge_change(&mut other, removal).await,
            forge_change(&mut reactor, foreign).await,
        ];
        for forged in &forged {
            assert_eq!(deliver(&mut anchor, forged).await, 1);
            assert_eq!(deliver(&mut follower, forged).await, 1);
        }
        let reactions = "SELECT created_by FROM notes_comment_reactions ORDER BY created_by";
        let mut expected = vec![first_id, second_id];
        expected.sort();
        assert_eq!(texts(&mut anchor, reactions).await, expected);
        assert_eq!(texts(&mut follower, reactions).await, expected);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn an_unknown_capability_bit_grants_nothing() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let unknown = Capabilities::from_bits(1 << 20);
        let (holder, mut replica) = member(&mut anchor, 0x77, 1, unknown).await;
        let id = holder.public_key().contact_id();
        replica.exec(&comment_sql("comment-a", &id, "hello")).await;
        let report = seal(&mut replica).await;
        assert_eq!((report.changes, report.denied_changes), (0, 1));
        let space = replica.ctx.space;
        let device = replica.device_id.clone();
        for capability in [
            Capability::Comment,
            Capability::EditNotes,
            Capability::ManageSpace,
        ] {
            assert!(
                !replica
                    .engine
                    .can(&mut replica.conn, space, &device, capability)
                    .await
                    .unwrap()
            );
        }
    });
}

#[test]
fn can_answers_what_the_device_holds_at_the_selected_revision() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let (_, mut replica) =
            member(&mut anchor, 0x78, 1, AccessLevel::CanComment.capabilities()).await;
        let space = replica.ctx.space;
        let device = replica.device_id.clone();
        let can = async |replica: &mut Replica, device: &str, capability| {
            replica
                .engine
                .can(&mut replica.conn, space, device, capability)
                .await
                .unwrap()
        };
        assert!(can(&mut replica, &device, Capability::Comment).await);
        assert!(!can(&mut replica, &device, Capability::EditNotes).await);
        assert!(!can(&mut replica, "unknown.desktop", Capability::Comment).await);
        let owner = anchor.device_id.clone();
        assert!(can(&mut anchor, &owner, Capability::ManageSpace).await);
    });
}
