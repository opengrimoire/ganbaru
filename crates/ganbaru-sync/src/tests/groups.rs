//! Apply groups across replicas: changes that only hold together and fill several operations
//! apply in one transaction once every operation of their group is stored, across store passes
//! and restarts, honest changes past the group bounds apply as a chain of bounded groups with no
//! repair sealed between them, and a writer that marks every operation as continuing cannot
//! hold back other writers, defer repairs for good, grow a group past its bounds, or show part
//! of a chain that never closes.

use std::collections::BTreeSet;
use std::time::Instant;

use ganbaru_sync_contracts::bounds::{
    MAX_GROUP_BYTES, MAX_HEADER_BYTES, MAX_OPERATIONS_PER_CHAIN, MAX_OPERATIONS_PER_GROUP,
};
use ganbaru_sync_contracts::{Change, Content, Envelope, Operation, WriterId, ends_group};

use super::block_on;
use super::calendar::{calendar_sql, event_sql};
use super::projects::{project_sql, task_sql};
use super::replica::{Replica, connection_from, converge, quoted, rank};
use crate::domains::music::MAX_DESCRIPTION_CHARS;

const CHILDREN: usize = 10;
const PARENT: &str = "task-p";
const NOW_MS: i64 = 1_800_000_000_000;

pub(super) async fn replicas(count: usize) -> Vec<Replica> {
    let mut replicas = Vec::with_capacity(count);
    for index in 0..count {
        replicas.push(Replica::new(index, 112).await);
    }
    replicas
}

fn child(index: usize) -> String {
    format!("task-c{index:02}")
}

/// The shared project with a parent task and [`CHILDREN`] root tasks, on every replica.
pub(super) async fn shared_tasks(count: usize) -> Vec<Replica> {
    let mut sql = project_sql();
    sql.push_str(&task_sql(PARENT, "Parent", 1));
    for index in 0..CHILDREN {
        let position = u32::try_from(index + 2).unwrap();
        sql.push_str(&task_sql(&child(index), "Child", position));
    }
    let mut replicas = replicas(count).await;
    replicas[0].exec(&sql).await;
    converge(&mut replicas).await;
    replicas
}

/// One edit that nests every child under the parent and gives each a description near the
/// longest allowed, so its changes only hold together and fill more than one operation.
pub(super) fn move_and_nest_sql() -> String {
    format!(
        "UPDATE project_tasks
         SET parent_task_id = {parent}, description = id || hex(zeroblob(30000))
         WHERE id LIKE 'task-c%';",
        parent = quoted(PARENT),
    )
}

/// Every task as `id>parent`, with `-` for a root task.
pub(super) async fn task_parents(replica: &mut Replica) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT id || '>' || coalesce(parent_task_id, '-') FROM project_tasks ORDER BY id",
    )
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

pub(super) fn nested() -> Vec<String> {
    let mut parents: Vec<String> = (0..CHILDREN)
        .map(|index| format!("{}>{PARENT}", child(index)))
        .collect();
    parents.push(format!("{PARENT}>-"));
    parents.sort();
    parents
}

pub(super) async fn assert_converged(replicas: &mut [Replica]) {
    let first = replicas[0].domain_dump().await;
    for replica in replicas.iter_mut().skip(1) {
        assert_eq!(
            replica.domain_dump().await,
            first,
            "replica {} diverged",
            replica.index
        );
    }
}

/// Operations of `writer` that `replica` stores and `known` lacks.
pub(super) async fn new_ops(
    replica: &mut Replica,
    known: &ganbaru_sync_contracts::VersionVector,
) -> Vec<Vec<u8>> {
    let writer = replica.writer();
    replica
        .ops_since(known)
        .await
        .into_iter()
        .filter(|bytes| Envelope::decode(bytes).unwrap().writer == writer)
        .collect()
}

pub(super) fn continues(bytes: &[u8]) -> bool {
    Envelope::decode(bytes)
        .unwrap()
        .operation()
        .unwrap()
        .header
        .group_continues
}

/// Sizes of the apply groups a receiver forms from one writer's consecutive operations.
fn group_sizes(ops: &[Vec<u8>]) -> Vec<usize> {
    let mut sizes = Vec::new();
    let (mut operations, mut bytes) = (0, 0);
    for op in ops {
        operations += 1;
        bytes += op.len();
        if ends_group(continues(op), operations, bytes) {
            sizes.push(operations);
            (operations, bytes) = (0, 0);
        }
    }
    if operations > 0 {
        sizes.push(operations);
    }
    sizes
}

pub(super) async fn applied_seq(replica: &mut Replica, writer: &WriterId) -> u64 {
    replica.applied_vector().await.get(writer)
}

