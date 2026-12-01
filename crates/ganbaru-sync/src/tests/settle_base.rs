//! Base derivation for the settle input: devices that derive a base for two concurrent versions
//! derive the same one, and a device that could derive another one finds none.

use ganbaru_sync_contracts::{Field, GroupId, Value, VersionVector, WriterId};
use sqlx::SqliteConnection;

use super::authorization::{Superseded, remove_entry, superseded};
use super::block_on;
use super::fixture::test_adapters;
use super::merge_base::{MANIFEST, note, opt_in, retitle};
use super::replica::{ANCHOR_DEVICE_ID, Replica, converge};
use crate::Engine;
use crate::domains::vault_hooks;
use crate::exclusion::MAX_EXCLUDED_PER_WRITER;
use crate::fork::EvidenceOutcome;
use crate::hooks::{
    ChangeSink, ConcurrentVersion, HookFuture, MaterializeHook, MergeBase, SettleFuture,
};
use crate::log;
use crate::manifest::TableSpec;
use crate::manifest::vault::quick_notes::{NOTES_TABLE, note_group};
use crate::merge;
use crate::merge_base::{derive, evict, lose_history};

const KEY: &str = "note-1";
const FLOOR: &str = "SELECT COUNT(*) FROM sync_merge_base_floor";

/// Opted in replicas 0, 1, and so on of one space.
async fn replicas<const N: usize>(salt: u64) -> [Replica; N] {
    let mut made = Vec::new();
    for index in 0..N {
        made.push(opt_in(Replica::new(index, salt).await));
    }
    made.try_into().ok().expect("as many replicas as asked")
}

/// The concurrent versions of the note's title on `replica`.
async fn versions(replica: &mut Replica) -> Vec<ConcurrentVersion> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_register_versions
         WHERE table_id = ? AND row_key = ? AND group_id = ? ORDER BY writer_id",
    )
    .bind(merge::table_param(NOTES_TABLE))
    .bind(KEY)
    .bind(i64::from(note_group::TITLE.get()))
    .fetch_all(&mut replica.conn)
    .await
    .unwrap();
    let mut versions = Vec::new();
    for (writer, seq) in rows {
        let writer = log::writer_id(&writer).unwrap();
        let seq = u64::try_from(seq).unwrap();
        versions.push(ConcurrentVersion {
            writer,
            seq,
            context: log::load_context(&mut replica.conn, replica.ctx.space, writer, seq)
                .await
                .unwrap()
                .flatten(),
            clock: ganbaru_sync_contracts::Hlc::from_u64(0),
            value: titled(""),
            won: false,
        });
    }
    versions
}

async fn derived(replica: &mut Replica, versions: &[ConcurrentVersion]) -> Option<String> {
    derive(
        &mut replica.conn,
        replica.ctx.space,
        NOTES_TABLE,
        KEY,
        note_group::TITLE,
        versions,
    )
    .await
    .unwrap()
    .map(|base| text(&base.value).to_string())
}

/// The title `replica` derives as the base of the note's concurrent versions.
async fn base(replica: &mut Replica) -> Option<String> {
    let versions = versions(replica).await;
    assert!(versions.len() > 1, "{versions:?}");
    derived(replica, &versions).await
}

async fn create(replica: &mut Replica, title: &str) {
    note(replica, KEY, title).await;
}

async fn edit(replica: &mut Replica, title: &str) {
    retitle(replica, KEY, title).await;
}

/// Two replicas whose concurrent titles both saw "First" and then "Second" by the first.
async fn two_edits(salt: u64) -> [Replica; 2] {
    let mut pair = replicas::<2>(salt).await;
    let [one, two] = &mut pair;
    create(one, "First").await;
    edit(one, "Second").await;
    two.pull(one).await;
    edit(one, "Mine").await;
    edit(two, "Theirs").await;
    one.pull(two).await;
    two.pull(one).await;
    pair
}

fn text(value: &Value) -> &str {
    match value.fields() {
        [Field::Text(text)] => text,
        other => panic!("a title is one text field, not {other:?}"),
    }
}

fn titled(title: &str) -> Value {
    Value::new(vec![Field::Text(title.into())]).unwrap()
}

