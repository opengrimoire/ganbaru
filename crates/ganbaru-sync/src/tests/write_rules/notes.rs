//! Notes write rules with hostile writers: a Create of a comment, reaction, suggestion, or
//! thread anchor that already has a creator is judged as a Write of it, so only its creator
//! sends it again, a Create that leaves the original out is refused by its key, which commits to
//! the creator, also when an admin restores it as a late change, and only a thread's creator or
//! an editor places or moves its anchor.

use ganbaru_sync_contracts::{AccessLevel, Change, ChangeAction, Content, Field, Hlc, TableId};

use super::super::authorization::{seal_at, view};
use super::super::block_on;
use super::super::exclusion::late_changes;
use super::super::notes::CREATED;
use super::super::replica::{Replica, committed, forge_changes, quoted, sealed_change};
use super::{
    SALT, comment_sql, commented_page, deliver, forger_source, last_change, member, reaction_key,
    reaction_sql, seal, texts, thread,
};
use crate::SyncError;
use crate::enforce::CREATOR_KEY;
use crate::manifest::vault::notes::{
    ANCHORS_TABLE, COMMENTS_TABLE, REACTIONS_TABLE, SUGGESTIONS_TABLE, THREADS_TABLE,
};
use crate::store::{HoldReason, StoreOutcome};
use crate::test_support;

/// The unique part of the thread a commenter starts and anchors.
const OWN_THREAD: &str = "thread-b";
/// The unique part of the comment the tests' first commenter writes.
const COMMENT: &str = "comment-a";
/// The unique part of the suggestion the tests' first commenter makes.
const SUGGESTION: &str = "suggestion-a";

/// The key of the thread `person` starts and anchors.
fn own_thread(person: &str) -> String {
    committed(OWN_THREAD, person)
}

/// The key of the comment `person` writes.
fn comment(person: &str) -> String {
    committed(COMMENT, person)
}

/// The key of the suggestion `person` makes.
fn suggestion(person: &str) -> String {
    committed(SUGGESTION, person)
}

const BODIES: &str = "SELECT id || ':' || plain_text || ':' || created_by FROM notes_comments
                      ORDER BY id";
const PROPOSALS: &str = "SELECT id || ':' || proposed_text || ':' || created_by
                         FROM notes_suggestions ORDER BY id";
const THREADS: &str = "SELECT id || ':' || parent_type || ':' || coalesce(parent_block_id, '')
                       FROM notes_comment_threads ORDER BY id";
const REACTIONS: &str = "SELECT created_by || ':' || coalesce(display_name, '')
                         FROM notes_comment_reactions ORDER BY created_by";
const ANCHORS: &str = "SELECT thread_id || ':' || end_offset FROM notes_comment_thread_anchors
                       ORDER BY thread_id";

/// `change` with each column of `columns` holding its paired value.
fn rewritten(replica: &Replica, change: Change, columns: &[(&str, Field)]) -> Change {
    let table = replica.engine.manifest().table(change.table).unwrap();
    test_support::rewritten(table, change, columns)
}

fn text(value: &str) -> Field {
    Field::Text(value.to_owned())
}

/// SQL adding the open suggestion `id` by `author` on the page's first block.
fn suggestion_sql(id: &str, author: &str) -> String {
    format!(
        "INSERT INTO notes_suggestions
             (id, page_id, block_id, created_by, range_start, range_end, original_text,
              proposed_text, created_time, last_edited_time)
         VALUES ({id}, 'page-shared', 'block-a', {author}, 0, 5, 'first', 'later', {created},
                 {created});",
        id = quoted(id),
        author = quoted(author),
        created = quoted(CREATED),
    )
}

/// SQL starting thread `thread` on the page's first block.
fn thread_sql(thread: &str) -> String {
    format!(
        "INSERT INTO notes_comment_threads
             (id, page_id, parent_type, parent_block_id, created_time, last_edited_time)
         VALUES ({thread}, 'page-shared', 'block_id', 'block-a', {created}, {created});",
        thread = quoted(thread),
        created = quoted(CREATED),
    )
}

/// The first `end` characters of the page's first block.
fn highlighted(end: usize) -> String {
    quoted(&"first"[..end])
}

/// SQL anchoring `thread` to the first `end` characters of the page's first block.
fn anchor_sql(thread: &str, end: usize) -> String {
    format!(
        "INSERT INTO notes_comment_thread_anchors
             (thread_id, page_id, block_id, start_offset, end_offset, anchor_text, created_time,
              last_edited_time)
         VALUES ({thread}, 'page-shared', 'block-a', 0, {end}, {anchor}, {created}, {created});",
        thread = quoted(thread),
        anchor = highlighted(end),
        created = quoted(CREATED),
    )
}

