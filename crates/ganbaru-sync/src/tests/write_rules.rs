//! Write rules at apply and seal: a change its writer's person lacks the capability for, an
//! author column naming someone else, a rewrite of another person's comment, and a change of
//! another person's row are held on every replica that receives them, which converge; a
//! deletion follows its parent's only when the parent is a real parent the writer may delete,
//! deleting a row other people's rows hang from needs moderation,
//! a message keeps the person who created it whoever writes its author column later, a row in
//! an agent's name is denied, an honest writer drops what the rules deny at seal together with
//! what depends on it and records them for recovery, an unknown capability bit grants nothing,
//! only a manager writes the scope context, and `can` answers what a device holds.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::bounds::MAX_OPERATIONS_PER_CHAIN;
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, Cause, Change, ChangeAction, Content, Envelope, RowKey, TableId,
    derived_key,
};

use super::authorization::{seal_after, view};
use super::block_on;
use super::exclusion::late_changes;
use super::groups::reseal_chain;
use super::notes::{BLOCK_B, CREATED, EDITED, PAGE, page_sql};
use super::people::{access, admit, device_named, guest, join, propose, remove_person};
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{
    Identity, Replica, anchor_device_key, committed, device_key, forge_change, forge_changes,
    owner_id, person, quoted, rank, sealed_change,
};
use super::seal_firewall::{Shared, row_space};
use crate::apply::MAX_CASCADE_LOOKAHEAD;
use crate::manifest::scopes::Capability;
use crate::manifest::vault::chat::{
    ITEMS_TABLE, MESSAGES_TABLE, REPLY_THREAD_KEY_PREFIX, REPLY_THREADS_TABLE,
};
use crate::manifest::vault::collaboration::{
    MEMBER_KEY_PREFIX, MEMBERS_TABLE, SCOPE_CONTEXT_KEY_PREFIX, SCOPE_CONTEXT_TABLE,
};
use crate::manifest::vault::notes::{
    BLOCKS_TABLE, COMMENTS_TABLE, PAGES_TABLE, REACTION_KEY_PREFIX, REACTIONS_TABLE, THREADS_TABLE,
};
use crate::manifest::vault::projects::{PROJECTS_TABLE, TASKS_TABLE};
use crate::{ApplyReport, SealReport, SpaceRecovery};

mod chat;
mod notes;
mod projects;

pub(super) const SALT: u64 = 631;

/// The key of the thread the owner starts in [`commented_page`].
fn thread() -> String {
    committed("thread-a", &owner_id())
}