/// Joins two concurrent titles after their base, and leaves the winner without one.
struct MergeTitles;

impl MaterializeHook for MergeTitles {
    fn after_materialize<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        _keys: &'a [String],
        _changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn rebuild_all<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        _changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn settled_groups(&self, _table: &'static TableSpec) -> &'static [GroupId] {
        &[note_group::TITLE]
    }

    fn settle<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        _key: &'a str,
        _group: GroupId,
        versions: &'a [ConcurrentVersion],
        base: Option<&'a MergeBase>,
    ) -> SettleFuture<'a> {
        assert!(versions.iter().all(|version| {
            version.seq > 0
                && version
                    .context
                    .as_ref()
                    .is_some_and(|context| !context.covers(&version.writer, version.seq))
        }));
        let merged = base.map(|base| {
            let mut titles: Vec<&str> = versions.iter().map(|one| text(&one.value)).collect();
            titles.sort_unstable();
            titled(&format!("{}: {}", text(&base.value), titles.join(" and ")))
        });
        Box::pin(std::future::ready(Ok(merged)))
    }
}

fn merging(mut replica: Replica) -> Replica {
    replica.engine = Engine::with(
        &MANIFEST,
        test_adapters(),
        super::notes::with_notes_hooks(vault_hooks())
            .with(
                super::fixture::LISTS_TABLE,
                Box::new(super::fixture::FixtureHook),
            )
            .with(
                super::fixture::OVERRIDES_TABLE,
                Box::new(super::fixture::OverrideHook::default()),
            )
            .with(NOTES_TABLE, Box::new(MergeTitles)),
    )
    .unwrap();
    replica
}

async fn title(replica: &mut Replica) -> Option<String> {
    replica
        .scalar_text("SELECT title FROM quick_notes WHERE id = 'note-1'")
        .await
}

#[test]
fn settle_merges_concurrent_versions_against_one_base_on_every_replica() {
    block_on(async {
        let mut one = merging(Replica::new(0, 920).await);
        let mut two = merging(Replica::new(1, 920).await);
        create(&mut one, "First").await;
        edit(&mut one, "Second").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        let known_by_two = two.stored_vector().await;
        let ops = one.ops_since(&known_by_two).await;
        one.pull(&mut two).await;
        two.receive(&ops).await;
        two.apply_all().await.unwrap();
        let merged = Some("Second: Mine and Theirs".to_string());
        assert_eq!(title(&mut one).await, merged);
        assert_eq!(title(&mut two).await, merged);
        one.seal().await.unwrap();
        two.seal().await.unwrap();
        one.pull(&mut two).await;
        two.pull(&mut one).await;
        assert_eq!(title(&mut one).await, merged);
        assert_eq!(title(&mut two).await, merged);
    });
}

#[test]
fn settle_base_is_the_newest_version_both_saw() {
    block_on(async {
        for replica in &mut two_edits(921).await {
            assert_eq!(base(replica).await.as_deref(), Some("Second"));
        }
    });
}

#[test]
fn settle_base_is_none_between_two_newest_versions() {
    block_on(async {
        let [mut one, mut two] = replicas::<2>(922).await;
        create(&mut one, "First").await;
        two.pull(&mut one).await;
        edit(&mut one, "One").await;
        edit(&mut two, "Two").await;
        let sent = one.own_ops().await;
        one.pull(&mut two).await;
        two.receive(&sent).await;
        two.apply_all().await.unwrap();
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        two.pull(&mut one).await;
        for replica in [&mut one, &mut two] {
            assert_eq!(base(replica).await, None);
        }
    });
}

#[test]
fn settle_base_is_none_when_a_newer_one_was_evicted() {
    block_on(async {
        let [mut one, mut two] = two_edits(923).await;
        let newest = one
            .count("SELECT MAX(retained_order) FROM sync_merge_bases")
            .await;
        evict(&mut one.conn, newest).await.unwrap();
        assert_eq!(base(&mut one).await, None);
        assert_eq!(base(&mut two).await.as_deref(), Some("Second"));

        // The evicted version is older than what later versions start from.
        edit(&mut one, "Third").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine again").await;
        edit(&mut two, "Theirs again").await;
        one.pull(&mut two).await;
        two.pull(&mut one).await;
        for replica in [&mut one, &mut two] {
            assert_eq!(base(replica).await.as_deref(), Some("Third"));
        }
    });
}