/// SQL moving the anchor of `thread` to end at `end`.
fn move_anchor_sql(thread: &str, end: usize) -> String {
    format!(
        "UPDATE notes_comment_thread_anchors
         SET end_offset = {end}, anchor_text = {anchor},
             last_edited_time = '2027-01-03T00:00:00.000Z'
         WHERE thread_id = {thread};",
        thread = quoted(thread),
        anchor = highlighted(end),
    )
}

/// The Creates `replica` sealed for each row of `rows`.
async fn creates(replica: &mut Replica, rows: &[(TableId, &str)]) -> Vec<Change> {
    let mut changes = Vec::with_capacity(rows.len());
    for (table, key) in rows {
        changes.push(sealed_change(replica, *table, key, ChangeAction::Create).await);
    }
    changes
}

/// A commenter `seed` on device `index` holding what the anchor holds, whose next operation
/// sees all of it, as an honest comment of theirs follows it.
async fn seeing_commenter(anchor: &mut Replica, seed: u8, index: usize) -> (String, Replica) {
    let commenting = AccessLevel::CanComment.capabilities();
    let (holder, mut replica) = member(anchor, seed, index, commenting).await;
    let id = holder.public_key().contact_id();
    replica.pull(anchor).await;
    let own = committed(&format!("comment-{seed:x}"), &id);
    replica.exec(&comment_sql(&own, &id, "theirs")).await;
    assert_eq!(seal(&mut replica).await.denied_changes, 0);
    anchor.pull(&mut replica).await;
    (id, replica)
}

/// Where a receiver holds a forged operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeldAt {
    /// When stored, as invalid: a reaction key names its person, so another person's name
    /// breaks the key before any write rule runs.
    Store,
    /// When applied, by the write rules.
    Apply,
}

/// Delivers `change`, forged by `forger`, to each of `receivers` and asserts each holds it at
/// `place`.
async fn held_everywhere(
    forger: &mut Replica,
    change: Change,
    place: HeldAt,
    receivers: [&mut Replica; 2],
) {
    let operation = forge_changes(forger, vec![change]).await;
    for receiver in receivers {
        let stored = receiver.receive(std::slice::from_ref(&operation)).await;
        let reports = receiver.apply_all().await.unwrap();
        let held_on_apply = reports.iter().map(|report| report.held).sum::<usize>();
        let held_on_store = match place {
            HeldAt::Store => Some(HoldReason::Invalid),
            HeldAt::Apply => None,
        };
        assert_eq!(
            stored,
            [StoreOutcome::Stored {
                held: held_on_store
            }]
        );
        assert_eq!(
            held_on_apply,
            usize::from(place == HeldAt::Apply),
            "{reports:?}"
        );
    }
}

/// Every Notes comment row the replica holds, as text.
async fn comment_rows(replica: &mut Replica) -> [Vec<String>; 4] {
    [
        texts(replica, BODIES).await,
        texts(replica, PROPOSALS).await,
        texts(replica, REACTIONS).await,
        texts(replica, ANCHORS).await,
    ]
}