#[test]
fn projects_move_and_nest_split_by_bytes_applies_in_one_transaction() {
    block_on(async {
        let mut replicas = shared_tasks(2).await;
        let known = replicas[1].stored_vector().await;
        replicas[0].exec(&move_and_nest_sql()).await;
        let sealed = replicas[0].seal().await.unwrap();
        assert!(!sealed.more, "the edit should seal in one call");
        let ops = new_ops(&mut replicas[0], &known).await;
        assert!(ops.len() >= 2, "the edit should fill several operations");
        let flags: Vec<bool> = ops.iter().map(|op| continues(op)).collect();
        assert!(flags[..ops.len() - 1].iter().all(|flag| *flag), "{flags:?}");
        assert!(
            !flags[ops.len() - 1],
            "the last operation should close the group"
        );
        assert_eq!(group_sizes(&ops), vec![ops.len()]);

        replicas[1].receive(&ops).await;
        let report = replicas[1].apply_once().await.unwrap();
        assert_eq!(report.applied, ops.len());
        assert!(
            report.seal.as_ref().is_none_or(|seal| seal.sealed_ops == 0),
            "a whole group should need no repair: {:?}",
            report.seal
        );
        assert_eq!(task_parents(&mut replicas[1]).await, nested());
        assert_eq!(replicas[1].seal().await.unwrap().sealed_ops, 0);
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
    });
}

#[test]
fn a_group_stored_over_two_passes_with_a_restart_applies_only_once_whole() {
    block_on(async {
        let mut replicas = shared_tasks(2).await;
        let writer = replicas[0].writer();
        let known = replicas[1].stored_vector().await;
        replicas[0].exec(&move_and_nest_sql()).await;
        replicas[0].seal().await.unwrap();
        let ops = new_ops(&mut replicas[0], &known).await;
        assert!(ops.len() >= 2, "the edit should fill several operations");
        let (head, tail) = ops.split_at(ops.len() - 1);

        let before = applied_seq(&mut replicas[1], &writer).await;
        let parents = task_parents(&mut replicas[1]).await;
        replicas[1].receive(head).await;
        let reports = replicas[1].apply_all().await.unwrap();
        assert!(
            reports.iter().all(|report| report.applied == 0),
            "{reports:?}"
        );
        assert_eq!(applied_seq(&mut replicas[1], &writer).await, before);
        assert_eq!(task_parents(&mut replicas[1]).await, parents);

        let snapshot = replicas[1].snapshot().await;
        replicas[1].conn = connection_from(&snapshot).await;
        replicas[1].receive(tail).await;
        let report = replicas[1].apply_once().await.unwrap();
        assert_eq!(report.applied, ops.len());
        assert_eq!(
            applied_seq(&mut replicas[1], &writer).await,
            before + u64::try_from(ops.len()).unwrap()
        );
        assert_eq!(task_parents(&mut replicas[1]).await, nested());
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
    });
}

fn insert_item(index: usize) -> String {
    insert_keyed_item(&item_id(index), &identity(index))
}

fn item_id(index: usize) -> String {
    format!("music-item-{index:05}")
}

fn identity(index: usize) -> String {
    format!("local:{index:05}")
}

pub(super) fn insert_keyed_item(id: &str, identity: &str) -> String {
    format!(
        "INSERT INTO music_library_items
            (id, identity_key, source_kind, media_kind, original_title, discovered_at_ms, updated_at_ms)
         VALUES ({id}, {identity}, 'local-file', 'audio', 'Track', {NOW_MS}, {NOW_MS});",
        identity = quoted(identity),
        id = quoted(id),
    )
}

/// Characters of each metadata field a refresh rewrites, the longest allowed.
const METADATA_CHARS: usize = MAX_DESCRIPTION_CHARS;

/// A local media refresh that rewrites the metadata of every item in one transaction. Updates
/// of a table with a unique rule only hold together, so they seal as one group.
fn refresh_sql() -> String {
    refresh_fields_sql(
        &["original_title", "original_artist", "original_album"],
        METADATA_CHARS,
    )
}

/// A refresh that rewrites `columns` of every item with values of `chars` characters.
fn refresh_fields_sql(columns: &[&str], chars: usize) -> String {
    let field = format!("substr(id || hex(zeroblob({chars})), 1, {chars})");
    let set: String = columns
        .iter()
        .map(|column| format!("{column} = {field}, "))
        .collect();
    format!(
        "UPDATE music_library_items SET {set} metadata_resolved = 1, updated_at_ms = {};",
        NOW_MS + 1,
    )
}

/// Events of the calendar test, each with a description long enough that two fill an operation.
const EVENTS: usize = 8;
/// Characters of each rewritten event description.
const EVENT_DESCRIPTION_CHARS: usize = 200_000;

fn event_id(index: usize) -> String {
    format!("event-{index}")
}

fn event_uid(index: usize) -> String {
    format!("uid-{index}")
}