#[test]
fn settle_base_is_none_for_three_versions() {
    block_on(async {
        let [mut one, mut two, mut three] = replicas::<3>(924).await;
        create(&mut one, "First").await;
        two.pull(&mut one).await;
        three.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        edit(&mut three, "Other").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await.as_deref(), Some("First"));
        one.pull(&mut three).await;
        assert_eq!(base(&mut one).await, None);
    });
}

#[test]
fn settle_base_is_none_for_a_collided_suspended_or_moved_row() {
    block_on(async {
        let [mut one, mut two] = two_edits(925).await;
        for (apply, undo) in [
            (
                "INSERT INTO sync_key_collisions (table_id, row_key, space_id, writer_id, seq)
                 SELECT table_id, row_key, space_id, zeroblob(16), 1 FROM sync_rows
                 WHERE row_key = 'note-1'",
                "DELETE FROM sync_key_collisions",
            ),
            (
                "INSERT INTO sync_space_closures (space_id, revision)
                 SELECT space_id, 1 FROM sync_rows WHERE row_key = 'note-1'",
                "DELETE FROM sync_space_closures",
            ),
            (
                "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 SELECT zeroblob(16), vault_id, 'shared', space_id, 1 FROM sync_spaces;
                 UPDATE sync_rows SET space_id = zeroblob(16) WHERE row_key = 'note-1'",
                "SELECT 1",
            ),
        ] {
            sqlx::raw_sql(apply).execute(&mut one.conn).await.unwrap();
            assert_eq!(base(&mut one).await, None, "{apply}");
            sqlx::raw_sql(undo).execute(&mut one.conn).await.unwrap();
            if undo != "SELECT 1" {
                assert_eq!(base(&mut one).await.as_deref(), Some("Second"));
            }
        }
        assert_eq!(base(&mut two).await.as_deref(), Some("Second"));
    });
}

#[test]
fn settle_base_is_none_for_a_writer_outside_the_space() {
    block_on(async {
        let [mut one, _] = two_edits(926).await;
        let mut versions = versions(&mut one).await;
        let creator = one.writer();
        let other = versions
            .iter_mut()
            .find(|version| version.writer != creator)
            .unwrap();
        other.writer = WriterId::from_slice(&[7; 16]).unwrap();
        assert_eq!(derived(&mut one, &versions).await, None);
    });
}

#[test]
fn settle_base_is_none_when_a_context_names_a_writer_outside_the_space() {
    block_on(async {
        let [mut one, _] = two_edits(927).await;
        let mut versions = versions(&mut one).await;
        for version in &mut versions {
            let mut context = version.context.take().unwrap();
            context.set(WriterId::from_slice(&[7; 16]).unwrap(), 1);
            version.context = Some(context);
        }
        assert_eq!(derived(&mut one, &versions).await, None);
    });
}

#[test]
fn settle_base_is_none_without_contexts_of_two_concurrent_versions() {
    block_on(async {
        let [mut one, _] = two_edits(928).await;
        let known = versions(&mut one).await;
        for index in 0..2 {
            let mut unknown = known.clone();
            unknown[index].context = None;
            assert_eq!(derived(&mut one, &unknown).await, None);
            let mut covering = known.clone();
            let other = (known[1 - index].writer, known[1 - index].seq);
            let mut context = covering[index].context.take().unwrap();
            context.advance(other.0, other.1);
            covering[index].context = Some(context);
            assert_eq!(derived(&mut one, &covering).await, None);
        }
    });
}

#[test]
fn settle_base_is_none_for_a_value_that_does_not_match_its_hash() {
    block_on(async {
        let [mut one, mut two] = two_edits(929).await;
        let forged = titled("Forged").encode();
        sqlx::query("UPDATE sync_merge_bases SET value_bytes = ?, value = ?")
            .bind(i64::try_from(forged.len()).unwrap())
            .bind(forged)
            .execute(&mut one.conn)
            .await
            .unwrap();
        assert_eq!(base(&mut one).await, None);
        assert_eq!(base(&mut two).await.as_deref(), Some("Second"));
    });
}