/// A person admitted with `capabilities` and the installation of their device `index`, which
/// holds the anchor's log.
pub(super) async fn member(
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
    let label = format!("guest-{seed}.desktop");
    join(anchor, &holder, &label, index).await;
    let device = device_named(&label);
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
pub(super) async fn deliver(replica: &mut Replica, forged: &[u8]) -> usize {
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
    comment_on(&thread(), id, author, content)
}

/// SQL adding comment `id` by `author` to `thread`.
fn comment_on(thread: &str, id: &str, author: &str, content: &str) -> String {
    format!(
        "INSERT INTO notes_comments
             (id, thread_id, rich_text, plain_text, created_by, created_time, last_edited_time)
         VALUES ({id}, {thread}, '[]', {plain}, {author}, {created}, {created});",
        id = quoted(id),
        thread = quoted(thread),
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
            thread = quoted(&thread()),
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
pub(super) async fn last_change(replica: &mut Replica, table: TableId, key: &str) -> Change {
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
pub(super) async fn forger_source(source: &mut Replica, index: usize) -> Replica {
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
        let mine = committed("comment-a", &author_id);
        let theirs = committed("comment-x", &editor_id);
        // The author creates the impersonating comment, so its key commits to the author.
        let impersonating = committed("comment-b", &author_id);

        // The author comments and edits their own comment; nothing is denied.
        writer.exec(&comment_sql(&mine, &author_id, "mine")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        writer.exec(&edit_sql(&mine, "mine, edited")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        other.pull(&mut anchor).await;
        let body = format!(
            "SELECT plain_text FROM notes_comments WHERE id = {}",
            quoted(&mine)
        );
        assert_eq!(texts(&mut anchor, &body).await, vec!["mine, edited"]);

        // An editor's honest seal never carries a rewrite of someone else's comment.
        other.exec(&edit_sql(&mine, "rewritten")).await;
        assert_eq!(seal(&mut other).await.denied_changes, 1);
        other
            .exec(&comment_sql(&theirs, &editor_id, "theirs"))
            .await;
        assert_eq!(seal(&mut other).await.denied_changes, 0);
        anchor.pull(&mut other).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // A rewrite by the editor and a comment by the author naming the editor are held.
        let mut source = forger_source(&mut anchor, 4).await;
        source.exec(&edit_sql(&mine, "rewritten")).await;
        source
            .exec(&comment_sql(&impersonating, &editor_id, "forged"))
            .await;
        seal(&mut source).await;
        let rewrite = last_change(&mut source, COMMENTS_TABLE, &mine).await;
        let impersonation = last_change(&mut source, COMMENTS_TABLE, &impersonating).await;
        let forged = [
            forge_change(&mut other, rewrite).await,
            forge_change(&mut writer, impersonation).await,
        ];
        for forged in &forged {
            assert_eq!(deliver(&mut anchor, forged).await, 1);
            assert_eq!(deliver(&mut follower, forged).await, 1);
        }
        let comments = "SELECT id || ':' || plain_text FROM notes_comments ORDER BY id";
        let mut expected = vec![format!("{mine}:mine, edited"), format!("{theirs}:theirs")];
        expected.sort();
        assert_eq!(texts(&mut anchor, comments).await, expected);
        assert_eq!(texts(&mut follower, comments).await, expected);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn a_reaction_changes_only_by_its_author() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let (first, mut reactor) = member(&mut anchor, 0x75, 1, Capabilities::COMMENT).await;
        let (second, mut other) = member(&mut anchor, 0x76, 2, Capabilities::COMMENT).await;
        let first_id = first.public_key().contact_id();
        let second_id = second.public_key().contact_id();
        let comment = committed("comment-a", &first_id);
        reactor
            .exec(&comment_sql(&comment, &first_id, "hello"))
            .await;
        reactor.exec(&reaction_sql(&comment, &first_id)).await;
        assert_eq!(seal(&mut reactor).await.denied_changes, 0);
        anchor.pull(&mut reactor).await;
        other.pull(&mut anchor).await;
        other.exec(&reaction_sql(&comment, &second_id)).await;
        assert_eq!(seal(&mut other).await.denied_changes, 0);
        anchor.pull(&mut other).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // Removing someone else's reaction is denied at seal.
        let first_key = reaction_key(&comment, &first_id);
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
        source.exec(&reaction_sql(&comment, &third)).await;
        seal(&mut source).await;
        let removal = last_change(&mut source, REACTIONS_TABLE, &first_key).await;
        let foreign = reaction_key(&comment, &third);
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
        replica
            .exec(&comment_sql(&committed("comment-a", &id), &id, "hello"))
            .await;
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

/// SQL adding the directory row of `person` in the space with id `space`.
fn member_row_sql(space: &str, person: &str, name: &str) -> String {
    let key = derived_key(MEMBER_KEY_PREFIX, &[space, person]).unwrap();
    format!(
        "INSERT INTO collaboration_space_members (space_id, person_id, name, hue, sync_key)
         VALUES ({space}, {person}, {name}, 12, {key});",
        space = quoted(space),
        person = quoted(person),
        name = quoted(name),
        key = quoted(key.as_str()),
    )
}

/// A member row sealed during a first admission is admitted on a replica that applies it before
/// the person is removed and readmitted and on one that projects the removal and readmission
/// first: both judge it at the revision it was sealed under.
#[test]
fn a_member_row_sealed_before_a_readmission_is_admitted_in_either_apply_order() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT + 2).await;
        let (holder, mut replica) = member(&mut anchor, 0x7e, 1, Capabilities::NONE).await;
        let own = holder.public_key().contact_id();
        let space = replica.ctx.space.to_hex();
        replica.exec(&member_row_sql(&space, &own, "Ana")).await;
        assert_eq!(seal(&mut replica).await.changes, 1);
        let published = "SELECT count(*) FROM collaboration_space_members WHERE name = 'Ana'";

        // Applied before the removal and readmission are sequenced.
        anchor.pull(&mut replica).await;
        assert_eq!(anchor.count(published).await, 1);

        let owner = anchor_device_key(&person());
        let key = holder.public_key();
        propose(&mut anchor, &owner, remove_person(&key))
            .await
            .unwrap();
        propose(
            &mut anchor,
            &owner,
            admit(&key, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();

        // Applied by a replica that projects the removal and readmission first.
        let (_, mut later) = member(&mut anchor, 0x7f, 2, Capabilities::NONE).await;
        assert_eq!(later.count(published).await, 1);
        assert!(denied(&mut later).await.is_empty());
        assert_eq!(anchor.count(published).await, 1);
    });
}

#[test]
fn a_member_row_is_written_only_by_its_member_whatever_their_access() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let (holder, mut replica) =
            member(&mut anchor, 0x7a, 1, AccessLevel::CanView.capabilities()).await;
        let own = holder.public_key().contact_id();
        let other = guest(0x7b).public_key().contact_id();
        let space = replica.ctx.space.to_hex();

        // A view-only member publishes their own row but not another person's.
        replica.exec(&member_row_sql(&space, &own, "Ana")).await;
        replica.exec(&member_row_sql(&space, &other, "Bea")).await;
        let report = seal(&mut replica).await;
        assert_eq!((report.changes, report.denied_changes), (1, 1));

        // The published contact card follows the same rule: the member's own card seals, while a
        // card written into another person's row is denied.
        let third = guest(0x7c).public_key().contact_id();
        replica
            .exec(&format!(
                "UPDATE collaboration_space_members SET card = 'GANB-b3du' WHERE person_id = {own};
                 {other_row}
                 UPDATE collaboration_space_members SET card = 'GANB-b3du' WHERE person_id = {third};",
                own = quoted(&own),
                third = quoted(&third),
                other_row = member_row_sql(&space, &third, "Cai"),
            ))
            .await;
        let report = seal(&mut replica).await;
        assert_eq!((report.changes, report.denied_changes), (1, 1));

        // Only a person who was admitted passes the member check at all.
        let device = replica.device_id.clone();
        let target = replica.ctx.space;
        assert!(
            replica
                .engine
                .can(&mut replica.conn, target, &device, Capability::Member)
                .await
                .unwrap()
        );
        assert!(
            !replica
                .engine
                .can(
                    &mut replica.conn,
                    target,
                    "unknown.desktop",
                    Capability::Member
                )
                .await
                .unwrap()
        );
    });
}

/// A vault without a scope root or a shared space keeps the open path for its personal rows,
/// though the manifest has a table that names its space, while a member row naming a space the
/// vault does not hold is resolved and never seals into the personal space. Holding a shared
/// space closes the open path.
#[test]
fn a_personal_vault_stays_open_and_never_seals_a_member_row_of_another_space() {
    block_on(async {
        let mut replica = Replica::anchor(0, SALT + 1).await;
        assert!(crate::scope::all_personal(&mut replica.conn).await.unwrap());

        let foreign = "00112233445566778899aabbccddeeff";
        let own = person().public_key().contact_id();
        let key = derived_key(MEMBER_KEY_PREFIX, &[foreign, own.as_str()]).unwrap();
        replica.exec(&project_sql()).await;
        replica.exec(&member_row_sql(foreign, &own, "Ana")).await;
        let report = seal(&mut replica).await;
        assert!(report.invalid_rows.is_empty());
        assert_eq!(report.other_space_rows, 1);
        let personal = replica.ctx.space;
        assert_eq!(
            row_space(&mut replica, PROJECTS_TABLE, PROJECT).await,
            Some(personal)
        );
        assert_eq!(
            row_space(&mut replica, MEMBERS_TABLE, key.as_str()).await,
            None
        );

        Shared::found(&mut replica, "project-member-rows", 0x7c).await;
        assert!(!crate::scope::all_personal(&mut replica.conn).await.unwrap());
    });
}

fn context_key(space: &str, position: u8) -> String {
    derived_key(SCOPE_CONTEXT_KEY_PREFIX, &[space, &position.to_string()])
        .unwrap()
        .as_str()
        .to_owned()
}

/// SQL adding the scope context row of `space` at `position`.
fn context_sql(space: &str, position: u8, title: &str) -> String {
    format!(
        "INSERT INTO collaboration_scope_context (space_id, position, kind, title, icon, color, sync_key)
         VALUES ({space}, {position}, 'project', {title}, 'folder', 4, {key});",
        space = quoted(space),
        title = quoted(title),
        key = quoted(&context_key(space, position)),
    )
}

const CONTEXT_TITLES: &str = "SELECT position || ':' || title FROM collaboration_scope_context
     ORDER BY position";

/// A manager's scope context rows live in the space they name and reach every member, while a
/// member without `manage_space` neither seals a context row nor gets a forged one, or a forged
/// deletion of one, past any receiver.
#[test]
fn only_a_manager_writes_the_scope_context_and_its_rows_converge() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let space = anchor.ctx.space.to_hex();
        anchor.exec(&context_sql(&space, 0, "Launch")).await;
        assert_eq!(seal(&mut anchor).await.changes, 1);
        let key = context_key(&space, 0);
        assert_eq!(
            row_space(&mut anchor, SCOPE_CONTEXT_TABLE, &key).await,
            Some(anchor.ctx.space)
        );

        let editing = AccessLevel::CanEdit.capabilities();
        assert!(!editing.grants(Capabilities::MANAGE_SPACE));
        let (_, mut editor) = member(&mut anchor, 0x81, 1, editing).await;
        let mut follower = Replica::new(2, SALT).await;
        follower.pull(&mut anchor).await;
        for replica in [&mut editor, &mut follower] {
            assert_eq!(texts(replica, CONTEXT_TITLES).await, vec!["0:Launch"]);
            assert_eq!(
                row_space(replica, SCOPE_CONTEXT_TABLE, &key).await,
                Some(anchor.ctx.space)
            );
        }

        // An honest member without the capability drops a create, a rename, and a deletion.
        editor.exec(&context_sql(&space, 1, "Program")).await;
        let report = seal(&mut editor).await;
        assert_eq!((report.changes, report.denied_changes), (0, 1));
        editor
            .exec("UPDATE collaboration_scope_context SET title = 'Renamed' WHERE position = 0")
            .await;
        assert_eq!(seal(&mut editor).await.denied_changes, 1);
        editor
            .exec("DELETE FROM collaboration_scope_context WHERE position = 0")
            .await;
        assert_eq!(seal(&mut editor).await.denied_changes, 1);

        // A modified client carries them anyway: every receiver holds them.
        let mut source = forger_source(&mut anchor, 3).await;
        source.exec(&context_sql(&space, 1, "Program")).await;
        source
            .exec("DELETE FROM collaboration_scope_context WHERE position = 0")
            .await;
        seal(&mut source).await;
        let create = last_change(&mut source, SCOPE_CONTEXT_TABLE, &context_key(&space, 1)).await;
        let deletion = last_change(&mut source, SCOPE_CONTEXT_TABLE, &key).await;
        assert_eq!(create.action, ChangeAction::Create);
        assert_eq!(
            deletion.action,
            ChangeAction::Write,
            "a derived-key row clears existence"
        );
        let forged = forge_changes(&mut editor, vec![create, deletion]).await;
        for receiver in [&mut anchor, &mut follower] {
            receiver.pull(&mut editor).await;
            assert_eq!(deliver(receiver, &forged).await, 1);
        }
        assert_eq!(texts(&mut anchor, CONTEXT_TITLES).await, vec!["0:Launch"]);
        assert_eq!(texts(&mut follower, CONTEXT_TITLES).await, vec!["0:Launch"]);

        // The manager's rename reaches the member.
        anchor
            .exec("UPDATE collaboration_scope_context SET title = 'Launch 2' WHERE position = 0")
            .await;
        assert_eq!(seal(&mut anchor).await.changes, 1);
        follower.pull(&mut anchor).await;
        assert_eq!(
            texts(&mut follower, CONTEXT_TITLES).await,
            vec!["0:Launch 2"]
        );
    });
}