/// One edit that moves the import uid of the last event to the first and rewrites every
/// description. The first event seals in the first group and the last event in a later one,
/// so between them a receiver holds two events with one uid, which it hides as duplicates.
fn move_uid_sql() -> String {
    let last = EVENTS - 1;
    format!(
        "UPDATE calendar_events SET source_uid = {moved} WHERE id = {last_id};
         UPDATE calendar_events SET source_uid = {taken} WHERE id = {first_id};
         UPDATE calendar_events
         SET description = substr(id || hex(zeroblob({chars})), 1, {chars}),
             updated_at = '2027-01-02T00:00:00.000Z';",
        moved = quoted("uid-moved"),
        taken = quoted(&event_uid(last)),
        last_id = quoted(&event_id(last)),
        first_id = quoted(&event_id(0)),
        chars = EVENT_DESCRIPTION_CHARS,
    )
}

async fn event_text(replica: &mut Replica, column: &str, index: usize) -> Option<String> {
    replica
        .scalar_text(&format!(
            "SELECT {column} FROM calendar_events WHERE id = {}",
            quoted(&event_id(index))
        ))
        .await
}

#[test]
fn a_unique_value_moved_across_a_group_cut_seals_no_repair() {
    block_on(async {
        let mut replicas = replicas(2).await;
        let mut setup = calendar_sql();
        for index in 0..EVENTS {
            setup.push_str(&event_sql(&event_id(index), &event_uid(index), "Event"));
        }
        replicas[0].exec(&setup).await;
        converge(&mut replicas).await;
        let known = replicas[1].stored_vector().await;
        replicas[0].exec(&move_uid_sql()).await;
        replicas[0].seal().await.unwrap();
        let ops = new_ops(&mut replicas[0], &known).await;
        let sizes = group_sizes(&ops);
        assert!(sizes.len() >= 2, "the edit should span groups: {sizes:?}");

        let own = replicas[1].own_ops().await.len();
        replicas[1].receive(&ops).await;
        let report = replicas[1].apply_once().await.unwrap();
        assert_eq!(report.applied, sizes[0]);
        // The cut separates the two events: the first group gave the first event the last
        // one's uid, so the last event is hidden as its duplicate until a later group.
        let length = "CAST(length(description) AS TEXT)";
        let rewritten = event_text(&mut replicas[1], length, 0).await;
        assert_eq!(rewritten, Some(EVENT_DESCRIPTION_CHARS.to_string()));
        assert_eq!(event_text(&mut replicas[1], "id", EVENTS - 1).await, None);
        assert_eq!(report.seal.map_or(0, |seal| seal.sealed_ops), 0);
        assert_eq!(
            replicas[1].own_ops().await.len(),
            own,
            "no repair is sealed between groups of one chain"
        );

        replicas[1].apply_all().await.unwrap();
        assert_eq!(replicas[1].own_ops().await.len(), own);
        assert_eq!(
            event_text(&mut replicas[1], "source_uid", 0).await,
            Some(event_uid(EVENTS - 1))
        );
        assert_eq!(
            event_text(&mut replicas[1], "source_uid", EVENTS - 1)
                .await
                .as_deref(),
            Some("uid-moved")
        );
        let events = replicas[1]
            .count("SELECT count(*) FROM calendar_events")
            .await;
        assert_eq!(events, i64::try_from(EVENTS).unwrap());
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
    });
}

#[test]
fn an_honest_chain_past_the_group_bounds_seals_no_repair_between_its_groups() {
    block_on(async {
        let mut replicas = replicas(2).await;
        // Enough items that their rewritten metadata spans two groups by bytes.
        let items = 2 * MAX_GROUP_BYTES / (3 * METADATA_CHARS) + 2;
        let discovery: String = (0..items).map(insert_item).collect();
        replicas[0].exec(&discovery).await;
        converge(&mut replicas).await;
        let known = replicas[1].stored_vector().await;
        replicas[0].exec(&refresh_sql()).await;
        let sealed = replicas[0].seal().await.unwrap();
        assert!(!sealed.more, "the refresh should seal in one call");
        let ops = new_ops(&mut replicas[0], &known).await;
        let sizes = group_sizes(&ops);
        assert!(
            sizes.len() >= 2,
            "the refresh should span bounded groups: {sizes:?}"
        );
        // The sender kept the chain open; the byte bound ended the first group.
        assert!(ops[..ops.len() - 1].iter().all(|op| continues(op)));
        let first_bytes: usize = ops[..sizes[0]].iter().map(Vec::len).sum();
        assert!(first_bytes >= MAX_GROUP_BYTES);

        let own = replicas[1].own_ops().await.len();
        replicas[1].receive(&ops).await;
        let report = replicas[1].apply_once().await.unwrap();
        assert_eq!(report.applied, sizes[0]);
        assert!(report.more);
        assert_eq!(report.seal.map_or(0, |seal| seal.sealed_ops), 0);
        assert_eq!(
            replicas[1].own_ops().await.len(),
            own,
            "no repair is sealed between groups of one chain"
        );
        replicas[1].apply_all().await.unwrap();
        assert_eq!(replicas[1].own_ops().await.len(), own);
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        let refreshed = replicas[1]
            .count("SELECT count(*) FROM music_library_items WHERE metadata_resolved = 1")
            .await;
        assert_eq!(refreshed, i64::try_from(items).unwrap());
    });
}