/// A removed device's edit that only one of two versions saw: a device that learned the removal
/// applied less than the versions it merges saw.
#[test]
fn settle_base_is_none_after_a_removal_the_versions_did_not_know() {
    block_on(async {
        let mut anchor = opt_in(Replica::anchor(0, 930).await);
        let mut removed = opt_in(Replica::new(1, 930).await);
        let mut one = opt_in(Replica::new(2, 930).await);
        let mut two = opt_in(Replica::new(3, 930).await);
        create(&mut one, "First").await;
        for replica in [&mut two, &mut removed, &mut anchor] {
            replica.pull(&mut one).await;
        }
        edit(&mut removed, "Late").await;
        one.pull(&mut removed).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        two.pull(&mut one).await;
        assert_eq!(base(&mut two).await.as_deref(), Some("First"));

        let device = removed.device_id.clone();
        anchor.remove(&device).await.unwrap();
        anchor.pull(&mut two).await;
        assert_eq!(base(&mut anchor).await, None);
        two.pull(&mut anchor).await;
        assert_eq!(base(&mut two).await, None);
    });
}

/// Both versions start from a removed device's edit. The device that rolled it back holds the
/// older version it restored, and the one yet to learn the removal holds the removed edit.
#[test]
fn settle_base_is_none_when_a_rollback_dropped_the_base() {
    block_on(async {
        let mut anchor = opt_in(Replica::anchor(0, 931).await);
        let mut removed = opt_in(Replica::new(1, 931).await);
        let mut one = opt_in(Replica::new(2, 931).await);
        let mut two = opt_in(Replica::new(3, 931).await);
        create(&mut one, "First").await;
        for replica in [&mut removed, &mut anchor] {
            replica.pull(&mut one).await;
        }
        edit(&mut removed, "Late").await;
        one.pull(&mut removed).await;
        two.pull(&mut removed).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await, None, "a third writer is not pinned");

        let device = removed.device_id.clone();
        anchor.remove(&device).await.unwrap();
        anchor.pull(&mut one).await;
        assert_eq!(base(&mut anchor).await, None);
        one.pull(&mut anchor).await;
        assert_eq!(base(&mut one).await, None);
    });
}

/// A restored version is current again while it is still retained, and one of the versions
/// never saw it.
#[test]
fn settle_base_is_never_a_restored_version() {
    block_on(async {
        let mut anchor = opt_in(Replica::anchor(0, 932).await);
        let mut removed = opt_in(Replica::new(1, 932).await);
        let mut one = opt_in(Replica::new(2, 932).await);
        let mut two = opt_in(Replica::new(3, 932).await);
        create(&mut one, "First").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        removed.pull(&mut one).await;
        edit(&mut removed, "Late").await;
        edit(&mut two, "Theirs").await;
        anchor.pull(&mut one).await;
        let mut learned = opt_in(Replica::new(4, 932).await);
        learned.pull(&mut removed).await;
        let device = removed.device_id.clone();
        anchor.remove(&device).await.unwrap();
        learned.pull(&mut anchor).await;
        learned.pull(&mut two).await;
        two.pull(&mut one).await;
        assert_eq!(base(&mut learned).await.as_deref(), Some("First"));
        assert_eq!(base(&mut two).await.as_deref(), Some("First"));
        let mine = "SELECT COUNT(*) FROM sync_merge_bases b JOIN sync_register_versions v
            USING (table_id, row_key, group_id, writer_id, seq)";
        assert_eq!(learned.count(mine).await, 1, "the restored one is retained");
        assert_eq!(two.count(mine).await, 0);
    });
}