/// `change` claiming to follow the deletion of row `key` of `table`.
fn caused(mut change: Change, table: TableId, key: &str) -> Change {
    change.cause = Some(Cause {
        table,
        row: RowKey::new(key).unwrap(),
    });
    change
}

/// The changes of the last operation `replica` sealed.
async fn last_op_changes(replica: &mut Replica) -> Vec<Change> {
    let ops = replica.own_ops().await;
    match Envelope::decode(ops.last().unwrap())
        .unwrap()
        .operation()
        .unwrap()
        .content
    {
        Content::Changes(changes) => changes,
        _ => panic!("the last operation carries changes"),
    }
}

/// A fresh owner installation holding what `anchor` holds, to receive one forged operation.
async fn receiver(anchor: &mut Replica, index: usize) -> Replica {
    let mut replica = Replica::new(index, SALT).await;
    replica.pull(anchor).await;
    replica
}

const COMMENT_IDS: &str = "SELECT id FROM notes_comments ORDER BY id";

#[test]
fn a_deletion_follows_only_a_real_parent_the_writer_may_delete() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (author, mut writer) = member(&mut anchor, 0x7a, 1, commenting).await;
        let (forger, mut other) = member(&mut anchor, 0x7b, 2, commenting).await;
        let viewing = AccessLevel::CanView.capabilities();
        let (viewing_person, mut viewer) = member(&mut anchor, 0x7c, 3, viewing).await;
        // The viewer's honest seal carries nothing but starts its chain.
        let viewer_id = viewing_person.public_key().contact_id();
        viewer
            .exec(&comment_sql(
                &committed("comment-v", &viewer_id),
                &viewer_id,
                "denied",
            ))
            .await;
        assert_eq!(seal(&mut viewer).await.denied_changes, 1);
        assert!(!viewer.own_ops().await.is_empty());
        anchor.pull(&mut viewer).await;
        let author_id = author.public_key().contact_id();
        let forger_id = forger.public_key().contact_id();
        let mine = committed("comment-a", &author_id);
        let theirs = committed("comment-b", &forger_id);
        writer.exec(&comment_sql(&mine, &author_id, "mine")).await;
        seal(&mut writer).await;
        anchor.pull(&mut writer).await;
        other.pull(&mut anchor).await;
        other
            .exec(&comment_sql(&theirs, &forger_id, "theirs"))
            .await;
        seal(&mut other).await;
        anchor.pull(&mut other).await;
        // An old deletion of a row that is no parent of the comments.
        anchor
            .exec(&format!(
                "DELETE FROM notes_blocks WHERE id = {}",
                quoted(BLOCK_B)
            ))
            .await;
        seal(&mut anchor).await;
        for replica in [&mut writer, &mut other, &mut viewer] {
            replica.pull(&mut anchor).await;
        }

        // Real tombstones, sealed by owner installations that never share.
        let mut direct = forger_source(&mut anchor, 4).await;
        direct
            .exec(&format!(
                "DELETE FROM notes_comments WHERE id IN ({}, {})",
                quoted(&mine),
                quoted(&theirs)
            ))
            .await;
        seal(&mut direct).await;
        let comment_a = last_change(&mut direct, COMMENTS_TABLE, &mine).await;
        let comment_b = last_change(&mut direct, COMMENTS_TABLE, &theirs).await;
        let mut cascade = forger_source(&mut anchor, 5).await;
        cascade
            .exec(&format!(
                "DELETE FROM notes_comment_threads WHERE id = {}",
                quoted(&thread())
            ))
            .await;
        seal(&mut cascade).await;
        let thread_deletion = last_op_changes(&mut cascade).await;
        let followed = last_change(&mut cascade, COMMENTS_TABLE, &mine).await;
        assert_eq!(
            followed.cause.as_ref().map(|cause| cause.table),
            Some(THREADS_TABLE)
        );
        let mut root = forger_source(&mut anchor, 6).await;
        root.exec(&format!(
            "DELETE FROM notes_pages WHERE id = {}",
            quoted(PAGE)
        ))
        .await;
        seal(&mut root).await;
        let page = last_change(&mut root, PAGES_TABLE, PAGE).await;

        // A tombstone naming its own row as its cause does not encode.
        let forged = [
            // The cause is the forger's own comment, deleted alongside but no parent.
            forge_changes(
                &mut other,
                vec![
                    comment_b,
                    caused(comment_a.clone(), COMMENTS_TABLE, &theirs),
                ],
            )
            .await,
            // The cause is an old deletion of a row that is no parent.
            forge_changes(
                &mut other,
                vec![caused(comment_a.clone(), BLOCKS_TABLE, BLOCK_B)],
            )
            .await,
            // The cause is the real parent, which the operation does not delete.
            forge_changes(&mut other, vec![followed.clone()]).await,
            // The parent's deletion is one the writer may not make.
            forge_changes(&mut viewer, thread_deletion.clone()).await,
            // A viewer deletes the space root, naming an old deletion as its cause.
            forge_changes(&mut viewer, vec![caused(page, BLOCKS_TABLE, BLOCK_B)]).await,
        ];
        let mut kept = vec![mine.clone(), theirs.clone()];
        kept.sort();
        let mut receivers = Vec::new();
        for (index, forged) in forged.iter().enumerate() {
            let mut replica = receiver(&mut anchor, 7 + index).await;
            assert_eq!(deliver(&mut replica, forged).await, 1, "case {index}");
            assert_eq!(texts(&mut replica, COMMENT_IDS).await, kept, "case {index}");
            receivers.push(replica);
        }

        // A held writer blocks only its own chain: others still seal and apply.
        let later = committed("comment-c", &author_id);
        writer.exec(&comment_sql(&later, &author_id, "later")).await;
        assert_eq!(seal(&mut writer).await.changes, 1);
        let first = &mut receivers[0];
        first.pull(&mut writer).await;
        assert!(texts(first, COMMENT_IDS).await.contains(&later));

        // A commenter may not delete the thread, which would take other people's comments.
        let commenter = forge_changes(&mut other, thread_deletion.clone()).await;
        let mut replica = receiver(&mut anchor, 13).await;
        assert_eq!(deliver(&mut replica, &commenter).await, 1);
        assert_eq!(texts(&mut replica, COMMENT_IDS).await, kept);

        // A moderator, who may delete every comment, takes them with the thread.
        let (_, mut moderator) = member(
            &mut anchor,
            0x6f,
            14,
            AccessLevel::FullAccess.capabilities(),
        )
        .await;
        moderator
            .exec(&format!(
                "UPDATE notes_pages SET title = 'Moderated' WHERE id = {}",
                quoted(PAGE)
            ))
            .await;
        assert_eq!(seal(&mut moderator).await.changes, 1);
        anchor.pull(&mut moderator).await;
        let moderated = forge_changes(&mut moderator, thread_deletion).await;
        let mut replica = receiver(&mut anchor, 15).await;
        assert_eq!(deliver(&mut replica, &moderated).await, 0);
        assert!(texts(&mut replica, COMMENT_IDS).await.is_empty());
    });
}

