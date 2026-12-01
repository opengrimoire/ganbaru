//! Seeded simulation of concurrent edits of block texts that the word merge of Notes settles
//! against their retained base.
//!
//! Replicas edit shared texts under partitions, one of them mostly offline, over a network that
//! drops, duplicates, and reorders, and all but one compact. Every second seed replaces
//! compaction with a hostile writer, which signs operations that leave out what they saw and
//! sometimes two of them with one sequence. A second simulation lifts a removal after operations
//! were sealed without the excluded one. The replicas of a run share one [`Ledger`], so whenever
//! two of them settle the same versions they must use the same base and write the same bytes.
//! At quiescence, which must come within a bound, every replica holds the same state.
//!
//! [`measure`] reports how many honest concurrent edits merge.

mod measure;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ganbaru_notes::text_merge::{MergeOutcome, merge_block_text};
use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, Field, GroupId, GroupValue, Header, HlcClock,
    Operation, RowKey, Seq, SpaceId, Value, VersionVector, WriterId,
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
use super::super::replica::{Replica, START_MS, device_id, pair, quoted};
use super::peer::{fetch_wanted_records, forward, probe_forks, pull_record_pages};
use super::{
    DEFAULT_SEEDS, NEVER_COMPACTS, Rng, SEED_VARIABLE, SEEDS_VARIABLE, SeedGuard, acknowledge,
    apply_all, compact, confirmed_head, ids, number, seal, seeds,
};
use crate::acknowledge::{ACKNOWLEDGEMENT_INTERVAL_MS, KEEPALIVE_INTERVAL_MS};
use crate::domains::vault_hooks;
use crate::hooks::{
    ChangeSink, ConcurrentVersion, HookFuture, MaterializeHook, MergeBase, SettleFuture,
};
use crate::log;
use crate::manifest::vault::VAULT_MANIFEST_VERSION;
use crate::manifest::{Manifest, TableSpec};
use crate::merge;
use crate::merge_base::{NoBase, decide};
use crate::stability::CountedDevice;
use crate::{Engine, compaction_limit};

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

/// What the devices of a run decided about one set.
#[derive(Debug, Default)]
struct Decided {
    outcomes: BTreeSet<Outcome>,
    /// The base and the bytes the set was merged to.
    merged: Option<(WriterId, Seq, String)>,
}

/// Decisions of every device of a run.
#[derive(Debug, Default)]
struct Ledger {
    sets: BTreeMap<SetId, Decided>,
    slowest: Duration,
}

impl Ledger {
    fn record(&mut self, set: SetId, outcome: Outcome, merged: Option<(WriterId, Seq, String)>) {
        let decided = self.sets.entry(set.clone()).or_default();
        decided.outcomes.insert(outcome);
        let Some(merged) = merged else {
            return;
        };
        match &decided.merged {
            Some(earlier) => assert_eq!(
                *earlier, merged,
                "two devices settled the same versions of {} differently: {set:?}",
                set.0
            ),
            None => decided.merged = Some(merged),
        }
    }
}

type SharedLedger = Arc<Mutex<Ledger>>;

/// Settles concurrent texts with the word merge of Notes, and records what it decided.
struct MergeWords {
    ledger: SharedLedger,
    rules: Rules,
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

/// The word merge of both versions, which ignores their order, and how long it took.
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
    (outcome, took)
}