/// An equivocating third writer can give two devices different operations at one sequence, and
/// a context names only the sequence.
#[test]
fn settle_base_is_none_when_a_third_writer_could_have_signed_two() {
    block_on(async {
        // The third writer's version is the base.
        let [mut one, mut two, mut third] = replicas::<3>(933).await;
        create(&mut third, "Third").await;
        one.pull(&mut third).await;
        two.pull(&mut third).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await, None);

        // The third writer could have written the row after the base.
        let [mut one, mut two, mut third] = replicas::<3>(934).await;
        create(&mut one, "First").await;
        two.pull(&mut one).await;
        third.pull(&mut one).await;
        note(&mut third, "note-2", "Elsewhere").await;
        one.pull(&mut third).await;
        two.pull(&mut third).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await, None);

        // Seen by the base's writer, it is pinned.
        let [mut one, mut two, mut third] = replicas::<3>(935).await;
        create(&mut third, "Third").await;
        one.pull(&mut third).await;
        edit(&mut one, "First").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await.as_deref(), Some("First"));
    });
}

/// Replicas of a space whose note has a forked edit that superseded "Kept". Both `kept` and
/// `released` hold every operation and the evidence, and know that the anchor confirmed the
/// branch. `released` learned that before it excluded the branch, so it restored nothing.
struct Released {
    anchor: Replica,
    kept: Replica,
    released: Replica,
    /// Wrote "First".
    author: Replica,
    /// Wrote "Kept" over "First".
    editor: Replica,
    /// Holds "First" only.
    other: Replica,
}

const NOTE_VERSIONS: &str = "SELECT COUNT(*) FROM sync_register_versions
    WHERE row_key = 'note-1' AND group_id = ";

async fn title_versions(replica: &mut Replica) -> i64 {
    replica
        .count(&format!("{NOTE_VERSIONS}{}", note_group::TITLE.get()))
        .await
}