/// A chain of `editor` after its last sealed operation: `children` first, then `fillers`
/// operations repeating `filler`, then `parent`, every operation but the last continuing.
async fn spread_cascade(
    editor: &mut Replica,
    children: Vec<Change>,
    filler: &[Change],
    fillers: usize,
    parent: Vec<Change>,
) -> Vec<Vec<u8>> {
    let revision = view(editor).await.revision;
    let previous = editor.own_ops().await.pop().unwrap();
    let contents = std::iter::once(children)
        .chain(std::iter::repeat_n(filler.to_vec(), fillers))
        .chain(std::iter::once(parent));
    let mut ops: Vec<Vec<u8>> = Vec::new();
    for changes in contents {
        let after = ops.last().unwrap_or(&previous).clone();
        ops.push(seal_after(
            &after,
            &editor.identity.key,
            Content::Changes(changes),
            revision,
            editor.now_ms,
        ));
    }
    let mut flags = vec![true; ops.len()];
    *flags.last_mut().unwrap() = false;
    reseal_chain(editor, &previous, &ops, &flags, |_, _| {})
}

#[test]
fn a_cascade_over_two_chains_waits_for_its_parent_and_judges_alike_everywhere() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (author, mut writer) = member(&mut anchor, 0x5a, 1, commenting).await;
        let author_id = author.public_key().contact_id();
        let mine = committed("comment-a", &author_id);
        writer.exec(&comment_sql(&mine, &author_id, "mine")).await;
        seal(&mut writer).await;
        anchor.pull(&mut writer).await;
        let editing = AccessLevel::CanEdit.capabilities();
        let (_, mut editor) = member(&mut anchor, 0x5b, 2, editing).await;
        editor
            .exec(&format!(
                "UPDATE notes_pages SET title = 'Edited' WHERE id = {}",
                quoted(PAGE)
            ))
            .await;
        assert_eq!(seal(&mut editor).await.changes, 1);
        anchor.pull(&mut editor).await;
        let filler = last_op_changes(&mut editor).await;

        // The real cascade of the block: the comment and thread first, the block last.
        let mut source = forger_source(&mut anchor, 3).await;
        source
            .exec("DELETE FROM notes_blocks WHERE id = 'block-a'")
            .await;
        seal(&mut source).await;
        let cascade = last_op_changes(&mut source).await;
        let (parent, children): (Vec<Change>, Vec<Change>) = cascade
            .into_iter()
            .partition(|change| change.table == BLOCKS_TABLE);
        assert!(children.iter().any(|change| change.table == COMMENTS_TABLE));

        // The block's deletion lands past the first chain of the run.
        let fillers = MAX_OPERATIONS_PER_CHAIN;
        let spread = spread_cascade(
            &mut editor,
            children.clone(),
            &filler,
            fillers,
            parent.clone(),
        )
        .await;
        let (first_chain, rest) = spread.split_at(MAX_OPERATIONS_PER_CHAIN);
        let mut whole = receiver(&mut anchor, 4).await;
        whole.receive(&spread).await;
        assert_eq!(held(&whole.apply_all().await.unwrap()), 0);
        assert!(texts(&mut whole, COMMENT_IDS).await.is_empty());
        let mut partial = receiver(&mut anchor, 5).await;
        partial.receive(first_chain).await;
        assert_eq!(held(&partial.apply_all().await.unwrap()), 0);
        assert_eq!(texts(&mut partial, COMMENT_IDS).await, vec![mine.clone()]);
        partial.receive(rest).await;
        assert_eq!(held(&partial.apply_all().await.unwrap()), 0);
        assert!(texts(&mut partial, COMMENT_IDS).await.is_empty());
        partial.check_invariants().await;

        // Past the look-ahead bound the parent no longer counts, on every replica alike.
        let mut far = receiver(&mut anchor, 6).await;
        let beyond = spread_cascade(
            &mut editor,
            children,
            &filler,
            MAX_CASCADE_LOOKAHEAD,
            parent,
        )
        .await;
        far.receive(&beyond).await;
        assert_eq!(held(&far.apply_all().await.unwrap()), 1);
        assert_eq!(texts(&mut far, COMMENT_IDS).await, vec![mine]);
    });
}