/// Whether the bound on versions per row evicted one that both versions saw, or a later one of
/// its writer.
async fn evicted(conn: &mut SqliteConnection, key: &str, versions: &[ConcurrentVersion]) -> bool {
    let writers: Vec<(Vec<u8>,)> = sqlx::query_as(
        "SELECT writer_id FROM sync_merge_base_frontier WHERE table_id = ? AND row_key = ?",
    )
    .bind(merge::table_param(TEXTS_TABLE))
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
    .bind(merge::table_param(TEXTS_TABLE))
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
        let home = merge::row_home(conn, TEXTS_TABLE, key)
            .await
            .unwrap()
            .expect("a settled row has a home space");
        let decision = decide(conn, home, TEXTS_TABLE, key, text_group::TEXT, versions)
            .await
            .unwrap();
        assert_eq!(
            decision.as_ref().ok(),
            base,
            "the settle input has another base"
        );
        let set = set_id(key, versions);
        let one = text(&versions[0].value);
        if versions.iter().all(|version| text(&version.value) == one) {
            self.record(set, Outcome::Equal, None);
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
                    NoBase::NoCandidate if evicted(conn, key, versions).await => {
                        ("no candidate, some evicted", None)
                    }
                    NoBase::NoCandidate => ("no candidate", None),
                    NoBase::Incomparable => match equal_tips(conn, home, key, versions).await {
                        Some(base) if self.rules == Rules::EqualCandidates => (EQUAL, Some(base)),
                        Some(_) => (EQUAL, None),
                        None => ("incomparable candidates", None),
                    },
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
                        self.record(set, outcome, None);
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
        let (outcome, took) = merged(&base.value, one, two);
        {
            let mut ledger = self.ledger.lock().unwrap_or_else(PoisonError::into_inner);
            ledger.slowest = ledger.slowest.max(took);
        }
        match outcome {
            MergeOutcome::Merged(text) => {
                let bytes = (base.writer, base.seq, text.clone());
                self.record(set, Outcome::Merged, Some(bytes));
                Some(Value::new(vec![Field::Text(text)]).unwrap())
            }
            MergeOutcome::Abstained(reason) => {
                self.record(set, Outcome::Core(format!("{reason:?}")), None);
                None
            }
        }
    }

    fn record(&self, set: SetId, outcome: Outcome, merged: Option<(WriterId, Seq, String)>) {
        self.ledger
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(set, outcome, merged);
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
        &[text_group::TEXT]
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
                    ledger: Arc::clone(ledger),
                    rules,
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
    /// Learns what the others sealed. It seals nothing after its first operations, so it merges
    /// nothing and never takes back the operations of the branches, which it did not seal.
    replica: Replica,
    /// Operations of each branch, from the genesis.
    branches: Vec<Vec<Vec<u8>>>,
    /// Context of each branch's last operation.
    named: Vec<VersionVector>,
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
        }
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
            if other == writer || seq <= named || rng.chance(40) {
                continue;
            }
            let seq = if rng.chance(50) {
                seq
            } else {
                named + 1 + rng.next() % (seq - named)
            };
            dependencies.push((other, seq));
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
    rng: Rng,
    /// The replicas that edit, then the anchor.
    replicas: Vec<Replica>,
    offline: Vec<bool>,
    /// The side of a partition each replica is on.
    side: Vec<bool>,
    hostile: Option<Hostile>,
    fresh: usize,
    /// How many replicas edit texts; the others of [`REPLICAS`] only relay and acknowledge.
    editors: usize,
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
        let hostile = if seed.is_multiple_of(2) {
            None
        } else {
            Some(Hostile::new(REPLICAS + 1, seed, &mut replicas[0]).await)
        };
        let editors = 2 + rng.below(REPLICAS - 1);
        let mut offline = vec![false; replicas.len()];
        offline[MOSTLY_OFFLINE] = true;
        Self {
            rng,
            side: vec![false; replicas.len()],
            replicas,
            offline,
            hostile,
            fresh: 0,
            editors,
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
            _ => {
                if self.hostile.is_some() {
                    self.act_hostile().await;
                } else {
                    self.compact(index).await;
                }
            }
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
            0..=4 => {
                let known = hostile.replica.stored_vector().await;
                let writer = hostile.replica.writer();
                let mut ops = replicas[index].ops_since(&known).await;
                ops.retain(|op| Envelope::decode(op).unwrap().writer != writer);
                hostile.replica.receive(&ops).await;
                hostile.replica.apply_all().await.unwrap();
            }
            5 => hostile.equivocate(),
            6..=12 => hostile.write(rng, fresh).await,
            _ => {
                let branch = rng.below(hostile.branches.len());
                hostile.send(rng, branch, &mut replicas[index]).await;
            }
        }
    }

    /// Compacts the anchor up to what every editing replica acknowledged, and `index` too unless
    /// it is the replica that never compacts.
    async fn compact(&mut self, index: usize) {
        let Self { rng, replicas, .. } = self;
        let batch = 1 + rng.below(16);
        let (replica, anchor) = pair(replicas, index, REPLICAS);
        let devices: Vec<CountedDevice> = (0..REPLICAS)
            .map(|index| CountedDevice {
                device_id: device_id(index),
                linked_at_ms: Some(START_MS),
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

    async fn finish(&mut self) {
        let Self {
            rng,
            replicas,
            hostile,
            ..
        } = self;
        if let Some(hostile) = hostile {
            let branches = 0..hostile.branches.len();
            for (branch, replica) in branches.zip(replicas.iter_mut()) {
                hostile.send(rng, branch, replica).await;
            }
        }
        quiesce(rng, replicas).await;
        assert_converged(replicas).await;
        if hostile.is_none() {
            for replica in replicas.iter_mut() {
                replica.now_ms += KEEPALIVE_INTERVAL_MS;
            }
            quiesce(rng, replicas).await;
            for index in 0..REPLICAS {
                self.compact(index).await;
            }
            assert_converged(&mut self.replicas).await;
        }
    }
}

/// Outcomes of the sets of a run that are conflicts, the best one of each set.
fn outcomes(ledger: &SharedLedger) -> BTreeMap<Outcome, u64> {
    let mut counts = BTreeMap::new();
    let ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
    for decided in ledger.sets.values() {
        let best = decided.outcomes.first().expect("a decided set").clone();
        if best != Outcome::Equal {
            *counts.entry(best).or_default() += 1;
        }
    }
    counts
}

async fn run(seed: u64) -> (BTreeMap<Outcome, u64>, Duration) {
    let _guard = SeedGuard(seed);
    let mut sim = TextSim::new(seed).await;
    for _ in 0..STEPS {
        sim.step().await;
    }
    sim.finish().await;
    let slowest = sim
        .ledger
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .slowest;
    (outcomes(&sim.ledger), slowest)
}

fn run_shard(shard: u64) {
    block_on(async {
        let mut runs = 0;
        let mut counts: BTreeMap<Outcome, u64> = BTreeMap::new();
        let mut slowest = Duration::ZERO;
        for seed in seeds(shard) {
            runs += 1;
            let (outcomes, took) = run(seed).await;
            slowest = slowest.max(took);
            for (outcome, count) in outcomes {
                *counts.entry(outcome).or_default() += count;
            }
        }
        eprintln!("text runs of shard {shard}: {runs} runs, slowest merge {slowest:?}, {counts:?}");
        assert!(
            counts.contains_key(&Outcome::Merged) || number(SEED_VARIABLE).is_some(),
            "no run merged anything"
        );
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
async fn lift_run(seed: u64) {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let mut fresh = 0;
    let ledger = SharedLedger::default();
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
        for seed in all {
            lift_run(seed).await;
        }
    });
}