/// The retained versions as `(writer, sequence, value hash)`.
async fn retained(replica: &mut Replica) -> Vec<(Vec<u8>, i64, Vec<u8>)> {
    sqlx::query_as(
        "SELECT writer_id, seq, value_hash FROM sync_merge_bases ORDER BY writer_id, seq",
    )
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

async fn stored_operations(replica: &mut Replica) -> Vec<(Vec<u8>, i64, String)> {
    sqlx::query_as("SELECT writer_id, seq, state FROM sync_ops ORDER BY writer_id, seq")
        .fetch_all(&mut replica.conn)
        .await
        .unwrap()
}

/// Builds [`Released`] with the engine `with` gives each replica.
async fn released(salt: u64, with: fn(Replica) -> Replica) -> Released {
    let mut anchor = with(Replica::anchor(0, salt).await);
    let mut made = Vec::new();
    for index in 1..=6 {
        made.push(with(Replica::new(index, salt).await));
    }
    let [
        mut author,
        mut editor,
        mut other,
        mut forked,
        mut kept,
        mut released,
    ]: [Replica; 6] = made.try_into().ok().unwrap();
    create(&mut author, "First").await;
    note(&mut forked, "note-3", "Shared").await;
    let mut clone = with(forked.clone_device().await);
    editor.pull(&mut author).await;
    other.pull(&mut author).await;
    edit(&mut editor, "Kept").await;
    for branch in [&mut forked, &mut clone] {
        branch.pull(&mut editor).await;
    }
    edit(&mut forked, "Branch").await;
    edit(&mut clone, "Other").await;
    for replica in [&mut anchor, &mut kept, &mut released] {
        replica.pull(&mut forked).await;
        assert_eq!(title(replica).await.as_deref(), Some("Branch"));
    }
    let confirmed = anchor.stored_vector().await;
    mark(&mut released, &confirmed).await;
    let branch = clone.own_ops().await;
    kept.receive(&branch).await;
    assert_eq!(kept.evidence().await.len(), 1);
    anchor.take_evidence(&mut kept).await;
    released.take_evidence(&mut kept).await;
    for replica in [&mut anchor, &mut kept, &mut released] {
        replica.apply_all().await.unwrap();
        assert_eq!(replica.evidence().await.len(), 1);
    }
    mark(&mut kept, &confirmed).await;
    Released {
        anchor,
        kept,
        released,
        author,
        editor,
        other,
    }
}

async fn mark(replica: &mut Replica, confirmed: &VersionVector) {
    replica
        .engine
        .record_anchor_marks(&mut replica.conn, &replica.ctx, ANCHOR_DEVICE_ID, confirmed)
        .await
        .unwrap();
}

/// Delivers everything, the anchor's publication of its state last, and requires one state.
async fn settled(made: Released) -> String {
    let Released {
        anchor,
        kept,
        released,
        author,
        editor,
        other,
    } = made;
    let mut replicas = vec![anchor, kept, released, author, editor, other];
    converge(&mut replicas).await;
    let expected = replicas[0].dump().await;
    for replica in &mut replicas {
        assert_eq!(replica.dump().await, expected, "replica {}", replica.index);
    }
    title(&mut replicas[0]).await.unwrap()
}

/// Nothing here merges or keeps bases: the exclusion of a confirmed branch alone leaves two
/// members that hold the same operations with another state, until the anchor publishes its own.
#[test]
fn members_that_excluded_a_confirmed_branch_differ_until_the_anchor_publishes_its_state() {
    block_on(async {
        let mut made = released(950, |replica| replica).await;
        for _ in 0..2 {
            made.kept.pull(&mut made.released).await;
            made.released.pull(&mut made.kept).await;
            assert_eq!(made.kept.seal().await.unwrap().sealed_ops, 0);
            assert_eq!(made.released.seal().await.unwrap().sealed_ops, 0);
        }
        assert_eq!(
            stored_operations(&mut made.kept).await,
            stored_operations(&mut made.released).await
        );
        for table in ["sync_fork_evidence", "sync_anchor_marks"] {
            let count = format!("SELECT COUNT(*) FROM {table}");
            assert!(made.kept.count(&count).await > 0, "{table}");
            assert!(made.released.count(&count).await > 0, "{table}");
        }
        assert_eq!(
            made.kept.count("SELECT COUNT(*) FROM sync_capture").await,
            0
        );
        assert_eq!(
            made.released
                .count("SELECT COUNT(*) FROM sync_capture")
                .await,
            0
        );
        assert_eq!(title(&mut made.kept).await.as_deref(), Some("Kept"));
        assert_eq!(title(&mut made.released).await.as_deref(), Some("Branch"));
        assert_eq!(title_versions(&mut made.kept).await, 1);
        assert_eq!(title_versions(&mut made.released).await, 0);

        assert_eq!(made.anchor.seal().await.unwrap().sealed_ops, 1);
        for replica in [&mut made.kept, &mut made.released] {
            replica.pull(&mut made.anchor).await;
        }
        assert_eq!(
            made.kept.dump().await,
            made.released.dump().await,
            "the anchor's one operation ends it"
        );
        assert_eq!(settled(made).await, "Branch");
    });
}

/// The bases of a device that restored nothing are those of every other device, so the two
/// merge one pair alike, or one of them does not hold the pair.
#[test]
fn settle_merges_a_pair_alike_on_a_device_that_released_what_a_fork_displaced() {
    block_on(async {
        // Both versions of the pair saw the version only one device still holds.
        let mut made = released(951, merging).await;
        assert_eq!(title_versions(&mut made.kept).await, 1);
        assert_eq!(title_versions(&mut made.released).await, 0);
        let bases = retained(&mut made.kept).await;
        assert_eq!(bases, retained(&mut made.released).await);
        assert_eq!(bases.len(), 2, "the first title and the restored one");
        made.other.pull(&mut made.editor).await;
        edit(&mut made.other, "Theirs").await;
        edit(&mut made.editor, "Mine").await;
        for replica in [&mut made.kept, &mut made.released] {
            replica
                .receive(&made.other.ops_since(&VersionVector::new()).await)
                .await;
            replica
                .receive(&made.editor.ops_since(&VersionVector::new()).await)
                .await;
            replica.apply_all().await.unwrap();
            assert_eq!(
                title(replica).await.as_deref(),
                Some("Kept: Mine and Theirs")
            );
        }
        assert_eq!(
            retained(&mut made.kept).await,
            retained(&mut made.released).await
        );
        assert_eq!(settled(made).await, "Kept: Mine and Theirs");

        // The pair holds the version itself, so the other device holds no pair.
        let mut made = released(952, merging).await;
        edit(&mut made.author, "Theirs").await;
        for replica in [&mut made.kept, &mut made.released] {
            replica.pull(&mut made.author).await;
        }
        let merged = Some("First: Kept and Theirs");
        assert_eq!(title(&mut made.kept).await.as_deref(), merged);
        assert_eq!(title(&mut made.released).await.as_deref(), Some("Theirs"));
        settled(made).await;

        // A pair beside the version, which only the device that released it holds as a pair.
        let mut made = released(953, merging).await;
        edit(&mut made.author, "Mine").await;
        edit(&mut made.other, "Theirs").await;
        for replica in [&mut made.kept, &mut made.released] {
            replica
                .receive(&made.author.ops_since(&VersionVector::new()).await)
                .await;
            replica
                .receive(&made.other.ops_since(&VersionVector::new()).await)
                .await;
            replica.apply_all().await.unwrap();
        }
        assert_eq!(title_versions(&mut made.kept).await, 3);
        assert_eq!(
            title(&mut made.released).await.as_deref(),
            Some("First: Mine and Theirs")
        );
        settled(made).await;
    });
}

/// A forked device keeps its own branch applied while every other device drops it.
#[test]
fn settle_base_is_none_on_the_branch_a_forked_device_keeps() {
    block_on(async {
        let [mut one, mut two, mut witness] = replicas::<3>(936).await;
        note(&mut one, "note-3", "Shared").await;
        let mut clone = one.clone_device().await;
        create(&mut one, "First").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await.as_deref(), Some("First"));

        note(&mut clone, "note-2", "Branch").await;
        let writer = one.writer();
        assert_eq!(clone.writer(), writer);
        witness.pull(&mut clone).await;
        let ops = one.own_ops().await;
        let outcomes = witness.receive(&ops).await;
        assert_eq!(witness.evidence().await.len(), 1, "{outcomes:?}");
        let taken = one.take_evidence(&mut witness).await;
        assert_eq!(taken, vec![EvidenceOutcome::Stored]);
        one.apply_once().await.unwrap();
        let state = log::writer(&mut one.conn, one.ctx.space, writer)
            .await
            .unwrap()
            .unwrap()
            .state;
        assert!(state.cutoff().is_some(), "{state:?}");
        assert_eq!(base(&mut one).await, None);
    });
}