#[test]
fn a_create_of_an_existing_comment_reaction_suggestion_or_anchor_comes_only_from_its_creator() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (alice, mut writer) = member(&mut anchor, 0x81, 1, commenting).await;
        let alice_id = alice.public_key().contact_id();
        let (comment, suggestion, thread) = (
            comment(&alice_id),
            suggestion(&alice_id),
            own_thread(&alice_id),
        );
        writer
            .exec(&format!(
                "{comment_row}{reaction}{suggestion_row}{thread_row}{anchor}",
                comment_row = comment_sql(&comment, &alice_id, "mine"),
                reaction = reaction_sql(&comment, &alice_id),
                suggestion_row = suggestion_sql(&suggestion, &alice_id),
                thread_row = thread_sql(&thread),
                anchor = anchor_sql(&thread, 5),
            ))
            .await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let mut forgers = Vec::new();
        for (seed, index) in [(0x82, 2), (0x83, 3), (0x84, 4), (0x85, 5)] {
            forgers.push(seeing_commenter(&mut anchor, seed, index).await);
        }
        let mut follower = Replica::new(6, SALT).await;
        follower.pull(&mut anchor).await;

        let reaction = reaction_key(&comment, &alice_id);
        let rows = [
            (COMMENTS_TABLE, comment.as_str()),
            (REACTIONS_TABLE, reaction.as_str()),
            (SUGGESTIONS_TABLE, suggestion.as_str()),
            (ANCHORS_TABLE, thread.as_str()),
        ];
        let originals = creates(&mut writer, &rows).await;
        let expected = comment_rows(&mut anchor).await;
        assert!(expected[0].contains(&format!("{comment}:mine:{alice_id}")));
        assert_eq!(expected[3], vec![format!("{thread}:5")]);

        // Each Create again in another commenter's name, with their text, is held everywhere.
        // The comment and suggestion keys commit to Alice, so their key alone refuses them.
        let rewrites: [&[(&str, Field)]; 4] = [
            &[("plain_text", text("forged"))],
            &[("display_name", text("\"forged\""))],
            &[("proposed_text", text("forged"))],
            &[
                ("end_offset", Field::Integer(3)),
                ("anchor_text", text("fir")),
            ],
        ];
        for ((original, rewrite), (id, forger)) in originals.iter().zip(rewrites).zip(&mut forgers)
        {
            let mut columns = rewrite.to_vec();
            if original.table != ANCHORS_TABLE {
                columns.push(("created_by", text(id)));
            }
            let forged = rewritten(&anchor, original.clone(), &columns);
            let place = if original.table == REACTIONS_TABLE {
                HeldAt::Store
            } else {
                HeldAt::Apply
            };
            held_everywhere(forger, forged, place, [&mut anchor, &mut follower]).await;
        }

        // Alice sending her own Creates again changes nothing and is not held.
        let resent = forge_changes(&mut writer, originals).await;
        assert_eq!(deliver(&mut anchor, &resent).await, 0);
        assert_eq!(deliver(&mut follower, &resent).await, 0);
        assert_eq!(comment_rows(&mut anchor).await, expected);
        assert_eq!(comment_rows(&mut follower).await, expected);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn only_the_threads_creator_or_an_editor_places_or_moves_its_anchor() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (holder, mut creator) = member(&mut anchor, 0x86, 1, commenting).await;
        let own = own_thread(&holder.public_key().contact_id());
        let owners = thread();
        let editing = AccessLevel::CanEdit.capabilities();
        let (_, mut editor) = member(&mut anchor, 0x87, 2, editing).await;

        // The commenter starts and anchors a thread, then moves its anchor.
        creator
            .exec(&format!("{}{}", thread_sql(&own), anchor_sql(&own, 5)))
            .await;
        assert_eq!(seal(&mut creator).await.denied_changes, 0);
        creator.exec(&move_anchor_sql(&own, 4)).await;
        assert_eq!(seal(&mut creator).await.denied_changes, 0);
        anchor.pull(&mut creator).await;
        let (_, mut other) = seeing_commenter(&mut anchor, 0x88, 3).await;
        let (_, mut third) = seeing_commenter(&mut anchor, 0x89, 4).await;

        // Another commenter neither moves it nor anchors the owner's thread.
        other.exec(&move_anchor_sql(&own, 2)).await;
        assert_eq!(seal(&mut other).await.denied_changes, 1);
        third.exec(&anchor_sql(&owners, 5)).await;
        assert_eq!(seal(&mut third).await.denied_changes, 1);

        // An editor moves it.
        editor.pull(&mut anchor).await;
        editor.exec(&move_anchor_sql(&own, 3)).await;
        assert_eq!(seal(&mut editor).await.denied_changes, 0);
        anchor.pull(&mut editor).await;
        let mut follower = Replica::new(5, SALT).await;
        follower.pull(&mut anchor).await;
        let expected = vec![format!("{own}:3")];
        assert_eq!(texts(&mut anchor, ANCHORS).await, expected);

        // Forged, the move and the anchor of the owner's thread are held everywhere.
        let mut source = forger_source(&mut anchor, 6).await;
        source.exec(&move_anchor_sql(&own, 2)).await;
        source.exec(&anchor_sql(&owners, 5)).await;
        seal(&mut source).await;
        let moved = last_change(&mut source, ANCHORS_TABLE, &own).await;
        let placed = last_change(&mut source, ANCHORS_TABLE, &owners).await;
        held_everywhere(
            &mut other,
            moved,
            HeldAt::Apply,
            [&mut anchor, &mut follower],
        )
        .await;
        held_everywhere(
            &mut third,
            placed,
            HeldAt::Apply,
            [&mut anchor, &mut follower],
        )
        .await;
        assert_eq!(texts(&mut anchor, ANCHORS).await, expected);
        assert_eq!(texts(&mut follower, ANCHORS).await, expected);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn a_backdated_create_that_sees_another_persons_comment_is_still_held() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (alice, mut writer) = member(&mut anchor, 0x8c, 1, commenting).await;
        let alice_id = alice.public_key().contact_id();
        let comment = comment(&alice_id);
        writer.exec(&comment_sql(&comment, &alice_id, "mine")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let (bob_id, mut forger) = seeing_commenter(&mut anchor, 0x8d, 2).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        // The forger saw the comment, so a clock before its creation changes nothing: the
        // creator is the original's, whatever clock the forged Create claims.
        let original =
            sealed_change(&mut writer, COMMENTS_TABLE, &comment, ChangeAction::Create).await;
        let forged = rewritten(
            &anchor,
            original,
            &[
                ("created_by", text(&bob_id)),
                ("plain_text", text("forged")),
            ],
        );
        let previous = forger.own_ops().await.pop().unwrap();
        let revision = view(&mut forger).await.revision;
        let operation = seal_at(
            &previous,
            &forger.identity.key,
            Content::Changes(vec![forged]),
            revision,
            Hlc::new(1, 0),
        );
        let mine = format!("{comment}:mine:{alice_id}");
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(deliver(replica, &operation).await, 1);
            let bodies = texts(replica, BODIES).await;
            assert!(bodies.contains(&mine), "{bodies:?}");
        }
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