const BLOCK_IDS: &str = "SELECT id FROM notes_blocks ORDER BY id";
const UNSETTLED_CUTS: &str = "SELECT count(*) FROM sync_writers w
     JOIN sync_ops o ON o.space_id = w.space_id AND o.writer_id = w.writer_id
        AND o.seq > w.removal_cutoff_seq
     WHERE o.excluded_revision IS NOT w.removal_revision";
const DENIED_OPS: &str =
    "SELECT count(*) FROM sync_ops WHERE state = 'held' AND excluded_revision IS NULL";

#[test]
fn a_cascade_crossing_its_writers_cutoff_is_excluded_whole_whenever_the_cutoff_arrives() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (author, mut writer) = member(&mut anchor, 0x4a, 1, commenting).await;
        let author_id = author.public_key().contact_id();
        let mine = committed("comment-a", &author_id);
        writer.exec(&comment_sql(&mine, &author_id, "mine")).await;
        seal(&mut writer).await;
        anchor.pull(&mut writer).await;
        let editing = AccessLevel::CanEdit.capabilities();
        let (holder, mut editor) = member(&mut anchor, 0x4b, 2, editing).await;
        editor
            .exec(&format!(
                "UPDATE notes_pages SET title = 'Edited' WHERE id = {}",
                quoted(PAGE)
            ))
            .await;
        assert_eq!(seal(&mut editor).await.changes, 1);
        anchor.pull(&mut editor).await;
        let filler = last_op_changes(&mut editor).await;
        let mut source = forger_source(&mut anchor, 3).await;
        source
            .exec("DELETE FROM notes_blocks WHERE id = 'block-a'")
            .await;
        seal(&mut source).await;
        let (parent, children): (Vec<Change>, Vec<Change>) = last_op_changes(&mut source)
            .await
            .into_iter()
            .partition(|change| change.table == BLOCKS_TABLE);

        // The comment's deletion and a filler continue into the block's deletion, the run's
        // last operation; the anchor stores the first two only when it narrows the editor, so
        // the cutoff falls inside the run.
        let run = spread_cascade(&mut editor, children, &filler, 1, parent).await;
        let mut early = receiver(&mut anchor, 4).await;
        let mut first = receiver(&mut anchor, 6).await;
        early.receive(&run).await;
        assert_eq!(held(&early.apply_all().await.unwrap()), 0);
        assert!(texts(&mut early, COMMENT_IDS).await.is_empty());
        anchor.receive(&run[..2]).await;
        anchor.apply_all().await.unwrap();
        assert_eq!(texts(&mut anchor, COMMENT_IDS).await, vec![mine.clone()]);
        let owner = anchor_device_key(&person());
        let viewing = AccessLevel::CanView.capabilities();
        let narrowed = propose(&mut anchor, &owner, access(&holder.public_key(), viewing))
            .await
            .unwrap();
        // One replica learns the cutoff before it stores any of the run, one before it stores
        // the run's last operation, and one after it applied the whole run.
        first.receive(&anchor.own_ops().await).await;
        first.apply_all().await.unwrap();
        for op in &run {
            first.receive(std::slice::from_ref(op)).await;
            first.apply_all().await.unwrap();
            // Storing the operation at the cutoff excludes the run at once, so its first
            // operation is never judged without the deletion it continues into.
            assert_eq!(first.count(DENIED_OPS).await, 0);
        }
        let mut late = receiver(&mut anchor, 5).await;
        assert_eq!(texts(&mut late, COMMENT_IDS).await, vec![mine.clone()]);
        late.receive(&run).await;
        late.apply_all().await.unwrap();
        anchor.receive(&run[2..]).await;
        anchor.apply_all().await.unwrap();
        early.pull(&mut anchor).await;
        let listed = late_changes(&mut anchor).await;
        assert!(!listed.is_empty());
        assert!(
            listed
                .iter()
                .all(|change| change.removal_revision == narrowed)
        );
        for replica in [&mut early, &mut first, &mut late, &mut anchor] {
            assert_eq!(texts(replica, COMMENT_IDS).await, vec![mine.clone()]);
            assert_eq!(
                texts(replica, BLOCK_IDS).await.first().map(String::as_str),
                Some("block-a")
            );
            // Every operation past the cut is excluded, so no apply pass settles again.
            assert_eq!(replica.count(UNSETTLED_CUTS).await, 0);
            replica.check_invariants().await;
        }
        let dump = anchor.domain_dump().await;
        for replica in [&mut early, &mut first, &mut late] {
            assert_eq!(replica.domain_dump().await, dump);
            assert_eq!(late_changes(replica).await, listed);
        }
    });
}