/// Stores `ops` on `to` and applies everything ready, returning how many operations applied.
pub(super) async fn take(to: &mut Replica, ops: &[Vec<u8>]) -> usize {
    to.receive(ops).await;
    let reports = to.apply_all().await.unwrap();
    reports.iter().map(|report| report.applied).sum()
}

/// Inserts an item on each of two replicas under one identity key and delivers the second's to
/// the third, which hides one of them as a duplicate. Returns the operations the third sealed.
async fn duplicate_on(replicas: &mut [Replica], key: &str) -> usize {
    replicas[2]
        .exec(&insert_keyed_item(&format!("music-dup-a-{key}"), key))
        .await;
    replicas[2].seal().await.unwrap();
    let known = replicas[2].stored_vector().await;
    replicas[1]
        .exec(&insert_keyed_item(&format!("music-dup-b-{key}"), key))
        .await;
    replicas[1].seal().await.unwrap();
    let ops = new_ops(&mut replicas[1], &known).await;
    let own = replicas[2].own_ops().await.len();
    replicas[2].receive(&ops).await;
    replicas[2].apply_all().await.unwrap();
    let hidden = replicas[2]
        .count(&format!(
            "SELECT count(*) FROM music_library_items WHERE identity_key = {}",
            quoted(key)
        ))
        .await;
    assert_eq!(hidden, 1, "one of the duplicates is hidden");
    replicas[2].own_ops().await.len() - own
}

#[test]
fn a_stalled_chain_applies_nothing_and_defers_no_repair_of_other_writers() {
    block_on(async {
        let mut replicas = replicas(3).await;
        for (index, replica) in replicas.iter_mut().enumerate() {
            replica.exec(&insert_note(index, 9_999)).await;
        }
        converge(&mut replicas).await;
        let hostile = replicas[0].writer();
        let boundary = applied_seq(&mut replicas[2], &hostile).await;
        let forged = continuing_ops(&mut replicas[0], MAX_OPERATIONS_PER_CHAIN).await;
        // A full group of continuing operations arrives and the writer goes silent.
        let (open, rest) = forged.split_at(MAX_OPERATIONS_PER_GROUP);
        assert_eq!(take(&mut replicas[2], open).await, 0);
        assert_eq!(notes_of(&mut replicas[2], 0).await, 1, "no part is visible");
        assert_eq!(applied_seq(&mut replicas[2], &hostile).await, boundary);

        assert!(
            duplicate_on(&mut replicas, "local:dup-1").await > 0,
            "a chain that is not closed defers no repair"
        );

        // The chain bound closes the chain once the rest is stored, and all of it applies.
        assert_eq!(take(&mut replicas[2], rest).await, forged.len());
        assert_eq!(
            notes_of(&mut replicas[2], 0).await,
            i64::try_from(forged.len() + 1).unwrap()
        );
        assert!(duplicate_on(&mut replicas, "local:dup-2").await > 0);
        replicas[2].check_invariants().await;
    });
}

pub(super) fn insert_note(writer: usize, index: usize) -> String {
    format!(
        "INSERT INTO quick_notes (id, title, order_key) VALUES ({}, 'Note', {});",
        quoted(&format!("note-{writer}-{index:04}")),
        quoted(&rank(u32::try_from(writer * 10_000 + index + 1).unwrap())),
    )
}

/// `count` operations of one note each, sealed by `replica` and then re-sealed with every
/// operation marking its group as continuing, chained after the replica's earlier operations.
pub(super) async fn continuing_ops(replica: &mut Replica, count: usize) -> Vec<Vec<u8>> {
    flagged_ops(replica, &vec![true; count]).await
}

/// One operation of one note per flag, sealed by `replica` and then re-sealed with each
/// operation marking its group with its flag, chained after the replica's earlier operations.
pub(super) async fn flagged_ops(replica: &mut Replica, flags: &[bool]) -> Vec<Vec<u8>> {
    let count = flags.len();
    let known = replica.stored_vector().await;
    let previous = replica
        .own_ops()
        .await
        .pop()
        .expect("the replica has sealed");
    for index in 0..count {
        replica.exec(&insert_note(replica.index, index)).await;
        assert_eq!(replica.seal().await.unwrap().sealed_ops, 1);
    }
    let ops = new_ops(replica, &known).await;
    assert_eq!(ops.len(), count);
    reseal_chain(replica, &previous, &ops, flags, |_, _| {})
}

