//! Seeded simulation of concurrent edits of block texts that the word merge of Notes settles
//! against their retained base.
//!
//! Replicas edit shared texts under partitions, one of them mostly offline, over a network that
//! drops, duplicates, and reorders. All but one compact, are put back to backups, and are
//! replaced by new installations, some runs retain few bytes, and most have a hostile writer,
//! which sees what the others do and signs operations that leave out what they saw and
//! sometimes two of them with one sequence. [`oracle`] checks every base against all operations
//! of the run. A second simulation lifts a removal after operations
//! were sealed without the excluded one. The replicas of a run share one [`Ledger`], so whenever
//! two of them settle the same versions they must use the same base and write the same bytes.
//! At quiescence, which must come within a bound, every replica holds the same state.
//!
//! [`measure`] reports how many honest concurrent edits merge, and [`absence`] what people meet
//! on each text after hours apart.

mod absence;
mod measure;
mod oracle;
mod scenarios;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ganbaru_notes::text_merge::{MergeOutcome, merge_block_text};
use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, Field, GroupId, GroupValue, Header, HlcClock,
    Operation, RowKey, Seq, SpaceId, TableId, Value, VersionVector, WriterId,
};
use serde_json::json;
use sqlx::SqliteConnection;

use super::super::authorization::{Superseded, remove_entry, superseded, view};
use super::super::block_on;
use super::super::fixture::{
    FixtureHook, LISTS_TABLE, OVERRIDES_TABLE, OverrideHook, TEST_DOMAINS, TEXTS_TABLE,
    test_adapters, test_scopes, text_group,
};
use super::super::notes::with_notes_hooks;
use super::super::replica::{Replica, START_MS, connection_from, device_id, pair, quoted};
use super::peer::{fetch_wanted_records, forward, probe_forks, pull_record_pages};
use super::{
    DEFAULT_SEEDS, NEVER_COMPACTS, Rng, SEED_VARIABLE, SEEDS_VARIABLE, SHARDS, SeedGuard,
    acknowledge, apply_all, compact, confirmed_head, ids, number, seal, seeds,
};
use crate::acknowledge::{ACKNOWLEDGEMENT_INTERVAL_MS, KEEPALIVE_INTERVAL_MS};
use crate::domains::vault_hooks;
use crate::hooks::{
    ChangeSink, ConcurrentVersion, HookFuture, MaterializeHook, MergeBase, SettleFuture,
};
use crate::log;
use crate::manifest::vault::VAULT_MANIFEST_VERSION;
use crate::manifest::vault::projects::task_group;
use crate::manifest::{Manifest, TableSpec};
use crate::merge;
use crate::merge_base::{BYTES_PER_SPACE, CapsOverride, NoBase, VERSIONS_PER_GROUP, decide};
use crate::stability::CountedDevice;
use crate::{Engine, SyncError, compaction_limit};
use oracle::Archive;

/// [`super::super::fixture::TEST_MANIFEST`] with merge bases for the texts.
static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::from_domains(VAULT_MANIFEST_VERSION, TEST_DOMAINS)
        .with_scopes(&test_scopes())
        .with_merge_bases(&[(TEXTS_TABLE, text_group::TEXT)])
});

/// Longest one merge of these short texts may take, also in an unoptimized build under load.
const MERGE_BUDGET: Duration = Duration::from_secs(2);
/// Words of a text before anyone edits it.
const WORDS: usize = 48;
const STEPS: usize = 80;
const ROWS: usize = 2;
/// Bytes a space retains in the runs that evict by bytes, a few versions of a text.
const FEW_BYTES: i64 = 6 * 1024;
/// Rounds of reliable exchanges of everyone with everyone until nothing changes.
const QUIESCE_ROUNDS: usize = 24;

/// The replicas that edit in the gate; the anchor is one more.
const REPLICAS: usize = 4;
/// The replica that starts offline and seldom reconnects.
const MOSTLY_OFFLINE: usize = REPLICAS - 1;

/// What a device decided about one set of concurrent versions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// The word merge settled them.
    Merged,
    /// They hold the same value, so there is no conflict.
    Equal,
    /// The word merge abstained.
    Core(String),
    /// Derivation found no base for this reason alone among the third writer reasons or before
    /// them; the flag tells whether the word merge settles the candidate it named.
    NoBase(&'static str, bool),
}

/// A concurrent version as a set is identified by: writer, sequence, context, and text. A writer
/// that signs two operations with one sequence makes two sets.
type VersionId = (WriterId, Seq, Vec<(WriterId, Seq)>, String);

/// Row and concurrent versions, sorted.
type SetId = (String, Vec<VersionId>);

/// Concurrent versions as a device names them.
type OpIds = Vec<(WriterId, Seq)>;

/// A base as devices must agree on it: writer, sequence, and text.
type BaseId = (WriterId, Seq, String);

/// What the devices of a run decided about one set.
#[derive(Debug, Default)]
struct Decided {
    /// What each device decided, every time it was asked.
    outcomes: BTreeMap<usize, BTreeSet<Outcome>>,
    /// The base the set was merged from, or would have been had the merge not abstained.
    base: Option<BaseId>,
    /// The text the set was merged to.
    merged: Option<String>,
    /// Whether that text is the version the devices show anyway.
    winner: bool,
}

impl Decided {
    fn best(&self) -> &Outcome {
        self.outcomes
            .values()
            .flatten()
            .min()
            .expect("a decided set")
    }

    fn merged_on(&self, device: usize) -> bool {
        self.outcomes
            .get(&device)
            .is_some_and(|outcomes| outcomes.contains(&Outcome::Merged))
    }
}

/// Decisions of every device of a run.
#[derive(Debug, Default)]
struct Ledger {
    sets: BTreeMap<SetId, Decided>,
    /// Devices and the concurrent versions they left unsettled because the row had a capture.
    skipped: BTreeSet<(usize, String, OpIds)>,
    /// Every decision in the order the devices took them, with its row.
    decisions: Vec<(String, Outcome)>,
    slowest: Duration,
}

/// What one device decided about one set.
struct Decision {
    set: SetId,
    outcome: Outcome,
    base: Option<BaseId>,
    /// The merged text, and whether the winner holds it.
    merged: Option<(String, bool)>,
}

impl Ledger {
    fn record(&mut self, device: usize, decision: Decision) {
        let Decision {
            set,
            outcome,
            base,
            merged,
        } = decision;
        self.decisions.push((set.0.clone(), outcome.clone()));
        let decided = self.sets.entry(set.clone()).or_default();
        decided.outcomes.entry(device).or_default().insert(outcome);
        if let Some(base) = base {
            let first = decided.base.get_or_insert_with(|| base.clone());
            assert_eq!(*first, base, "two devices derived other bases of {set:?}");
        }
        if let Some((text, winner)) = merged {
            let first = decided.merged.get_or_insert_with(|| text.clone());
            assert_eq!(*first, text, "two devices settled {set:?} differently");
            decided.winner |= winner;
        }
    }

    /// Whether `device` decided about concurrent `versions` of `row`.
    fn decided(&self, device: usize, row: &str, versions: &[(WriterId, Seq)]) -> bool {
        self.sets.iter().any(|((key, ids), decided)| {
            key == row
                && decided.outcomes.contains_key(&device)
                && ids
                    .iter()
                    .map(|(writer, seq, ..)| (*writer, *seq))
                    .eq(versions.iter().copied())
        })
    }

    /// The texts merges of `row` wrote.
    fn merged_texts(&self, row: &str) -> BTreeSet<&str> {
        self.sets
            .iter()
            .filter(|((key, _), decided)| key == row && !decided.winner)
            .filter_map(|(_, decided)| decided.merged.as_deref())
            .collect()
    }