pub(super) const CONVERSATION: &str = "conversation-shared";
const AGENT: &str = "agent-helper";

/// SQL creating [`CONVERSATION`] with its channel on [`PROJECT`].
pub(super) fn conversation_sql() -> String {
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ({conversation}, {project}, 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('channel-shared', {project}, {conversation}, 'design', {created}, {created});",
        conversation = quoted(CONVERSATION),
        project = quoted(PROJECT),
        created = quoted(CREATED),
    )
}

/// SQL adding participant `id` of `kind` when it is missing.
pub(super) fn participant_sql(id: &str, kind: &str) -> String {
    format!(
        "INSERT OR IGNORE INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES ({id}, {kind}, 'Someone', {created}, {created});",
        id = quoted(id),
        kind = quoted(kind),
        created = quoted(CREATED),
    )
}

/// SQL posting message `item` by participant `author` of `kind` in [`CONVERSATION`].
fn message_sql(item: &str, author: &str, kind: &str) -> String {
    format!(
        "{participant}
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ({item}, {conversation}, 'message', {order_key}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ({item}, {author}, {created}, 'Someone');",
        participant = participant_sql(author, kind),
        item = quoted(item),
        conversation = quoted(CONVERSATION),
        order_key = quoted(&rank(1)),
        author = quoted(author),
        created = quoted(CREATED),
    )
}

const AUTHORS: &str =
    "SELECT item_id || ':' || coalesce(author_participant_id, '') FROM chat_communication_messages
     ORDER BY item_id";

#[test]
fn a_message_keeps_its_creator_and_no_one_posts_as_an_agent() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        anchor
            .exec(&format!("{}{}", project_sql(), conversation_sql()))
            .await;
        seal(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (author, mut writer) = member(&mut anchor, 0x7d, 1, commenting).await;
        let (other_person, mut other) = member(&mut anchor, 0x7e, 2, commenting).await;
        let author_id = author.public_key().contact_id();
        let other_id = other_person.public_key().contact_id();
        // Members have no personal space here, so the owner shares the participants.
        anchor
            .exec(&format!(
                "{}{}{}",
                participant_sql(&author_id, "human"),
                participant_sql(&other_id, "human"),
                participant_sql(AGENT, "ai_agent"),
            ))
            .await;
        seal(&mut anchor).await;
        writer.pull(&mut anchor).await;
        let item = committed("item-a", &author_id);
        writer.exec(&message_sql(&item, &author_id, "human")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let expected = vec![format!("{item}:{author_id}")];
        assert_eq!(texts(&mut anchor, AUTHORS).await, expected);

        // An honest writer never seals a message in an agent's name.
        writer
            .exec(&message_sql(
                &committed("item-b", &author_id),
                AGENT,
                "ai_agent",
            ))
            .await;
        assert!(seal(&mut writer).await.denied_changes >= 1);
        anchor.pull(&mut writer).await;
        assert_eq!(texts(&mut anchor, AUTHORS).await, expected);

        // Writing oneself into another person's message, or editing it, is denied at seal.
        other.pull(&mut anchor).await;
        let takeover = format!(
            "{}UPDATE chat_communication_messages SET author_participant_id = {}
             WHERE item_id = {};",
            participant_sql(&other_id, "human"),
            quoted(&other_id),
            quoted(&item)
        );
        other.exec(&takeover).await;
        assert_eq!(seal(&mut other).await.denied_changes, 1);
        anchor.pull(&mut other).await;
        assert_eq!(texts(&mut anchor, AUTHORS).await, expected);

        // Forged, the takeover, an edit after it, and an agent's message are held.
        let mut source = forger_source(&mut anchor, 4).await;
        source.exec(&takeover).await;
        seal(&mut source).await;
        let taken = last_change(&mut source, MESSAGES_TABLE, &item).await;
        source
            .exec(&format!(
                "UPDATE chat_communication_messages SET edited_at = {} WHERE item_id = {};",
                quoted(EDITED),
                quoted(&item)
            ))
            .await;
        seal(&mut source).await;
        let edit = last_change(&mut source, MESSAGES_TABLE, &item).await;
        // The author forges the agent's message, so its key commits to the author.
        source
            .exec(&message_sql(
                &committed("item-c", &author_id),
                AGENT,
                "ai_agent",
            ))
            .await;
        seal(&mut source).await;
        let agent = last_op_changes(&mut source).await;
        let forged = [
            forge_change(&mut other, taken).await,
            forge_change(&mut other, edit).await,
            forge_changes(&mut writer, agent).await,
        ];
        for (index, forged) in forged.iter().enumerate() {
            let mut replica = receiver(&mut anchor, 5 + index).await;
            assert_eq!(deliver(&mut replica, forged).await, 1, "case {index}");
            assert_eq!(texts(&mut replica, AUTHORS).await, expected, "case {index}");
        }

        // Deleting the item of another person's message would take the message with it.
        let mut source = forger_source(&mut anchor, 8).await;
        source
            .exec(&format!(
                "DELETE FROM chat_conversation_items WHERE id = {}",
                quoted(&item)
            ))
            .await;
        seal(&mut source).await;
        let deletion = last_op_changes(&mut source).await;
        assert!(deletion.iter().any(|change| change.table == ITEMS_TABLE));
        let forged = forge_changes(&mut other, deletion).await;
        let mut replica = receiver(&mut anchor, 9).await;
        assert_eq!(deliver(&mut replica, &forged).await, 1);
        assert_eq!(texts(&mut replica, AUTHORS).await, expected);
    });
}