/// A forged Create that leaves the row's creation out of its context is judged as a new row, so
/// its key decides: a comment key commits to Alice, and Bob's writer cannot create it.
#[test]
fn a_create_that_does_not_see_another_persons_comment_leaves_it_as_written() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let (bob_id, mut forger) = seeing_commenter(&mut anchor, 0x8a, 2).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (alice, mut writer) = member(&mut anchor, 0x8b, 1, commenting).await;
        let alice_id = alice.public_key().contact_id();
        let comment = comment(&alice_id);
        writer.exec(&comment_sql(&comment, &alice_id, "mine")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        anchor.pull(&mut writer).await;
        let mut follower = Replica::new(3, SALT).await;
        follower.pull(&mut anchor).await;

        let original =
            sealed_change(&mut writer, COMMENTS_TABLE, &comment, ChangeAction::Create).await;
        let forged = rewritten(
            &anchor,
            original,
            &[
                ("created_by", text(&bob_id)),
                ("plain_text", text("forged")),
            ],
        );
        let operation = forge_changes(&mut forger, vec![forged]).await;
        let mine = format!("{comment}:mine:{alice_id}");
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(deliver(replica, &operation).await, 1);
            let bodies = texts(replica, BODIES).await;
            assert!(bodies.contains(&mine), "{bodies:?}");
            assert!(
                !bodies.iter().any(|body| body.contains("forged")),
                "{bodies:?}"
            );
        }
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

/// A creator-bound row another person creates, which a forger sends a Create of again.
#[derive(Debug, Clone, Copy)]
enum Forged {
    Comment,
    Thread,
    Suggestion,
}

impl Forged {
    const ALL: [Self; 3] = [Self::Comment, Self::Thread, Self::Suggestion];

    fn table(self) -> TableId {
        match self {
            Self::Comment => COMMENTS_TABLE,
            Self::Thread => THREADS_TABLE,
            Self::Suggestion => SUGGESTIONS_TABLE,
        }
    }

    /// The key of the row `person` creates.
    fn key(self, person: &str) -> String {
        match self {
            Self::Comment => comment(person),
            Self::Thread => own_thread(person),
            Self::Suggestion => suggestion(person),
        }
    }

    /// SQL creating the row `key` as `person` writes it.
    fn sql(self, key: &str, person: &str) -> String {
        match self {
            Self::Comment => comment_sql(key, person, "mine"),
            Self::Thread => thread_sql(key),
            Self::Suggestion => suggestion_sql(key, person),
        }
    }

    /// The columns the forger rewrites: its own name where the row names its creator, and
    /// content of its own, which for a thread is another parent.
    fn rewrite(self, forger: &str) -> Vec<(&'static str, Field)> {
        match self {
            Self::Comment => vec![("created_by", text(forger)), ("plain_text", text("forged"))],
            Self::Thread => vec![
                ("parent_type", text("page_id")),
                ("parent_page_id", text("page-shared")),
                ("parent_block_id", Field::Null),
            ],
            Self::Suggestion => vec![
                ("created_by", text(forger)),
                ("proposed_text", text("forged")),
            ],
        }
    }