/// A floor counts every earlier version as lost, and versions that start after it have a base.
#[test]
fn settle_base_is_none_below_the_floor() {
    block_on(async {
        let [mut one, mut two] = replicas::<2>(937).await;
        create(&mut one, "First").await;
        edit(&mut one, "Second").await;
        // Past the base, so the meet reaches an operation a lost version could be of.
        note(&mut one, "note-2", "Elsewhere").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        two.pull(&mut one).await;
        let space = one.ctx.space;
        lose_history(&mut one.conn, space).await.unwrap();
        assert_eq!(base(&mut one).await, None);
        assert_eq!(base(&mut two).await.as_deref(), Some("Second"));
        edit(&mut one, "Third").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine again").await;
        edit(&mut two, "Theirs again").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await.as_deref(), Some("Third"));
    });
}

/// The anchor, a device it removed without seeing its operations, and a replica that applied
/// the row only that device created, optionally past the bound of kept late operations.
async fn created_by_removed(salt: u64, past_bound: bool) -> [Replica; 3] {
    let mut anchor = opt_in(Replica::anchor(0, salt).await);
    let mut removed = opt_in(Replica::new(1, salt).await);
    let mut one = opt_in(Replica::new(2, salt).await);
    // Created by the anchor, so it stays and losing it cannot raise the floor instead.
    note(&mut anchor, "note-2", "Kept").await;
    removed.pull(&mut anchor).await;
    if past_bound {
        for index in 0..MAX_EXCLUDED_PER_WRITER {
            retitle(&mut removed, "note-2", &format!("Bound {index}")).await;
        }
    }
    create(&mut removed, "First").await;
    one.pull(&mut removed).await;
    let device = removed.device_id.clone();
    anchor.remove(&device).await.unwrap();
    [anchor, removed, one]
}

#[test]
fn settle_base_floor_rises_when_a_row_is_dropped() {
    block_on(async {
        let [mut anchor, _, mut one] = created_by_removed(938, false).await;
        assert_eq!(one.count(FLOOR).await, 0);
        assert_lost_with_row(&mut one, &mut anchor).await;
    });
}