/// Re-seals `ops`, which `replica` sealed right after `previous`, as one chain whose operations
/// mark their groups with `flags`, after `forge` changes each, as a writer may sign anything.
pub(super) fn reseal_chain(
    replica: &Replica,
    previous: &[u8],
    ops: &[Vec<u8>],
    flags: &[bool],
    mut forge: impl FnMut(usize, &mut Operation),
) -> Vec<Vec<u8>> {
    assert_eq!(ops.len(), flags.len());
    let mut previous_hash = Envelope::decode(previous).unwrap().hash();
    let mut forged = Vec::with_capacity(ops.len());
    for (index, (bytes, flag)) in ops.iter().zip(flags).enumerate() {
        let mut operation = Envelope::decode(bytes).unwrap().operation().unwrap();
        assert!(matches!(operation.content, Content::Changes(_)));
        operation.header.group_continues = *flag;
        operation.previous_hash = previous_hash;
        forge(index, &mut operation);
        let sealed = operation.seal(&replica.identity.key).unwrap();
        previous_hash = sealed.hash();
        forged.push(sealed.into_bytes());
    }
    forged
}

pub(super) async fn notes_of(replica: &mut Replica, writer: usize) -> i64 {
    replica
        .count(&format!(
            "SELECT count(*) FROM quick_notes WHERE id LIKE 'note-{writer}-%'"
        ))
        .await
}

#[test]
fn a_group_that_never_closes_holds_back_only_its_writer() {
    block_on(async {
        let mut replicas = replicas(3).await;
        for (index, replica) in replicas.iter_mut().take(2).enumerate() {
            replica.exec(&insert_note(index, 9_999)).await;
        }
        converge(&mut replicas).await;
        let hostile = replicas[0].writer();
        let boundary = applied_seq(&mut replicas[2], &hostile).await;
        let forged = continuing_ops(&mut replicas[0], 5).await;
        let known = replicas[2].stored_vector().await;
        replicas[1].exec(&insert_note(1, 0)).await;
        replicas[1].seal().await.unwrap();
        let honest = new_ops(&mut replicas[1], &known).await;

        replicas[2].receive(&forged).await;
        replicas[2].receive(&honest).await;
        let reports = replicas[2].apply_all().await.unwrap();
        assert_eq!(
            reports.iter().map(|report| report.applied).sum::<usize>(),
            honest.len()
        );
        assert_eq!(notes_of(&mut replicas[2], 1).await, 2);
        assert_eq!(notes_of(&mut replicas[2], 0).await, 1);
        assert_eq!(applied_seq(&mut replicas[2], &hostile).await, boundary);
        replicas[2].check_invariants().await;
    });
}

#[test]
fn a_writer_marking_every_operation_continuing_forms_groups_of_the_operation_bound() {
    block_on(async {
        let mut replicas = replicas(2).await;
        replicas[0].exec(&insert_note(0, 9_999)).await;
        converge(&mut replicas).await;
        let hostile = replicas[0].writer();
        let boundary = applied_seq(&mut replicas[1], &hostile).await;
        // Only the last operation closes the chain, so the bound alone cuts the groups.
        let mut flags = vec![true; MAX_OPERATIONS_PER_GROUP + 1];
        flags[MAX_OPERATIONS_PER_GROUP] = false;
        let forged = flagged_ops(&mut replicas[0], &flags).await;
        assert_eq!(
            group_sizes(&forged),
            vec![MAX_OPERATIONS_PER_GROUP, 1],
            "the operation bound should end the first group"
        );

        replicas[1].receive(&forged).await;
        let report = replicas[1].apply_once().await.unwrap();
        assert_eq!(report.applied, MAX_OPERATIONS_PER_GROUP);
        replicas[1].apply_all().await.unwrap();
        let chain = u64::try_from(forged.len()).unwrap();
        assert_eq!(
            applied_seq(&mut replicas[1], &hostile).await,
            boundary + chain
        );
        assert_eq!(
            notes_of(&mut replicas[1], 0).await,
            i64::try_from(forged.len() + 1).unwrap()
        );
        replicas[1].check_invariants().await;
    });
}

/// Prints the operations, bytes, and receiver groups of one writer's chain from `edit`, and the
/// time of every apply call that takes it in.
async fn measure_chain(label: &str, author: &mut Replica, reader: &mut Replica, edit: &str) {
    let known = reader.stored_vector().await;
    author.exec(edit).await;
    let started = Instant::now();
    let mut seals = 0;
    loop {
        seals += 1;
        if !author.seal().await.unwrap().more {
            break;
        }
    }
    let sealing = started.elapsed();
    let ops = new_ops(author, &known).await;
    let bytes: usize = ops.iter().map(Vec::len).sum();
    let largest = ops.iter().map(Vec::len).max().unwrap_or(0);
    let most_changes = ops
        .iter()
        .map(
            |op| match Envelope::decode(op).unwrap().operation().unwrap().content {
                Content::Changes(changes) => changes.len(),
                _ => 0,
            },
        )
        .max()
        .unwrap_or(0);
    let chain = ops.iter().take_while(|op| continues(op)).count() + 1;
    println!(
        "{label}: {} operations, {bytes} bytes, largest {largest}, most changes {most_changes}, \
         sealed in {seals} calls over {sealing:?}, continuing chain {chain}, groups {:?}",
        ops.len(),
        group_sizes(&ops),
    );
    measure_apply(reader, &ops).await;
}