    /// Every row of the table, as text.
    fn rows(self) -> &'static str {
        match self {
            Self::Comment => BODIES,
            Self::Thread => THREADS,
            Self::Suggestion => PROPOSALS,
        }
    }

    /// The row `key`, as `person` wrote it, in the text of [`Self::rows`].
    fn written(self, key: &str, person: &str) -> String {
        match self {
            Self::Comment => format!("{key}:mine:{person}"),
            Self::Thread => format!("{key}:block_id:block-a"),
            Self::Suggestion => format!("{key}:later:{person}"),
        }
    }
}

/// A forged Create of another person's comment, thread, or suggestion that neither sees the
/// original nor shares its clock, backdated before it, is held whether it arrives before or
/// after the original, so replicas that receive the two in either order converge on the row as
/// written.
#[test]
fn a_backdated_unseen_create_is_held_before_or_after_the_original_arrives() {
    block_on(async {
        for forged in Forged::ALL {
            let mut anchor = Replica::anchor(0, SALT).await;
            commented_page(&mut anchor).await;
            let (bob_id, mut forger) = seeing_commenter(&mut anchor, 0x8e, 2).await;
            let commenting = AccessLevel::CanComment.capabilities();
            let (alice, mut writer) = member(&mut anchor, 0x8f, 1, commenting).await;
            let alice_id = alice.public_key().contact_id();
            // This replica knows both members but not the row yet.
            let mut early = Replica::new(3, SALT).await;
            early.pull(&mut anchor).await;
            let key = forged.key(&alice_id);
            writer.exec(&forged.sql(&key, &alice_id)).await;
            assert_eq!(seal(&mut writer).await.denied_changes, 0, "{forged:?}");

            let original =
                sealed_change(&mut writer, forged.table(), &key, ChangeAction::Create).await;
            let change = rewritten(&anchor, original, &forged.rewrite(&bob_id));
            let previous = forger.own_ops().await.pop().unwrap();
            let revision = view(&mut forger).await.revision;
            let operation = seal_at(
                &previous,
                &forger.identity.key,
                Content::Changes(vec![change]),
                revision,
                Hlc::new(1, 0),
            );

            // Original first on the anchor, forgery first on the early replica.
            anchor.pull(&mut writer).await;
            assert_eq!(deliver(&mut anchor, &operation).await, 1, "{forged:?}");
            assert_eq!(deliver(&mut early, &operation).await, 1, "{forged:?}");
            early.pull(&mut writer).await;
            let written = forged.written(&key, &alice_id);
            for replica in [&mut anchor, &mut early] {
                let rows = texts(replica, forged.rows()).await;
                assert!(rows.contains(&written), "{forged:?}: {rows:?}");
                assert!(
                    !rows
                        .iter()
                        .any(|row| row.contains("forged") || row.contains("page_id")),
                    "{forged:?}: {rows:?}"
                );
            }
            assert_eq!(anchor.domain_dump().await, early.domain_dump().await);
        }
    });
}

/// A comment a removed device sealed after its removal is a late create. When an admin who is
/// not the commenter restores it, the change would create a row whose key commits to the
/// commenter under the admin's writer, which every peer holds by its key and which would stall
/// the admin's lane, so the restore is refused with nothing sealed and the listing stays.
#[test]
fn restoring_another_persons_late_comment_create_is_refused_by_its_key() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        commented_page(&mut anchor).await;
        let commenting = AccessLevel::CanComment.capabilities();
        let (alice, mut writer) = member(&mut anchor, 0x8d, 1, commenting).await;
        let full = AccessLevel::FullAccess.capabilities();
        let (_, mut admin) = member(&mut anchor, 0x8e, 2, full).await;
        let alice_id = alice.public_key().contact_id();
        let comment = comment(&alice_id);
        writer.exec(&comment_sql(&comment, &alice_id, "late")).await;
        assert_eq!(seal(&mut writer).await.denied_changes, 0);
        let device = writer.device_id.clone();
        anchor.remove(&device).await.unwrap();
        admin.pull(&mut anchor).await;
        admin.pull(&mut writer).await;
        let listed = late_changes(&mut admin).await;
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].row_key, comment);
        let before = admin.stored_vector().await.get(&admin.writer());

        let restored = admin
            .engine
            .restore_late_change(
                &mut admin.conn,
                &admin.ctx,
                &listed[0],
                &mut admin.identity.local(),
                admin.now_ms,
            )
            .await;
        assert!(
            matches!(restored, Err(SyncError::InvalidRequest(denial)) if denial == CREATOR_KEY),
            "{restored:?}"
        );
        assert_eq!(admin.stored_vector().await.get(&admin.writer()), before);
        assert_eq!(late_changes(&mut admin).await, listed);
        assert!(texts(&mut admin, BODIES).await.is_empty());
    });
}