    /// Asserts that every base is the one the operations in `archive` leave.
    fn check(&self, archive: &Archive) {
        for (set, decided) in &self.sets {
            if let Some(base) = &decided.base {
                archive.check(set, base);
            }
        }
    }

    /// Counts sets, and conflicts: sets of a row that share a version are one conflict, which
    /// its devices see grow and shrink.
    fn counts(&self) -> Counts {
        let mut counts = Counts {
            skipped: self.skipped.len() as u64,
            ..Counts::default()
        };
        let mut conflicts: Vec<Conflict> = Vec::new();
        for ((row, versions), decided) in &self.sets {
            if *decided.best() == Outcome::Equal {
                continue;
            }
            *counts.sets.entry(decided.best().clone()).or_default() += 1;
            counts.winner += u64::from(decided.winner);
            let mut conflict = Conflict::default();
            for (writer, seq, _, text) in versions {
                conflict
                    .versions
                    .insert((row.clone(), *writer, *seq, text.clone()));
            }
            for device in decided.outcomes.keys() {
                if decided.merged_on(*device) {
                    conflict.merged.insert(*device);
                } else {
                    conflict.abstained.insert(*device);
                }
            }
            counts.split_sets +=
                u64::from(!conflict.merged.is_empty() && !conflict.abstained.is_empty());
            conflicts.retain_mut(|other| {
                let apart = other.versions.is_disjoint(&conflict.versions);
                if !apart {
                    conflict.versions.append(&mut other.versions);
                    conflict.merged.append(&mut other.merged);
                    conflict.abstained.append(&mut other.abstained);
                }
                apart
            });
            conflicts.push(conflict);
        }
        counts.conflicts = conflicts.len() as u64;
        for Conflict {
            merged, abstained, ..
        } in &conflicts
        {
            counts.merged += u64::from(!merged.is_empty());
            counts.split += u64::from(
                merged
                    .iter()
                    .any(|one| abstained.iter().any(|other| one != other)),
            );
        }
        counts
    }
}

/// Sets of one row linked by shared versions, and the devices that decided them.
#[derive(Default)]
struct Conflict {
    versions: BTreeSet<(String, WriterId, Seq, String)>,
    merged: BTreeSet<usize>,
    abstained: BTreeSet<usize>,
}

/// Counts of a run.
#[derive(Debug, Default)]
struct Counts {
    /// Outcomes of the sets that are conflicts, the best one of each set.
    sets: BTreeMap<Outcome, u64>,
    /// Sets merged on one device and left on another.
    split_sets: u64,
    /// Sets merged to the version the devices show anyway, which writes nothing.
    winner: u64,
    conflicts: u64,
    /// Conflicts that merged somewhere.
    merged: u64,
    /// Conflicts that merged on one device and were left on another.
    split: u64,
    /// Sets a device left unsettled because the row had a capture.
    skipped: u64,
    /// Conflicts open at the end.
    open: u64,
}

impl Counts {
    fn add(&mut self, other: &Self) {
        for (outcome, count) in &other.sets {
            *self.sets.entry(outcome.clone()).or_default() += count;
        }
        self.split_sets += other.split_sets;
        self.winner += other.winner;
        self.conflicts += other.conflicts;
        self.merged += other.merged;
        self.split += other.split;
        self.skipped += other.skipped;
        self.open += other.open;
    }
}

type SharedLedger = Arc<Mutex<Ledger>>;

fn locked(ledger: &SharedLedger) -> MutexGuard<'_, Ledger> {
    ledger.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Settles concurrent texts with the word merge of Notes, and records what it decided.
struct MergeWords {
    device: usize,
    ledger: SharedLedger,
    rules: Rules,
    table: TableId,
    group: GroupId,
}

/// Which of the rules about merge bases the hook merges under. The relaxed ones are sound only
/// while no writer signs two operations with one sequence, and measure what the rules cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rules {
    /// The base the engine derives.
    Derived,
    /// Also the candidate that only a rule about third writers refuses.
    ThirdWriters,
    /// Also one of several incomparable candidates that hold one value.
    EqualCandidates,
}

/// The reason of incomparable candidates that hold one value.
const EQUAL: &str = "incomparable candidates of one value";

fn text(value: &Value) -> &str {
    match value.fields() {
        [Field::Text(text)] => text,
        other => panic!("a text is one text field, not {other:?}"),
    }
}

fn set_id(key: &str, versions: &[ConcurrentVersion]) -> SetId {
    let mut ids: Vec<VersionId> = versions
        .iter()
        .map(|version| {
            let context = version
                .context
                .as_ref()
                .map(|context| context.iter().collect())
                .unwrap_or_default();
            (
                version.writer,
                version.seq,
                context,
                text(&version.value).to_owned(),
            )
        })
        .collect();
    ids.sort();
    (key.to_owned(), ids)
}

/// The word merge of both versions, which ignores their order, and how long it took. Every word
/// of the result is one of the base or of a side.
fn merged(base: &Value, one: &str, two: &str) -> (MergeOutcome, Duration) {
    let started = Instant::now();
    let outcome = merge_block_text(text(base), one, two);
    let took = started.elapsed();
    assert!(took < MERGE_BUDGET, "a merge took {took:?}");
    assert_eq!(
        outcome,
        merge_block_text(text(base), two, one),
        "the merge depends on the order of its sides"
    );
    if let MergeOutcome::Merged(merged) = &outcome {
        let known: BTreeSet<String> = [text(base), one, two]
            .into_iter()
            .flat_map(decoded)
            .collect();
        for word in decoded(merged) {
            assert!(known.contains(&word), "a merge made up the word {word}");
        }
    }
    (outcome, took)
}