/// Asserts that `replica`, learning a removal from `anchor`, loses the note's row and counts
/// everything it stored before as lost.
async fn assert_lost_with_row(replica: &mut Replica, anchor: &mut Replica) {
    let stored = replica.stored_vector().await;
    replica.pull(anchor).await;
    let rows = "SELECT COUNT(*) FROM sync_rows WHERE row_key = 'note-1'";
    assert_eq!(replica.count(rows).await, 0);
    for (writer, _) in stored.iter() {
        let floor = format!(
            "SELECT COUNT(*) FROM sync_merge_base_floor WHERE writer_id = x'{}'",
            writer.to_hex()
        );
        assert_eq!(replica.count(&floor).await, 1);
    }
}

#[test]
fn settle_base_floor_rises_when_an_operation_skips_a_row() {
    block_on(async {
        let [mut anchor, mut removed, mut one] = created_by_removed(939, true).await;
        edit(&mut one, "Mine").await;
        let mut learned = opt_in(Replica::new(3, 939).await);
        learned.pull(&mut anchor).await;
        assert_eq!(learned.count(FLOOR).await, 0);
        learned.receive(&removed.own_ops().await).await;
        learned.receive(&one.own_ops().await).await;
        learned.apply_all().await.unwrap();
        let floor = format!(
            "SELECT COALESCE(MAX(seq), 0) FROM sync_merge_base_floor WHERE writer_id = x'{}'",
            one.writer().to_hex()
        );
        let seq = one.applied_vector().await.get(&one.writer());
        assert_eq!(learned.count(&floor).await, i64::try_from(seq).unwrap());

        // A replica that applied the creation purges the row, which the edit would keep.
        let mut applied = opt_in(Replica::new(4, 939).await);
        applied.pull(&mut one).await;
        assert_eq!(applied.count(FLOOR).await, 0);
        assert_lost_with_row(&mut applied, &mut anchor).await;
    });
}

/// A replica that learned a removal, kept applying the row it hid, and then had the removal
/// lifted derives what a replica that never knew of it does.
#[test]
fn settle_base_is_the_same_after_a_lifted_removal_brings_a_row_back() {
    block_on(async {
        let Superseded {
            mut hub,
            mut contender,
            mut member,
            ..
        } = superseded(940).await;
        create(&mut member, "First").await;
        let mut one = opt_in(Replica::new(2, 940).await);
        let mut two = opt_in(Replica::new(3, 940).await);
        one.pull(&mut member).await;
        edit(&mut one, "Early").await;
        two.pull(&mut one).await;
        edit(&mut one, "Mine").await;
        edit(&mut two, "Theirs").await;
        one.pull(&mut two).await;
        assert_eq!(base(&mut one).await.as_deref(), Some("Early"));
        hub.sequence(remove_entry(&member.device_id))
            .await
            .unwrap()
            .unwrap();

        let mut lifted = opt_in(Replica::new(4, 940).await);
        lifted.pull(&mut hub).await;
        for operations in [
            member.own_ops().await,
            one.own_ops().await,
            two.own_ops().await,
        ] {
            lifted.receive(&operations).await;
            lifted.apply_all().await.unwrap();
        }
        lifted.receive(&contender.own_ops().await).await;
        lifted.apply_all().await.unwrap();
        let found = versions(&mut lifted).await;
        let derived = derived(&mut lifted, &found).await;
        assert_eq!(derived.as_deref(), Some("Early"));
    });
}

#[test]
fn settle_base_needs_everything_the_versions_saw() {
    block_on(async {
        let [mut one, _] = two_edits(941).await;
        let mut versions = versions(&mut one).await;
        let applied: VersionVector = one.applied_vector().await;
        let writer = one.writer();
        let seen = versions
            .iter_mut()
            .find(|version| version.writer == writer)
            .unwrap();
        let other = applied
            .iter()
            .map(|(writer, _)| writer)
            .find(|other| *other != writer)
            .unwrap();
        // A template writer, which only one of the versions saw further.
        let mut context = seen.context.take().unwrap();
        context.advance(other, applied.get(&other) + 1);
        seen.context = Some(context);
        assert_eq!(derived(&mut one, &versions).await, None);
    });
}