#[test]
fn a_change_that_needs_a_denied_one_is_dropped_with_it() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (holder, mut commenter) = member(&mut anchor, 0x7f, 1, commenting).await;
        let id = holder.public_key().contact_id();
        let thread = committed("thread-c", &id);
        let comment = committed("comment-c", &id);

        // A commenter may not create a page, so its thread and comment go with it.
        commenter
            .exec(&format!(
                "INSERT INTO notes_pages (id, parent_type, title, created_time, last_edited_time)
                 VALUES ('page-c', 'workspace', 'Mine', {created}, {created});
                 INSERT INTO notes_comment_threads
                     (id, page_id, parent_type, parent_page_id, created_time, last_edited_time)
                 VALUES ({thread_id}, 'page-c', 'page_id', 'page-c', {created}, {created});
                 {comment_row}",
                created = quoted(CREATED),
                thread_id = quoted(&thread),
                comment_row = comment_on(&thread, &comment, &id, "hidden"),
            ))
            .await;
        let report = seal(&mut commenter).await;
        assert_eq!((report.changes, report.denied_changes), (0, 3));
        let mut listed = denied(&mut commenter).await;
        listed.sort();
        assert_eq!(
            listed,
            vec![
                (PAGES_TABLE.0, "page-c".to_string()),
                (THREADS_TABLE.0, thread),
                (COMMENTS_TABLE.0, comment),
            ]
        );

        // The chain stays applicable: a later comment reaches the anchor.
        let seen = committed("comment-a", &id);
        commenter.exec(&comment_sql(&seen, &id, "seen")).await;
        assert_eq!(seal(&mut commenter).await.changes, 1);
        anchor.pull(&mut commenter).await;
        assert_eq!(texts(&mut anchor, COMMENT_IDS).await, vec![seen]);
        assert_eq!(
            anchor
                .count("SELECT count(*) FROM sync_ops WHERE state = 'held'")
                .await,
            0
        );
    });
}