/// Whether the bound on versions per row evicted one that both versions saw, or a later one of
/// its writer.
async fn evicted(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    versions: &[ConcurrentVersion],
) -> bool {
    let writers: Vec<(Vec<u8>,)> = sqlx::query_as(
        "SELECT writer_id FROM sync_merge_base_frontier WHERE table_id = ? AND row_key = ?",
    )
    .bind(merge::table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    writers.iter().any(|(writer,)| {
        let writer = log::writer_id(writer).unwrap();
        versions.iter().all(|version| {
            version
                .context
                .as_ref()
                .is_some_and(|context| context.get(&writer) > 0)
        })
    })
}

/// The first of the retained versions that both versions saw, and that no other one of them saw,
/// if they all hold one value. Two devices that settle one pair leave two such versions.
async fn equal_tips(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    versions: &[ConcurrentVersion],
) -> Option<MergeBase> {
    let contexts: Vec<&VersionVector> = versions
        .iter()
        .filter_map(|version| version.context.as_ref())
        .collect();
    let rows: Vec<(Vec<u8>, i64, Vec<u8>)> = sqlx::query_as(
        "SELECT writer_id, seq, value FROM sync_merge_bases WHERE table_id = ? AND row_key = ?
         ORDER BY writer_id, seq",
    )
    .bind(merge::table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    let mut candidates = Vec::new();
    for (writer, seq, value) in rows {
        let writer = log::writer_id(&writer).unwrap();
        let seq = u64::try_from(seq).unwrap();
        if contexts.iter().all(|context| context.covers(&writer, seq)) {
            let seen = log::load_context(conn, space, writer, seq)
                .await
                .unwrap()
                .flatten()
                .unwrap_or_default();
            candidates.push((writer, seq, value, seen));
        }
    }
    let mut tips = candidates.iter().filter(|(writer, seq, ..)| {
        !candidates.iter().any(|(other, other_seq, _, seen)| {
            (other, other_seq) != (writer, seq) && seen.covers(writer, *seq)
        })
    });
    let (writer, seq, value, _) = tips.next()?;
    tips.all(|(_, _, other, _)| other == value)
        .then(|| MergeBase {
            writer: *writer,
            seq: *seq,
            value: Value::decode(value).unwrap(),
        })
}

impl MergeWords {
    async fn decide(
        &self,
        conn: &mut SqliteConnection,
        key: &str,
        versions: &[ConcurrentVersion],
        base: Option<&MergeBase>,
    ) -> Option<Value> {
        let home = merge::row_home(conn, self.table, key)
            .await
            .unwrap()
            .expect("a settled row has a home space");
        let decision = decide(conn, home, self.table, key, self.group, versions)
            .await
            .unwrap();
        assert_eq!(
            decision.as_ref().ok(),
            base,
            "the settle input has another base"
        );
        let set = set_id(key, versions);
        let one = text(&versions[0].value);
        let derived = base.map(|base| (base.writer, base.seq, text(&base.value).to_owned()));
        if versions.iter().all(|version| text(&version.value) == one) {
            self.record(set, Outcome::Equal, derived, None);
            return None;
        }
        let two = text(&versions[1].value);
        let base = match decision {
            Ok(base) => base,
            Err(reason) => {
                let (name, candidate) = match reason {
                    NoBase::NotTwo => ("three or more versions", None),
                    NoBase::Context => ("context", None),
                    NoBase::Row => ("row", None),
                    NoBase::Unapplied => ("unapplied", None),
                    NoBase::Writer => ("writer", None),
                    NoBase::NoCandidate if evicted(conn, self.table, key, versions).await => {
                        ("no candidate, some evicted", None)
                    }
                    NoBase::NoCandidate => ("no candidate", None),
                    NoBase::Incomparable => {
                        match equal_tips(conn, home, self.table, key, versions).await {
                            Some(base) if self.rules == Rules::EqualCandidates => {
                                (EQUAL, Some(base))
                            }
                            Some(_) => (EQUAL, None),
                            None => ("incomparable candidates", None),
                        }
                    }
                    NoBase::Lost => ("lost", None),
                    NoBase::ThirdWriterBase(base) => ("base of a third writer", Some(base)),
                    NoBase::Unpinned(base) => ("third writer past the base", Some(base)),
                };
                let mergeable = candidate.filter(|base| {
                    matches!(merged(&base.value, one, two).0, MergeOutcome::Merged(_))
                });
                let outcome = Outcome::NoBase(name, mergeable.is_some());
                match mergeable {
                    Some(base) if self.rules != Rules::Derived => base,
                    _ => {
                        self.record(set, outcome, None, None);
                        return None;
                    }
                }
            }
        };
        assert!(
            log::writer(conn, home, base.writer)
                .await
                .unwrap()
                .is_some(),
            "a base of a writer outside the space"
        );
        let id = (base.writer, base.seq, text(&base.value).to_owned());
        let (outcome, took) = merged(&base.value, one, two);
        {
            let mut ledger = locked(&self.ledger);
            ledger.slowest = ledger.slowest.max(took);
        }
        match outcome {
            MergeOutcome::Merged(merged) => {
                let winner = versions
                    .iter()
                    .any(|version| version.won && text(&version.value) == merged);
                let bytes = (merged.clone(), winner);
                self.record(set, Outcome::Merged, Some(id), Some(bytes));
                Some(Value::new(vec![Field::Text(merged)]).unwrap())
            }
            MergeOutcome::Abstained(reason) => {
                let outcome = Outcome::Core(format!("{reason:?}"));
                self.record(set, outcome, Some(id), None);
                None
            }
        }
    }

    fn record(
        &self,
        set: SetId,
        outcome: Outcome,
        base: Option<BaseId>,
        merged: Option<(String, bool)>,
    ) {
        locked(&self.ledger).record(
            self.device,
            Decision {
                set,
                outcome,
                base,
                merged,
            },
        );
    }
}

impl MaterializeHook for MergeWords {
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
        if self.table == TEXTS_TABLE {
            &[text_group::TEXT]
        } else {
            &[task_group::TITLE]
        }
    }

    fn settle<'a>(
        &'a self,
        conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        key: &'a str,
        _group: GroupId,
        versions: &'a [ConcurrentVersion],
        base: Option<&'a MergeBase>,
    ) -> SettleFuture<'a> {
        Box::pin(async move { Ok(self.decide(conn, key, versions, base).await) })
    }
}

/// Makes `replica` settle texts with the word merge.
fn merging(replica: &mut Replica, ledger: &SharedLedger, rules: Rules) {
    replica.engine = Engine::with(
        &MANIFEST,
        test_adapters(),
        with_notes_hooks(vault_hooks())
            .with(LISTS_TABLE, Box::new(FixtureHook))
            .with(OVERRIDES_TABLE, Box::new(OverrideHook::default()))
            .with(
                TEXTS_TABLE,
                Box::new(MergeWords {
                    device: replica.index,
                    ledger: Arc::clone(ledger),
                    rules,
                    table: TEXTS_TABLE,
                    group: text_group::TEXT,
                }),
            ),
    )
    .expect("the manifest and hooks should agree");
}

fn row_key(row: usize) -> String {
    format!("text-{row}")
}

/// The words every text starts with.
fn first_words() -> Vec<String> {
    (0..WORDS).map(|word| format!("w{word}")).collect()
}

/// The encoded block text of `words`.
fn encoded(words: &[String]) -> String {
    let content = words.join(" ");
    json!({
        "rich_text": [{
            "type": "text",
            "text": { "content": content, "link": null },
            "annotations": {
                "bold": false,
                "italic": false,
                "strikethrough": false,
                "underline": false,
                "code": false,
                "color": "default",
            },
            "plain_text": content,
            "href": null,
        }]
    })
    .to_string()
}