/// Stores `ops` on `reader` and prints what each apply call takes until nothing is left.
async fn measure_apply(reader: &mut Replica, ops: &[Vec<u8>]) {
    reader.receive(ops).await;
    loop {
        let started = Instant::now();
        let report = reader.apply_once().await.unwrap();
        println!(
            "  apply: {} operations, {} changes, {} sealed in {:?}",
            report.applied,
            report.changes,
            report.seal.as_ref().map_or(0, |seal| seal.sealed_ops),
            started.elapsed()
        );
        if !report.more {
            break;
        }
    }
}

/// The largest group a writer can force: the smallest changes a table with a unique rule seals
/// at the wire limits, over edits whose operations are re-sealed as one chain, so only the
/// group bounds end it. Prints the group and what applying it takes.
async fn measure_hostile_group(author: &mut Replica, reader: &mut Replica) {
    let known = reader.stored_vector().await;
    let previous = author.own_ops().await.pop().expect("the author has sealed");
    let mut ops = Vec::new();
    while ops.iter().map(Vec::len).sum::<usize>() < 2 * MAX_GROUP_BYTES
        && ops.len() <= MAX_OPERATIONS_PER_GROUP
    {
        author
            .exec("UPDATE music_library_items SET updated_at_ms = updated_at_ms + 1;")
            .await;
        while author.seal().await.unwrap().more {}
        ops = new_ops(author, &known).await;
    }
    let forged = reseal_chain(author, &previous, &ops, &vec![true; ops.len()], |_, _| {});
    println!(
        "hostile group: {} operations, {} bytes, groups {:?}",
        forged.len(),
        forged.iter().map(Vec::len).sum::<usize>(),
        group_sizes(&forged),
    );
    measure_apply(reader, &forged).await;
}

const SHORT_FIELDS: [&str; 3] = ["original_title", "original_artist", "original_album"];

/// Measures the chains of a dense Music library refresh and of operations near the wire bounds:
/// `cargo test -p ganbaru-sync --lib --release chain_sizes -- --ignored --nocapture`.
#[test]
#[ignore = "measurements are meaningful only in the release profile"]
fn chain_sizes_are_measured() {
    block_on(async {
        // The dense Music fixture: 6,000 items with short titles, artists, and albums.
        let mut dense_pair = replicas(2).await;
        let (author, reader) = dense_pair.split_at_mut(1);
        let discovery: String = (0..6_000).map(insert_item).collect();
        measure_chain(
            "dense discovery",
            &mut author[0],
            &mut reader[0],
            &discovery,
        )
        .await;
        let refresh = refresh_fields_sql(&SHORT_FIELDS, 18);
        measure_chain("dense refresh", &mut author[0], &mut reader[0], &refresh).await;
        let longest = refresh_fields_sql(&SHORT_FIELDS, METADATA_CHARS);
        measure_chain("longest refresh", &mut author[0], &mut reader[0], &longest).await;
        // Last on this pair: the reader then holds forged operations the author never stored.
        measure_hostile_group(&mut author[0], &mut reader[0]).await;

        // One field near 440 characters per change fills operations near both wire bounds.
        let mut wide_pair = replicas(2).await;
        let (author, reader) = wide_pair.split_at_mut(1);
        let discovery: String = (0..4_096).map(insert_item).collect();
        measure_chain("wide discovery", &mut author[0], &mut reader[0], &discovery).await;
        let wide = refresh_fields_sql(&["original_title"], 440);
        measure_chain("wide refresh", &mut author[0], &mut reader[0], &wide).await;
    });
}

/// Items of the take-back measurement, each a distinct row the chain's groups leave deferred.
const TAKE_BACK_ITEMS: usize = 16_384;

/// Measures the apply calls of a multi-group chain over many distinct rows, whose final calls
/// take the deferred rows back:
/// `cargo test -p ganbaru-sync --lib --release take_back_is_measured -- --ignored --nocapture`.
#[test]
#[ignore = "measurements are meaningful only in the release profile"]
fn take_back_is_measured() {
    block_on(async {
        let mut pair = replicas(2).await;
        let discovery: String = (0..TAKE_BACK_ITEMS).map(insert_item).collect();
        pair[0].exec(&discovery).await;
        converge(&mut pair).await;
        let (author, reader) = pair.split_at_mut(1);
        let (author, reader) = (&mut author[0], &mut reader[0]);
        let known = reader.stored_vector().await;
        author.exec(&refresh_fields_sql(&SHORT_FIELDS, 18)).await;
        while author.seal().await.unwrap().more {}
        let ops = new_ops(author, &known).await;
        println!(
            "take-back chain: {} items, {} operations, {} bytes, groups {:?}",
            TAKE_BACK_ITEMS,
            ops.len(),
            ops.iter().map(Vec::len).sum::<usize>(),
            group_sizes(&ops),
        );
        reader.receive(&ops).await;
        loop {
            let deferred = reader.count(DEFERRED_ROWS).await;
            let started = Instant::now();
            let report = reader.apply_once().await.unwrap();
            println!(
                "  apply: {} operations, {} changes, {deferred} deferred rows before, in {:?}",
                report.applied,
                report.changes,
                started.elapsed()
            );
            if !report.more {
                break;
            }
        }
        assert_eq!(reader.count(DEFERRED_ROWS).await, 0);
    });
}