const DISCUSSION: &str = "conversation-discussion";
const ROOT_ITEM: &str = "item-root";
const THREAD_IDS: &str = "SELECT id FROM chat_reply_threads ORDER BY id";

/// The reply thread under [`ROOT_ITEM`].
fn reply_thread() -> String {
    derived_key(REPLY_THREAD_KEY_PREFIX, &[ROOT_ITEM])
        .unwrap()
        .into_string()
}

/// SQL creating the task discussion [`DISCUSSION`] on [`PROJECT`] with the root message
/// [`ROOT_ITEM`] by `author` and its reply thread.
fn discussion_sql(author: &str) -> String {
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ({conversation}, {project}, 'task_discussion', {created}, {created}, {created});
         {participant}
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ({item}, {conversation}, 'message', {order_key}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ({item}, {author}, {created}, 'Someone');
         INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ({thread}, {conversation}, {item}, {created}, {created}, {created});",
        conversation = quoted(DISCUSSION),
        project = quoted(PROJECT),
        participant = participant_sql(author, "human"),
        item = quoted(ROOT_ITEM),
        order_key = quoted(&rank(1)),
        author = quoted(author),
        thread = quoted(&reply_thread()),
        created = quoted(CREATED),
    )
}

/// A reply thread's row key is derived from its root message, so it is deleted by writing a
/// removal to its existence group rather than by a tombstone. Its rule's deletion capability
/// holds for that write as for a tombstone, while deleting the conversation takes the thread
/// on every replica through the conversation's own deletion.
#[test]
fn deleting_a_conversation_takes_its_reply_threads_only_for_who_may_delete_it() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let owner = person().public_key().contact_id();
        anchor
            .exec(&format!("{}{}", project_sql(), discussion_sql(&owner)))
            .await;
        seal(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let managing = Capabilities::MANAGE_CHANNELS.union(commenting);
        let delete_conversation = format!(
            "DELETE FROM chat_conversations WHERE id = {}",
            quoted(DISCUSSION)
        );

        // A commenter may delete neither the conversation nor, on its own, the thread.
        let (_, mut commenter) = member(&mut anchor, 0x72, 2, commenting).await;
        commenter.exec(&delete_conversation).await;
        let report = seal(&mut commenter).await;
        assert_eq!((report.changes, report.denied_changes), (0, 3));
        let (_, mut threader) = member(&mut anchor, 0x73, 3, commenting).await;
        threader
            .exec(&format!(
                "DELETE FROM chat_reply_threads WHERE id = {}",
                quoted(&reply_thread())
            ))
            .await;
        let report = seal(&mut threader).await;
        assert_eq!((report.changes, report.denied_changes), (0, 1));
        assert_eq!(
            denied(&mut threader).await,
            vec![(REPLY_THREADS_TABLE.0, reply_thread())]
        );
        anchor.pull(&mut commenter).await;
        anchor.pull(&mut threader).await;
        assert_eq!(texts(&mut anchor, THREAD_IDS).await, vec![reply_thread()]);

        // A forged removal of the thread is held as the writer's own seal refuses it.
        let mut forger = forger_source(&mut anchor, 4).await;
        forger
            .exec(&format!(
                "DELETE FROM chat_reply_threads WHERE id = {}",
                quoted(&reply_thread())
            ))
            .await;
        seal(&mut forger).await;
        let removal = last_change(&mut forger, REPLY_THREADS_TABLE, &reply_thread()).await;
        assert_eq!(removal.action, ChangeAction::Write);
        let forged = forge_changes(&mut threader, vec![removal]).await;
        assert_eq!(deliver(&mut anchor, &forged).await, 1);
        assert_eq!(texts(&mut anchor, THREAD_IDS).await, vec![reply_thread()]);

        // Who may delete the conversation takes its thread with it on every replica.
        let (_, mut manager) = member(&mut anchor, 0x71, 1, managing).await;
        manager.exec(&delete_conversation).await;
        let report = seal(&mut manager).await;
        assert_eq!(report.denied_changes, 0);
        assert_eq!(texts(&mut manager, THREAD_IDS).await, Vec::<String>::new());
        anchor.pull(&mut manager).await;
        assert_eq!(texts(&mut anchor, THREAD_IDS).await, Vec::<String>::new());
        let mut receiver = receiver(&mut anchor, 5).await;
        assert_eq!(texts(&mut receiver, THREAD_IDS).await, Vec::<String>::new());
    });
}