fn decoded(text: &str) -> Vec<String> {
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    value["rich_text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["text"]["content"].as_str().unwrap())
        .collect::<String>()
        .split(' ')
        .map(str::to_owned)
        .collect()
}

async fn words(replica: &mut Replica, row: usize) -> Option<Vec<String>> {
    replica
        .scalar_text(&format!(
            "SELECT text FROM fixture_texts WHERE id = {}",
            quoted(&row_key(row))
        ))
        .await
        .map(|text| decoded(&text))
}

async fn create(replica: &mut Replica, row: usize) {
    replica
        .exec(&format!(
            "INSERT INTO fixture_texts (id, text) VALUES ({}, {})",
            quoted(&row_key(row)),
            quoted(&encoded(&first_words()))
        ))
        .await;
    replica.seal().await.unwrap();
}

async fn write(replica: &mut Replica, row: usize, words: &[String]) {
    replica
        .exec(&format!(
            "UPDATE fixture_texts SET text = {} WHERE id = {}",
            quoted(&encoded(words)),
            quoted(&row_key(row))
        ))
        .await;
}

/// Replaces, inserts, or removes some words.
fn reword(rng: &mut Rng, words: &mut Vec<String>, fresh: &mut usize) {
    for _ in 0..1 + rng.below(2) {
        *fresh += 1;
        let word = format!("n{fresh}");
        let at = rng.below(words.len());
        match rng.below(10) {
            0..=1 if words.len() < 2 * WORDS => words.insert(at, word),
            2 if words.len() > WORDS / 2 => {
                words.remove(at);
            }
            _ => words[at] = word,
        }
    }
}

/// Replaces the text a person picked on the conflict card of a row.
async fn resolve(rng: &mut Rng, replica: &mut Replica, row: usize) {
    let key = row_key(row);
    let details = replica
        .engine
        .conflict_details(&mut replica.conn, replica.ctx.space, TEXTS_TABLE, &key)
        .await
        .unwrap();
    let Some(detail) = details.first() else {
        return;
    };
    let chosen = rng.pick(&detail.versions).unwrap();
    let mut tx = sqlx::Connection::begin(&mut replica.conn).await.unwrap();
    sqlx::query("UPDATE fixture_texts SET text = ? WHERE id = ?")
        .bind(text(&chosen.value))
        .bind(&key)
        .execute(&mut *tx)
        .await
        .unwrap();
    replica
        .engine
        .force_group(&mut tx, TEXTS_TABLE, &key, text_group::TEXT, replica.now_ms)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// One exchange of two replicas, in both directions. Returns whether either stored anything new.
async fn meet(rng: &mut Rng, x: &mut Replica, y: &mut Replica, reliable: bool) -> bool {
    let skipped = BTreeSet::new();
    let mut changed = probe_forks(x, y).await;
    changed |= pull_record_pages(x, y).await;
    changed |= pull_record_pages(y, x).await;
    changed |= forward(rng, x, y, &skipped, reliable).await;
    changed |= forward(rng, y, x, &skipped, reliable).await;
    changed |= fetch_wanted_records(x, y).await;
    changed |= fetch_wanted_records(y, x).await;
    apply_all(rng, x).await;
    apply_all(rng, y).await;
    x.check_invariants().await;
    y.check_invariants().await;
    changed
}

/// Exchanges everything reliably until nothing changes, and fails when that does not end. Two
/// devices that undo each other's merges, or merge each other's merges forever, never end.
async fn quiesce(rng: &mut Rng, replicas: &mut [Replica]) {
    for _ in 0..QUIESCE_ROUNDS {
        let mut changed = false;
        for replica in replicas.iter_mut() {
            seal(rng, replica).await;
        }
        for a in 0..replicas.len() {
            for b in a + 1..replicas.len() {
                let (x, y) = pair(replicas, a, b);
                changed |= meet(rng, x, y, true).await;
            }
        }
        let mut same = true;
        let expected = replicas[0].stored_vector().await;
        for replica in replicas.iter_mut() {
            let status = replica
                .engine
                .status(&mut replica.conn, &replica.ctx)
                .await
                .unwrap();
            same &= status.pending_captures == 0 && replica.stored_vector().await == expected;
        }
        if !changed && same {
            return;
        }
    }
    panic!("replicas did not quiesce");
}

async fn assert_converged(replicas: &mut [Replica]) {
    let expected = replicas[0].dump().await;
    let derivation = replicas[0].full_derivation().await;
    for replica in replicas.iter_mut() {
        let index = replica.index;
        assert_eq!(replica.dump().await, expected, "replica {index} diverged");
        assert_eq!(
            replica.full_derivation().await,
            derivation,
            "replica {index} derives other repairs"
        );
        replica.check_version_values().await;
        replica.check_invariants().await;
        let status = replica
            .engine
            .status(&mut replica.conn, &replica.ctx)
            .await
            .unwrap();
        assert_eq!(status.waiting, 0, "replica {index} has waiting operations");
        assert_eq!(
            status.held.total(),
            0,
            "replica {index} holds operations: {status:?}"
        );
    }
}

/// A member that signs whatever it likes: its operations name only some of what it saw, and
/// after [`Hostile::equivocate`] it signs two branches from one sequence on.
struct Hostile {
    /// Stores and applies what the others sealed and what the member signed, as any replica
    /// does, but without a writer, so it seals and merges nothing.
    replica: Replica,
    /// Operations of each branch, from the genesis.
    branches: Vec<Vec<Vec<u8>>>,
    /// Context of each branch's last operation.
    named: Vec<VersionVector>,
    /// The sequence of the member's last operation that edits nothing.
    first: Seq,
    /// Operations that name an honest one that saw an earlier edit of the member.
    answered: usize,
}

impl Hostile {
    async fn new(index: usize, salt: u64, peer: &mut Replica) -> Self {
        let mut replica = Replica::new(index, salt).await;
        replica.now_ms = peer.now_ms;
        replica.pull(peer).await;
        replica
            .engine
            .acknowledge(
                &mut replica.conn,
                &replica.ctx,
                &mut replica.identity.local(),
                replica.now_ms,
            )
            .await
            .unwrap();
        let mut branch = replica.own_ops().await;
        if branch.is_empty() {
            replica
                .exec("INSERT INTO fixture_memos (id, label) VALUES ('hostile', 'memo')")
                .await;
            replica.seal().await.unwrap();
            branch = replica.own_ops().await;
        }
        let writer = replica.writer();
        let last = branch.len() as u64;
        let named = log::load_context(&mut replica.conn, replica.ctx.space, writer, last)
            .await
            .unwrap()
            .flatten()
            .unwrap();
        Self {
            replica,
            branches: vec![branch],
            named: vec![named],
            first: last,
            answered: 0,
        }
    }

    /// Whether `from` lacks bodies of operations the member did not store.
    async fn compacted(&mut self, from: &mut Replica) -> bool {
        let known = self.replica.stored_vector().await;
        let page = from
            .engine
            .ops_after(&mut from.conn, &from.ctx, &known, 1)
            .await;
        match page {
            Ok(_) => false,
            Err(SyncError::Compacted { .. }) => true,
            Err(error) => panic!("replica {} failed to serve: {error:?}", from.index),
        }
    }

    /// Learns everything `from` stores, the member's own operations included.
    async fn observe(&mut self, from: &mut Replica) {
        self.replica.take_evidence(from).await;
        let known = self.replica.stored_vector().await;
        let ops = from.ops_since(&known).await;
        self.replica.receive(&ops).await;
        self.apply().await;
    }

    async fn apply(&mut self) {
        let Replica {
            engine, conn, ctx, ..
        } = &mut self.replica;
        while engine.apply(conn, ctx, None, START_MS).await.unwrap().more {}
    }

    /// Signs both branches of a sequence from here on.
    fn equivocate(&mut self) {
        if self.branches.len() == 1 {
            self.branches.push(self.branches[0].clone());
            self.named.push(self.named[0].clone());
        }
    }

    /// Adds an edit of a text to a branch, naming a random part of what the member saw.
    async fn write(&mut self, rng: &mut Rng, fresh: &mut usize) {
        let branch = rng.below(self.branches.len());
        self.write_branch(rng, fresh, branch, false).await;
    }

    /// Adds an edit of a text to `branch`, naming everything the member saw if it names `all`.
    async fn write_branch(&mut self, rng: &mut Rng, fresh: &mut usize, branch: usize, all: bool) {
        let row = rng.below(ROWS);
        let Some(mut edited) = words(&mut self.replica, row).await else {
            return;
        };
        reword(rng, &mut edited, fresh);
        let seen = self.replica.applied_vector().await;
        let writer = self.replica.writer();
        let mut dependencies = Vec::new();
        for (other, seq) in seen.iter() {
            let named = self.named[branch].get(&other);
            if other == writer || seq <= named || (!all && rng.chance(40)) {
                continue;
            }
            let seq = if all || rng.chance(50) {
                seq
            } else {
                named + 1 + rng.next() % (seq - named)
            };
            dependencies.push((other, seq));
        }
        let space = self.replica.ctx.space;
        for (other, seq) in &dependencies {
            let saw = log::load_context(&mut self.replica.conn, space, *other, *seq)
                .await
                .unwrap()
                .flatten()
                .is_some_and(|context| context.covers(&writer, self.first + 1));
            if saw {
                self.answered += 1;
                break;
            }
        }
        let revision = view(&mut self.replica).await.revision;
        let chain = &mut self.branches[branch];
        let envelope = Envelope::decode(chain.last().unwrap()).unwrap();
        let previous = envelope.operation().unwrap();
        let named = &mut self.named[branch];
        for (other, seq) in &dependencies {
            named.advance(*other, *seq);
        }
        let change = Change {
            table: TEXTS_TABLE,
            row: RowKey::new(row_key(row)).unwrap(),
            action: ChangeAction::Write,
            groups: vec![GroupValue::new(
                TEXTS_TABLE,
                text_group::TEXT,
                Value::new(vec![Field::Text(encoded(&edited))]).unwrap(),
            )],
            replaced_by: None,
            cause: None,
        };
        let sealed = Operation {
            space: previous.space,
            writer,
            seq: previous.seq + 1,
            previous_hash: envelope.hash(),
            header: Header {
                clock: HlcClock::new(previous.header.clock).tick(self.replica.now_ms),
                manifest_version: previous.header.manifest_version,
                authorization_revision: revision,
                key_epoch: 0,
                group_continues: false,
                dependencies,
            },
            content: Content::Changes(vec![change]),
        }
        .seal(&self.replica.identity.key)
        .unwrap()
        .into_bytes();
        chain.push(sealed);
        // It keeps the branch it signed first, like any replica that receives both.
        let branch = chain.clone();
        self.replica.receive(&branch).await;
        self.apply().await;
    }

    /// Sends a branch to `to`, which refuses what its own branch contradicts.
    async fn send(&self, rng: &mut Rng, branch: usize, to: &mut Replica) {
        to.receive(&self.branches[branch]).await;
        apply_all(rng, to).await;
        acknowledge(rng, to).await;
    }
}

/// A run of the gate.
struct TextSim {
    seed: u64,
    rng: Rng,
    /// The replicas that edit, then the anchor.
    replicas: Vec<Replica>,
    offline: Vec<bool>,
    /// The side of a partition each replica is on.
    side: Vec<bool>,
    hostile: Option<Hostile>,
    /// Whether the hostile member signs one branch until [`TextSim::fork_above_a_merge`].
    forks_after_a_merge: bool,
    fresh: usize,
    /// How many replicas edit texts; the others of [`REPLICAS`] only relay and acknowledge.
    editors: usize,
    /// The databases replicas can be restored to.
    backups: BTreeMap<usize, Vec<u8>>,
    /// How many installations were replaced by new ones.
    installations: u64,
    archive: Archive,
    coverage: Coverage,
    ledger: SharedLedger,
}

impl TextSim {
    async fn new(seed: u64) -> Self {
        let mut rng = Rng(seed);
        let ledger = SharedLedger::default();
        let mut replicas = Vec::with_capacity(REPLICAS + 1);
        for index in 0..REPLICAS {
            replicas.push(Replica::new(index, seed).await);
        }
        replicas.push(Replica::anchor(REPLICAS, seed).await);
        for replica in &mut replicas {
            merging(replica, &ledger, Rules::Derived);
        }
        for (row, replica) in replicas.iter_mut().take(ROWS).enumerate() {
            create(replica, row).await;
        }
        for _ in 0..2 {
            for a in 0..replicas.len() {
                for b in a + 1..replicas.len() {
                    let (x, y) = pair(&mut replicas, a, b);
                    meet(&mut rng, x, y, true).await;
                }
            }
        }
        // Two of every three seeds of a shard have a hostile writer.
        let hostile = if (seed / SHARDS).is_multiple_of(3) {
            None
        } else {
            Some(Hostile::new(REPLICAS + 1, seed, &mut replicas[0]).await)
        };
        let editors = 2 + rng.below(REPLICAS - 1);
        let mut offline = vec![false; replicas.len()];
        offline[MOSTLY_OFFLINE] = true;
        let mut archive = Archive::new(TEXTS_TABLE, text_group::TEXT);
        for replica in &mut replicas {
            archive.harvest(replica).await;
        }
        if let Some(hostile) = &hostile {
            archive.add(hostile.branches.concat());
        }
        Self {
            seed,
            rng,
            side: vec![false; replicas.len()],
            replicas,
            offline,
            hostile,
            forks_after_a_merge: seed / SHARDS % 3 == 2,
            fresh: 0,
            editors,
            backups: BTreeMap::new(),
            installations: 0,
            archive,
            coverage: Coverage::default(),
            ledger,
        }
    }

    fn advance(&mut self) {
        let elapsed = if self.rng.chance(3) {
            ACKNOWLEDGEMENT_INTERVAL_MS + self.rng.next() % KEEPALIVE_INTERVAL_MS
        } else {
            1 + self.rng.next() % 2_000
        };
        for replica in &mut self.replicas {
            replica.now_ms += elapsed;
        }
        if let Some(hostile) = &mut self.hostile {
            hostile.replica.now_ms += elapsed;
        }
    }

    fn reach(&self, a: usize, b: usize) -> bool {
        a != b && !self.offline[a] && !self.offline[b] && self.side[a] == self.side[b]
    }

    async fn edit(&mut self, index: usize) {
        let row = self.rng.below(ROWS);
        let replica = &mut self.replicas[index % self.editors];
        if let Some(mut edited) = words(replica, row).await {
            reword(&mut self.rng, &mut edited, &mut self.fresh);
            write(replica, row, &edited).await;
        }
    }

    async fn step(&mut self) {
        self.advance();
        let index = self.rng.below(REPLICAS);
        match self.rng.below(100) {
            0..=19 => {
                self.edit(index).await;
                if self.rng.chance(70) {
                    let editor = index % self.editors;
                    seal(&mut self.rng, &mut self.replicas[editor]).await;
                }
            }
            20..=69 => {
                let other = self.rng.below(self.replicas.len());
                if self.reach(index, other) {
                    let (x, y) = pair(&mut self.replicas, index, other);
                    meet(&mut self.rng, x, y, false).await;
                    note_skipped(x, &self.ledger).await;
                    note_skipped(y, &self.ledger).await;
                    if let Some(same) = same_if_level(x, y).await {
                        self.coverage.compared += 1;
                        self.coverage.unequal.extend(
                            same.err()
                                .map(|differ| format!("seed {}: {differ}", self.seed)),
                        );
                    }
                }
            }
            70..=77 => seal(&mut self.rng, &mut self.replicas[index]).await,
            78..=81 => {
                let row = self.rng.below(ROWS);
                resolve(&mut self.rng, &mut self.replicas[index], row).await;
            }
            82..=86 => {
                for side in &mut self.side {
                    *side = self.rng.chance(50);
                }
            }
            87..=89 => self.side.fill(false),
            90..=92 => {
                let seldom = index == MOSTLY_OFFLINE && self.rng.chance(60);
                self.offline[index] = !self.offline[index] || seldom;
            }
            93..=94 => self.compact(index).await,
            95..=96 => self.back_up(index).await,
            97..=98 => self.restore().await,
            _ => self.bootstrap(index).await,
        }
        if self.hostile.is_some() && self.rng.chance(20) {
            self.act_hostile().await;
        }
    }

    async fn act_hostile(&mut self) {
        let Self {
            rng,
            replicas,
            hostile: Some(hostile),
            fresh,
            ..
        } = self
        else {
            return;
        };
        let index = rng.below(replicas.len());
        match rng.below(20) {
            0..=5 => {
                let source = if hostile.compacted(&mut replicas[index]).await {
                    NEVER_COMPACTS
                } else {
                    index
                };
                hostile.observe(&mut replicas[source]).await;
            }
            6..=7 if !self.forks_after_a_merge => hostile.equivocate(),
            6..=12 => {
                hostile.write(rng, fresh).await;
                self.archive.add(hostile.branches.concat());
            }
            _ => {
                let branch = rng.below(hostile.branches.len());
                hostile.send(rng, branch, &mut replicas[index]).await;
            }
        }
    }

    /// Two replicas merge their edits of a text everyone holds, and the hostile member signs two
    /// branches above the merge, one for each of them.
    async fn fork_above_a_merge(&mut self) {
        self.forks_after_a_merge = false;
        quiesce(&mut self.rng, &mut self.replicas).await;
        for (editors, spread) in [(1, 0), (2, 12)] {
            for index in 0..editors {
                let replica = &mut self.replicas[index];
                let mut edited = words(replica, 0).await.expect("no one deletes the row");
                self.fresh += 1;
                edited[4 + spread * index] = format!("n{}", self.fresh);
                write(replica, 0, &edited).await;
                seal(&mut self.rng, replica).await;
            }
            quiesce(&mut self.rng, &mut self.replicas).await;
        }
        let Self {
            rng,
            replicas,
            hostile: Some(hostile),
            fresh,
            ..
        } = self
        else {
            return;
        };
        hostile.observe(&mut replicas[NEVER_COMPACTS]).await;
        hostile.equivocate();
        let branches = 0..hostile.branches.len();
        for (branch, replica) in branches.zip(replicas.iter_mut()) {
            hostile.write_branch(rng, fresh, branch, true).await;
            hostile.send(rng, branch, replica).await;
        }
        self.archive.add(hostile.branches.concat());
    }

    /// Compacts the anchor up to what every editing replica acknowledged, and `index` too unless
    /// it is the replica that never compacts.
    async fn compact(&mut self, index: usize) {
        let Self { rng, replicas, .. } = self;
        let batch = 1 + rng.below(16);
        self.archive.harvest(&mut replicas[index]).await;
        self.archive.harvest(&mut replicas[REPLICAS]).await;
        let (replica, anchor) = pair(replicas, index, REPLICAS);
        let devices: Vec<CountedDevice> = (0..REPLICAS)
            .map(|index| CountedDevice {
                device_id: device_id(index),
                enrolled_at_ms: Some(START_MS),
                anchor: false,
            })
            .collect();
        let stable = anchor
            .engine
            .stability(&mut anchor.conn, &anchor.ctx, &devices, anchor.now_ms)
            .await
            .unwrap()
            .stable;
        compact(rng, anchor, &stable, batch).await;
        if index == NEVER_COMPACTS {
            return;
        }
        replica
            .engine
            .record_stable(&mut replica.conn, &replica.ctx, &stable)
            .await
            .unwrap();
        let own: BTreeSet<WriterId> = ids(
            replica,
            &format!(
                "SELECT lower(hex(writer_id)) FROM sync_writers WHERE device_id = {}",
                quoted(&device_id(index))
            ),
        )
        .await
        .iter()
        .map(|hex| WriterId::from_hex(hex).unwrap())
        .collect();
        let writer = replica.writer();
        let confirmed = confirmed_head(anchor, replica, writer).await;
        let limit = compaction_limit(&stable, &own, confirmed.map(|seq| (writer, seq)));
        compact(rng, replica, &limit, batch).await;
    }

    /// Keeps a copy of a replica's database.
    async fn back_up(&mut self, index: usize) {
        if index != NEVER_COMPACTS {
            let bytes = self.replicas[index].snapshot().await;
            self.backups.insert(index, bytes);
        }
    }

    /// Puts a replica's backup over its database. The installation continues with a new writer
    /// and fetches what it lost from the replica that keeps every body.
    async fn restore(&mut self) {
        let Some((index, bytes)) = self.backups.pop_first() else {
            return;
        };
        self.archive.harvest(&mut self.replicas[index]).await;
        let replica = &mut self.replicas[index];
        replica.conn = connection_from(&bytes).await;
        replica.rotate();
        self.coverage.restored += 1;
        let (replica, source) = pair(&mut self.replicas, index, NEVER_COMPACTS);
        meet(&mut self.rng, replica, source, true).await;
    }

    /// Replaces an installation by a new one of the same device, which fetches the whole log.
    async fn bootstrap(&mut self, index: usize) {
        if index == NEVER_COMPACTS {
            return;
        }
        self.archive.harvest(&mut self.replicas[index]).await;
        self.backups.remove(&index);
        self.installations += 1;
        let mut fresh = Replica::new(index, self.seed + (self.installations << 32)).await;
        fresh.now_ms = self.replicas[index].now_ms;
        merging(&mut fresh, &self.ledger, Rules::Derived);
        self.replicas[index] = fresh;
        self.coverage.bootstrapped += 1;
        let (replica, source) = pair(&mut self.replicas, index, NEVER_COMPACTS);
        meet(&mut self.rng, replica, source, true).await;
    }

    async fn finish(&mut self) {
        if let Some(hostile) = &mut self.hostile {
            // Its operations may name some that only it still has after a restore.
            hostile.apply().await;
            self.replicas[NEVER_COMPACTS]
                .pull(&mut hostile.replica)
                .await;
            let branches = 0..hostile.branches.len();
            for (branch, replica) in branches.zip(self.replicas.iter_mut()) {
                hostile.send(&mut self.rng, branch, replica).await;
            }
        }
        quiesce(&mut self.rng, &mut self.replicas).await;
        assert_converged(&mut self.replicas).await;
        for replica in &mut self.replicas {
            replica.now_ms += KEEPALIVE_INTERVAL_MS;
        }
        quiesce(&mut self.rng, &mut self.replicas).await;
        for index in 0..REPLICAS {
            self.compact(index).await;
        }
        assert_converged(&mut self.replicas).await;
        // The editors start from what compaction left, apart from each other, then meet.
        for _ in 0..2 {
            for index in 0..self.editors {
                self.edit(index).await;
                seal(&mut self.rng, &mut self.replicas[index]).await;
            }
        }
        quiesce(&mut self.rng, &mut self.replicas).await;
        assert_converged(&mut self.replicas).await;
        self.conclude().await;
    }

    /// Checks the decisions of the run against all its operations, and records what it reached.
    async fn conclude(&mut self) {
        for replica in &mut self.replicas {
            self.archive.harvest(replica).await;
            self.coverage.compacted += replica
                .count("SELECT COUNT(*) FROM sync_ops WHERE length(envelope) = 0")
                .await;
            self.coverage.evicted += replica
                .count("SELECT COUNT(*) FROM sync_merge_base_frontier")
                .await;
            self.coverage.lost += replica
                .count("SELECT COUNT(*) FROM sync_merge_base_floor")
                .await;
            let forked = replica
                .engine
                .forked_writers(&mut replica.conn, &replica.ctx)
                .await
                .unwrap();
            self.coverage.forked += forked.len();
        }
        let ledger = locked(&self.ledger);
        ledger.check(&self.archive);
        for row in 0..ROWS {
            let key = row_key(row);
            let (settled, edited) = self.archive.writes(&key, &ledger.merged_texts(&key));
            self.coverage.settles = self.coverage.settles.max(settled);
            // Each edit joins at most one other version, once on each device.
            assert!(
                settled <= edited * self.replicas.len(),
                "{settled} settles of {edited} edits of {key}"
            );
        }
        if let Some(hostile) = &self.hostile {
            let texts: BTreeSet<&str> = (0..ROWS)
                .flat_map(|row| ledger.merged_texts(&row_key(row)))
                .collect();
            let writer = hostile.replica.writer();
            self.coverage.forked_above += usize::from(self.archive.forks_above(writer, &texts));
            self.coverage.answered += hostile.answered;
        }
    }
}

/// What the runs of a shard reached.
#[derive(Debug, Default)]
struct Coverage {
    /// Operations without a body at the end.
    compacted: i64,
    /// Frontier rows at the end.
    evicted: i64,
    /// Floor rows at the end.
    lost: i64,
    /// Writers known to have forked at the end.
    forked: usize,
    restored: usize,
    bootstrapped: usize,
    /// Moments when two replicas with the same operations were compared.
    compared: usize,
    /// Such moments when they held another state, with what they differ by.
    unequal: Vec<String>,
    /// Most settles of one row.
    settles: usize,
    /// Hostile operations that name an honest one that saw an earlier hostile edit.
    answered: usize,
    /// Runs whose hostile writer forked after it saw a merge.
    forked_above: usize,
}

impl Coverage {
    fn add(&mut self, other: Self) {
        self.compacted += other.compacted;
        self.evicted += other.evicted;
        self.lost += other.lost;
        self.forked += other.forked;
        self.restored += other.restored;
        self.bootstrapped += other.bootstrapped;
        self.compared += other.compared;
        self.unequal.extend(other.unequal);
        self.settles = self.settles.max(other.settles);
        self.answered += other.answered;
        self.forked_above += other.forked_above;
    }

    fn assert_reached(&self) {
        for (reached, what) in [
            (self.compacted > 0, "compacted"),
            (self.evicted > 0, "evicted a retained version"),
            (self.forked > 0, "forked a writer"),
            (self.restored > 0, "restored a backup"),
            (self.bootstrapped > 0, "bootstrapped an installation"),
            (self.compared > 0, "compared replicas before the end"),
            (self.answered > 0, "answered an edit of a hostile one"),
            (self.forked_above > 0, "forked above a merge"),
        ] {
            assert!(reached, "no run {what}");
        }
    }
}

/// The operations and writer states of `replica`, unless it has something left to seal or apply.
/// Replicas at one such moment hold the same state.
async fn moment(replica: &mut Replica) -> Option<Vec<String>> {
    let status = replica
        .engine
        .status(&mut replica.conn, &replica.ctx)
        .await
        .unwrap();
    if status.pending_captures > 0 || status.waiting > 0 || status.held.total() > 0 {
        return None;
    }
    Some(
        ids(
            replica,
            "SELECT hex(writer_id) || ' ' || state || ' ' || stored_seq || ' ' || applied_seq
                || ' ' || hex(head_hash)
             FROM sync_writers ORDER BY writer_id",
        )
        .await,
    )
}

/// Whether two replicas that stored and applied the same operations hold the same state, or what
/// they differ by: the tables, the texts without a version, and the forks with the anchor's
/// confirmation of their branches. `None` while their operations differ.
async fn same_if_level(x: &mut Replica, y: &mut Replica) -> Option<Result<(), String>> {
    let (one, two) = (moment(x).await?, moment(y).await?);
    if one != two {
        return None;
    }
    let (one, two) = (x.dump().await, y.dump().await);
    if one == two {
        return Some(Ok(()));
    }
    let tables: Vec<&str> = one
        .iter()
        .zip(&two)
        .filter(|(one, two)| one != two)
        .map(|((table, _), _)| *table)
        .collect();
    let mut differ = format!("{tables:?}");
    for replica in [x, y] {
        let facts = ids(
            replica,
            "SELECT 'no version of ' || row_key FROM sync_rows r WHERE EXISTS (
                SELECT 1 FROM sync_row_creations c
                WHERE c.table_id = r.table_id AND c.row_key = r.row_key
             ) AND NOT EXISTS (
                SELECT 1 FROM sync_register_versions v
                WHERE v.table_id = r.table_id AND v.row_key = r.row_key
             )
             UNION ALL
             SELECT 'fork of ' || hex(f.writer_id) || ' at ' || f.seq || ' confirmed '
                || COALESCE(m.seq, 0)
             FROM sync_fork_evidence f LEFT JOIN sync_anchor_marks m USING (writer_id)",
        )
        .await;
        differ = format!("{differ}; replica {}: {facts:?}", replica.index);
    }
    Some(Err(differ))
}

/// Records the concurrent texts of `replica` that wait because their row has a capture.
async fn note_skipped(replica: &mut Replica, ledger: &SharedLedger) {
    let rows: Vec<(String, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT v.row_key, v.writer_id, v.seq
         FROM sync_register_versions v JOIN sync_capture c USING (table_id, row_key)
         WHERE v.table_id = ? AND v.group_id = ? ORDER BY v.row_key, v.writer_id",
    )
    .bind(merge::table_param(TEXTS_TABLE))
    .bind(i64::from(text_group::TEXT.get()))
    .fetch_all(&mut replica.conn)
    .await
    .unwrap();
    let mut versions: BTreeMap<String, Vec<(WriterId, Seq)>> = BTreeMap::new();
    for (key, writer, seq) in rows {
        let version = (
            log::writer_id(&writer).unwrap(),
            u64::try_from(seq).unwrap(),
        );
        versions.entry(key).or_default().push(version);
    }
    let mut ledger = locked(ledger);
    for (key, versions) in versions {
        if versions.len() > 1 && !ledger.decided(replica.index, &key, &versions) {
            ledger.skipped.insert((replica.index, key, versions));
        }
    }
}

/// Conflicts of texts `replica` shows.
async fn open_conflicts(replica: &mut Replica) -> u64 {
    let conflicts = replica
        .engine
        .conflicts(&mut replica.conn, TEXTS_TABLE)
        .await
        .unwrap();
    conflicts.len() as u64
}

async fn run(seed: u64) -> (Counts, Coverage, Duration) {
    let _guard = SeedGuard(seed);
    // Every third seed of a shard retains so few bytes that the space evicts too.
    let bytes = if seed / SHARDS % 3 == 1 {
        FEW_BYTES
    } else {
        BYTES_PER_SPACE
    };
    let _caps = CapsOverride::new(VERSIONS_PER_GROUP, bytes);
    let mut sim = TextSim::new(seed).await;
    for step in 0..STEPS {
        if step == STEPS / 2 && sim.forks_after_a_merge {
            sim.fork_above_a_merge().await;
        }
        sim.step().await;
    }
    sim.finish().await;
    let open = open_conflicts(&mut sim.replicas[NEVER_COMPACTS]).await;
    let ledger = locked(&sim.ledger);
    let counts = Counts {
        open,
        ..ledger.counts()
    };
    (counts, sim.coverage, ledger.slowest)
}

fn run_shard(shard: u64) {
    block_on(async {
        let mut runs = 0;
        let mut counts = Counts::default();
        let mut coverage = Coverage::default();
        let mut slowest = Duration::ZERO;
        for seed in seeds(shard) {
            runs += 1;
            let (counted, covered, took) = run(seed).await;
            slowest = slowest.max(took);
            counts.add(&counted);
            coverage.add(covered);
        }
        eprintln!(
            "text runs of shard {shard}: {runs} runs, slowest merge {slowest:?}, {counts:?}, \
             {coverage:?}"
        );
        assert!(
            coverage.unequal.is_empty(),
            "replicas held the same operations and another state: {:#?}",
            coverage.unequal
        );
        // A replay or a short run need not reach everything.
        if runs < DEFAULT_SEEDS / SHARDS {
            return;
        }
        assert!(
            counts.sets.contains_key(&Outcome::Merged),
            "no run merged anything"
        );
        coverage.assert_reached();
    });
}

#[test]
fn text_runs_converge_shard_0() {
    run_shard(0);
}

#[test]
fn text_runs_converge_shard_1() {
    run_shard(1);
}

#[test]
fn text_runs_converge_shard_2() {
    run_shard(2);
}

#[test]
fn text_runs_converge_shard_3() {
    run_shard(3);
}

/// Two replicas that hold the same operations show another text while a group has no version:
/// the fork exclusion of one dropped it after the anchor confirmed the branch, so nothing it
/// displaced was retained.
#[test]
#[ignore = "a fork exclusion leaves a group without a version on some replicas"]
fn text_run_107_holds_one_state_at_every_moment() {
    block_on(async {
        let (_, coverage, _) = run(107).await;
        assert!(coverage.unequal.is_empty(), "{:#?}", coverage.unequal);
    });
}

/// Steps before, between, and after a removal and its lift.
const LIFT_STEPS: usize = 14;

/// The replicas of a lift run, by position.
const HUB: usize = 0;
const CONTENDER: usize = 1;
const MEMBER: usize = 2;
const READER: usize = 3;
const ONE: usize = 4;
const TWO: usize = 5;

/// Random edits by `editors` and exchanges within each of `islands`.
async fn mix(
    rng: &mut Rng,
    replicas: &mut [Replica],
    editors: &[usize],
    islands: &[&[usize]],
    fresh: &mut usize,
) {
    for _ in 0..LIFT_STEPS {
        for replica in replicas.iter_mut() {
            replica.now_ms += 1_000;
        }
        if rng.chance(50) {
            let editor = editors[rng.below(editors.len())];
            let replica = &mut replicas[editor];
            if let Some(mut edited) = words(replica, 0).await {
                reword(rng, &mut edited, fresh);
                write(replica, 0, &edited).await;
                seal(rng, replica).await;
            }
        } else {
            let island = islands[rng.below(islands.len())];
            let a = island[rng.below(island.len())];
            let b = island[rng.below(island.len())];
            if a != b {
                let (x, y) = pair(replicas, a, b);
                meet(rng, x, y, true).await;
            }
        }
    }
}

/// The anchor removes a member that edited a text, after two members built on its edit. A
/// reader that learned the removal edits the text: its operation supersedes those of the two
/// members, which saw the excluded operation, and omits it. A handover that never knew the
/// removal then lifts it.
/// Returns whether the devices merged anything once the lift reached the first of them.
async fn lift_run(seed: u64) -> bool {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let mut fresh = 0;
    let ledger = SharedLedger::default();
    let mut archive = Archive::new(TEXTS_TABLE, text_group::TEXT);
    let Superseded {
        hub,
        contender,
        member,
        ..
    } = superseded(seed).await;
    let mut replicas = vec![hub, contender, member];
    for index in [READER, ONE, TWO] {
        replicas.push(Replica::new(index, seed).await);
    }
    let now_ms = replicas
        .iter()
        .map(|replica| replica.now_ms)
        .max()
        .unwrap_or(START_MS);
    for replica in &mut replicas {
        replica.now_ms = now_ms;
        merging(replica, &ledger, Rules::Derived);
    }
    // The row is not the removed member's, so it stays when the removal excludes its edits.
    create(&mut replicas[ONE], 0).await;
    for other in [TWO, READER, MEMBER, HUB] {
        let (one, other) = pair(&mut replicas, ONE, other);
        other.pull(one).await;
    }
    let excluded = {
        let member = &mut replicas[MEMBER];
        let mut edited = words(member, 0).await.unwrap();
        reword(&mut rng, &mut edited, &mut fresh);
        write(member, 0, &edited).await;
        seal(&mut rng, member).await;
        (member.writer(), member.own_ops().await.len() as u64)
    };
    for editor in [ONE, TWO] {
        let (editor, member) = pair(&mut replicas, editor, MEMBER);
        editor.pull(member).await;
    }
    mix(
        &mut rng,
        &mut replicas,
        &[ONE, TWO, MEMBER],
        &[&[ONE, TWO, MEMBER]],
        &mut fresh,
    )
    .await;

    let device = replicas[MEMBER].device_id.clone();
    replicas[HUB]
        .sequence(remove_entry(&device))
        .await
        .unwrap()
        .unwrap();
    let (reader, hub) = pair(&mut replicas, READER, HUB);
    reader.pull(hub).await;
    for source in [ONE, TWO] {
        let (reader, source) = pair(&mut replicas, READER, source);
        // Only their own operations, so the reader does not store what the removal excludes.
        let ops = source.own_ops().await;
        reader.receive(&ops).await;
        apply_all(&mut rng, reader).await;
        let mut edited = words(reader, 0).await.expect("the row stays");
        reword(&mut rng, &mut edited, &mut fresh);
        write(reader, 0, &edited).await;
        seal(&mut rng, reader).await;
    }
    mix(
        &mut rng,
        &mut replicas,
        &[ONE, TWO, READER],
        &[&[READER, HUB], &[ONE, TWO, MEMBER]],
        &mut fresh,
    )
    .await;
    let reader = &mut replicas[READER];
    let (writer, last) = (reader.writer(), reader.own_ops().await.len() as u64);
    let context = log::load_context(&mut reader.conn, reader.ctx.space, writer, last)
        .await
        .unwrap()
        .flatten()
        .expect("the reader knows its own context");
    assert!(
        !context.covers(&excluded.0, excluded.1),
        "the reader saw the excluded operation"
    );

    for replica in &mut replicas {
        archive.harvest(replica).await;
    }
    let before: BTreeSet<SetId> = locked(&ledger).sets.keys().cloned().collect();
    // The lift reaches the editors one by one.
    for target in [ONE, READER, TWO, HUB] {
        let (target, contender) = pair(&mut replicas, target, CONTENDER);
        meet(&mut rng, target, contender, true).await;
        mix(
            &mut rng,
            &mut replicas,
            &[ONE, TWO, READER],
            &[&[ONE, TWO, READER, HUB, MEMBER, CONTENDER]],
            &mut fresh,
        )
        .await;
    }
    quiesce(&mut rng, &mut replicas).await;
    assert_converged(&mut replicas).await;
    for replica in &mut replicas {
        archive.harvest(replica).await;
    }
    let ledger = locked(&ledger);
    ledger.check(&archive);
    ledger
        .sets
        .iter()
        .any(|(set, decided)| decided.merged.is_some() && !before.contains(set))
}

/// Seeds of the lift simulation, one for this many of the gate's.
const GATE_SEEDS_PER_LIFT_SEED: u64 = 3;

#[test]
fn text_runs_converge_across_a_removal_and_its_lift() {
    block_on(async {
        let all = match number(SEED_VARIABLE) {
            Some(seed) => seed..seed + 1,
            None => 0..number(SEEDS_VARIABLE).unwrap_or(DEFAULT_SEEDS) / GATE_SEEDS_PER_LIFT_SEED,
        };
        let mut runs = 0;
        let mut merged = 0;
        for seed in all {
            runs += 1;
            merged += u64::from(lift_run(seed).await);
        }
        eprintln!("lift runs: {merged} of {runs} merged after the lift");
        assert!(
            merged > 0 || number(SEED_VARIABLE).is_some(),
            "no run merged after the lift"
        );
    });
}