/// Rows a receiver keeps deferred for a later engine write.
const DEFERRED_ROWS: &str = "SELECT count(*) FROM sync_stale_rows";

#[test]
fn a_planned_row_brings_every_row_nested_under_it() {
    block_on(async {
        let mut replicas = shared_tasks(2).await;
        replicas[0].exec(&move_and_nest_sql()).await;
        replicas[0].seal().await.unwrap();
        converge(&mut replicas).await;
        let replica = &mut replicas[1];
        let table = replica
            .engine
            .manifest()
            .table_named("project_tasks")
            .expect("the manifest replicates project tasks")
            .id;
        let mut batch = crate::merge::Batch::load(&mut replica.conn, replica.ctx.space)
            .await
            .unwrap();
        batch.dirty.insert((table, PARENT.to_owned()));
        let mut visibility = crate::visibility::Visibility::load(
            &replica.engine,
            &mut replica.conn,
            &mut batch.dirty,
            crate::visibility::DeriveScope::All,
        )
        .await
        .unwrap();
        crate::repair::expand_references(
            &replica.engine,
            &mut replica.conn,
            &mut batch,
            &mut visibility,
        )
        .await
        .unwrap();
        // One listed row plans every child nested under it.
        let mut expected: BTreeSet<_> = (0..CHILDREN).map(|index| (table, child(index))).collect();
        expected.insert((table, PARENT.to_owned()));
        let planned: BTreeSet<_> = batch
            .dirty
            .iter()
            .filter(|(dirty, _)| *dirty == table)
            .cloned()
            .collect();
        assert_eq!(planned, expected);
    });
}

/// Bytes of one boundary task id. A move of such a task takes [`MOVE_BYTES`] of the header.
const BOUNDARY_ID_BYTES: usize = 115;
/// Header bytes of one task move: its table, key, action, mask, and one group hash.
const MOVE_BYTES: usize = 2 + 1 + BOUNDARY_ID_BYTES + 1 + 8 + 32;
/// Moves that fill a header without dependencies and without the flags byte to its last byte.
const FILLING_MOVES: usize = 412;
/// Nests every boundary task under the parent, as changes that only hold together.
const MOVE_ALL_SQL: &str =
    "UPDATE project_tasks SET parent_task_id = 'task-p' WHERE id LIKE 'task-0%';";

const _: () = assert!(28 + FILLING_MOVES * MOVE_BYTES == MAX_HEADER_BYTES);

/// An author whose sealed operations need no dependencies, holding `tasks` boundary root tasks,
/// and a reader with the same rows. The first `short` tasks have an id one byte shorter.
async fn boundary_tasks(tasks: usize, short: usize) -> (Replica, Replica) {
    let mut sql = project_sql();
    sql.push_str(&task_sql(PARENT, "Parent", 1));
    for index in 0..tasks {
        let digits = BOUNDARY_ID_BYTES - "task-".len() - usize::from(index < short);
        let position = u32::try_from(index + 2).unwrap();
        sql.push_str(&task_sql(
            &format!("task-{index:0digits$}"),
            "Child",
            position,
        ));
    }
    let mut author = Replica::new(0, 112).await;
    let mut reader = Replica::new(1, 112).await;
    author.exec(&sql).await;
    while author.seal().await.unwrap().more {}
    reader.pull(&mut author).await;
    (author, reader)
}

/// Header bytes, changes, and group flag of each operation.
fn header_shapes(ops: &[Vec<u8>]) -> Vec<(usize, usize, bool)> {
    ops.iter()
        .map(|bytes| {
            let envelope = Envelope::decode(bytes).unwrap();
            let operation = envelope.operation().unwrap();
            let Content::Changes(changes) = &operation.content else {
                panic!("the operation carries changes");
            };
            (
                envelope.header.len(),
                changes.len(),
                operation.header.group_continues,
            )
        })
        .collect()
}

#[test]
fn a_group_that_fills_headers_to_the_bound_seals_and_applies_whole() {
    let flagged = |changes: usize| 29 + changes * MOVE_BYTES;
    let last = |changes: usize| 28 + changes * MOVE_BYTES;
    // Tasks, tasks with a shorter id, and the operations their move seals as.
    let cases = [
        // The moves that fit without the flags byte leave one more for the next operation.
        (
            FILLING_MOVES + 1,
            0,
            vec![
                (flagged(FILLING_MOVES - 1), FILLING_MOVES - 1, true),
                (last(2), 2, false),
            ],
        ),
        // A continuing operation whose header takes every byte of the bound.
        (
            FILLING_MOVES + 1,
            1,
            vec![(MAX_HEADER_BYTES, FILLING_MOVES, true), (last(1), 1, false)],
        ),
        // A last operation that fits only without the flags byte splits as well.
        (
            FILLING_MOVES,
            0,
            vec![
                (flagged(FILLING_MOVES - 1), FILLING_MOVES - 1, true),
                (last(1), 1, false),
            ],
        ),
        // The fullest last operation.
        (
            FILLING_MOVES,
            1,
            vec![(MAX_HEADER_BYTES - 1, FILLING_MOVES, false)],
        ),
    ];
    block_on(async {
        for (tasks, short, shapes) in cases {
            let (mut author, mut reader) = boundary_tasks(tasks, short).await;
            let known = reader.stored_vector().await;
            author.exec(MOVE_ALL_SQL).await;
            author.seal().await.unwrap();
            let ops = new_ops(&mut author, &known).await;
            assert_eq!(header_shapes(&ops), shapes, "{tasks} tasks, {short} short");

            assert_eq!(take(&mut reader, &ops).await, ops.len());
            let parents = task_parents(&mut author).await;
            assert_eq!(
                parents
                    .iter()
                    .filter(|row| row.ends_with(&format!(">{PARENT}")))
                    .count(),
                tasks
            );
            assert_eq!(task_parents(&mut reader).await, parents);
            reader.check_invariants().await;
        }
    });
}

#[test]
fn a_replayed_operation_that_fills_its_header_without_flags_splits_into_one_group() {
    block_on(async {
        let (mut author, mut reader) = boundary_tasks(FILLING_MOVES, 0).await;
        let mut witness = author.clone_installation(4).await;
        let mut clone = author.clone_installation(3).await;
        let old = author.writer();
        let keep_through = author.stored_vector().await.get(&old);
        let known = author.stored_vector().await;
        let previous = author.own_ops().await.pop().unwrap();

        // Every move in one signed operation, as a seal that left the flags byte out of its
        // estimate fills it.
        let mut source = author.clone_installation(2).await;
        source.exec(MOVE_ALL_SQL).await;
        source.seal().await.unwrap();
        let split = new_ops(&mut source, &known).await;
        let moves: Vec<Change> = split
            .iter()
            .flat_map(|bytes| {
                match Envelope::decode(bytes)
                    .unwrap()
                    .operation()
                    .unwrap()
                    .content
                {
                    Content::Changes(changes) => changes,
                    _ => Vec::new(),
                }
            })
            .collect();
        let full = reseal_chain(&source, &previous, &split[..1], &[false], |_, operation| {
            operation.content = Content::Changes(moves.clone())
        });
        assert_eq!(
            header_shapes(&full),
            [(MAX_HEADER_BYTES, FILLING_MOVES, false)]
        );
        assert_eq!(take(&mut clone, &full).await, 1);
        assert_eq!(take(&mut witness, &full).await, 1);

        // The original installation seals another operation at the same sequence.
        author
            .exec("UPDATE project_tasks SET title = 'Kept' WHERE id = 'task-p';")
            .await;
        author.seal().await.unwrap();
        reader.pull(&mut author).await;
        clone.rotate();
        let report = clone
            .engine
            .reseal_fork(
                &mut clone.conn,
                &clone.ctx,
                old,
                keep_through,
                &mut clone.identity.local(),
                clone.now_ms,
            )
            .await
            .unwrap();
        assert_eq!((report.replaced_ops, report.seal.sealed_ops), (1, 2));
        let replacements: Vec<Vec<u8>> = clone
            .own_ops()
            .await
            .into_iter()
            .filter(|bytes| {
                let operation = Envelope::decode(bytes).unwrap().operation().unwrap();
                matches!(operation.content, Content::Changes(_))
            })
            .collect();
        let shapes: Vec<(usize, bool)> = header_shapes(&replacements)
            .into_iter()
            .map(|(_, changes, continues)| (changes, continues))
            .collect();
        assert_eq!(shapes, [(FILLING_MOVES - 1, true), (1, false)]);

        reader.pull(&mut clone).await;
        assert_eq!(
            task_parents(&mut reader).await,
            task_parents(&mut witness).await
        );
        assert_eq!(
            reader
                .count("SELECT count(*) FROM project_tasks WHERE parent_task_id = 'task-p'")
                .await,
            i64::try_from(FILLING_MOVES).unwrap()
        );
        reader.check_invariants().await;
    });
}
