//! Measures how many honest concurrent edits of separate words the word merge settles, and why
//! the others stay on the conflict card, for several numbers of writers.
//!
//! Every writer edits its own words, with words nobody edits between them, so a person would
//! expect each pair of edits to merge. The runs assert only that the devices converge to equal
//! bytes; the fractions are reported. A soak run repeats each scenario under relaxed [`Rules`],
//! which shows what the rules cost.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use super::super::super::block_on;
use super::super::super::fixture::{TEXTS_TABLE, text_group};
use super::super::super::replica::{Replica, converge, pair};
use super::super::{Rng, SEEDS_VARIABLE, SeedGuard, number};
use super::{
    Ledger, Outcome, ROWS, Rules, SharedLedger, WORDS, acknowledge, create, first_words, merging,
    outcomes, row_key, words, write,
};

/// Seconds of a session, long enough for acknowledgements to fall due more than once.
const SESSION_SECONDS: u64 = 1_500;
/// Chance in percent per second that a typing person's text is saved: about every 7 seconds.
const SAVE_PERCENT: u64 = 15;
/// Chance in permille per second that a typing person pauses, after 100 seconds on average.
const PAUSE_PERMILLE: usize = 10;
/// Chance in permille per second that a pausing person types again, after 50 seconds on average.
const RESUME_PERMILLE: usize = 20;
/// Chance in permille per second that a person moves to another text.
const MOVE_PERMILLE: usize = 10;
/// Chance in permille per second that a device loses the network, about once in 17 minutes.
const OFFLINE_PERMILLE: usize = 1;
/// Shortest and longest time without the network, in seconds.
const OFFLINE_SECONDS: (u64, u64) = (30, 240);
/// Shortest and longest delivery between two connected devices, in seconds.
const DELIVERY_SECONDS: (u64, u64) = (1, 3);
/// Chance in percent per second that an extra device edits something unrelated: every 50 seconds.
const UNRELATED_PERCENT: u64 = 2;
/// Seconds a person leaves a conflict card open before picking a version.
const CARD_SECONDS: u64 = 60;
/// Seeds of each scenario without a soak count.
const SEEDS: u64 = 1;
/// Most writers that edit words in any scenario.
const MAX_WRITERS: usize = 4;

/// What a device does during a session.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Edits words of its own.
    Editor,
    /// Only receives and acknowledges.
    Reader,
    /// Edits rows nobody else edits.
    Unrelated,
}

struct Device {
    role: Role,
    typing: bool,
    row: usize,
    offline_until: u64,
    /// Since when the device has shown a card on each text.
    card_since: [Option<u64>; ROWS],
}

#[derive(Default)]
struct Tally {
    edits: u64,
    sets: BTreeMap<Outcome, u64>,
    /// Sets of exactly two edits that people made, rather than of a merge.
    plain: BTreeMap<Outcome, u64>,
    /// Cards a person resolved.
    cards: u64,
    /// Words whose last edit the final texts hold, of all words anyone edited.
    kept: u64,
    words: u64,
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.edits += other.edits;
        self.cards += other.cards;
        self.kept += other.kept;
        self.words += other.words;
        for (outcome, count) in other.sets {
            *self.sets.entry(outcome).or_default() += count;
        }
        for (outcome, count) in other.plain {
            *self.plain.entry(outcome).or_default() += count;
        }
    }
}

fn between(rng: &mut Rng, (low, high): (u64, u64)) -> u64 {
    low + rng.next() % (high - low + 1)
}

fn shares(sets: &BTreeMap<Outcome, u64>) -> (u64, u64, u64) {
    let total: u64 = sets.values().sum();
    let merged = sets.get(&Outcome::Merged).copied().unwrap_or(0);
    // Pairs with a base that only a rule about third writers refuses, and that merge with it.
    let third = sets
        .iter()
        .filter(|(outcome, _)| matches!(outcome, Outcome::NoBase(_, true)))
        .map(|(_, count)| count)
        .sum();
    (total, merged, third)
}

/// Whether the text of `key` shows a conflict card.
async fn has_card(replica: &mut Replica, key: &str) -> bool {
    replica
        .engine
        .conflicts(&mut replica.conn, TEXTS_TABLE)
        .await
        .unwrap()
        .iter()
        .any(|row| row.row_key == key)
}

/// Picks the shown version on the card of `key`.
async fn pick_shown(replica: &mut Replica, key: &str) {
    replica
        .engine
        .force_group(
            &mut replica.conn,
            TEXTS_TABLE,
            key,
            text_group::TEXT,
            replica.now_ms,
        )
        .await
        .unwrap();
    replica.seal().await.unwrap();
}

async fn session(seed: u64, roles: &[Role], rules: Rules) -> Tally {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let ledger = SharedLedger::default();
    let mut tally = Tally::default();
    let mut replicas = Vec::with_capacity(roles.len());
    let mut devices = Vec::with_capacity(roles.len());
    for (index, &role) in roles.iter().enumerate() {
        let mut replica = Replica::new(index, seed).await;
        merging(&mut replica, &ledger, rules);
        replicas.push(replica);
        devices.push(Device {
            role,
            typing: true,
            row: index % ROWS,
            offline_until: 0,
            card_since: [None; ROWS],
        });
    }
    for row in 0..ROWS {
        create(&mut replicas[0], row).await;
    }
    converge(&mut replicas).await;
    let editors: Vec<usize> = (0..roles.len())
        .filter(|index| roles[*index] == Role::Editor)
        .collect();
    let count = replicas.len();
    let mut due = vec![vec![0_u64; count]; count];
    let mut last_words: BTreeMap<(usize, usize), String> = BTreeMap::new();
    let mut made = std::collections::BTreeSet::new();
    let mut fresh = 0;
    for now in 0..SESSION_SECONDS {
        for replica in &mut replicas {
            replica.now_ms += 1_000;
        }
        for (device, replica) in devices.iter_mut().zip(&mut replicas) {
            if device.offline_until <= now && rng.below(1_000) < OFFLINE_PERMILLE {
                device.offline_until = now + between(&mut rng, OFFLINE_SECONDS);
            }
            match device.role {
                Role::Reader => {}
                Role::Unrelated => {
                    if rng.chance(UNRELATED_PERCENT) {
                        fresh += 1;
                        replica
                            .exec(&format!(
                                "INSERT INTO fixture_memos (id, label) VALUES ('memo-{fresh}', 'x')"
                            ))
                            .await;
                        replica.seal().await.unwrap();
                    }
                }
                Role::Editor => {
                    let flip = if device.typing {
                        PAUSE_PERMILLE
                    } else {
                        RESUME_PERMILLE
                    };
                    device.typing ^= rng.below(1_000) < flip;
                    if rng.below(1_000) < MOVE_PERMILLE {
                        device.row = rng.below(ROWS);
                    }
                    if !device.typing || !rng.chance(SAVE_PERCENT) {
                        continue;
                    }
                    let position = editors
                        .iter()
                        .position(|editor| *editor == replica.index)
                        .expect("an editor");
                    // Every second word belongs to nobody.
                    let slots = WORDS / (2 * MAX_WRITERS);
                    let slot = 2 * (position + MAX_WRITERS * rng.below(slots));
                    let mut edited = words(replica, device.row).await.expect("the text stays");
                    assert_eq!(edited.len(), WORDS, "a merge kept every word");
                    fresh += 1;
                    edited[slot] = format!("n{fresh}");
                    last_words.insert((device.row, slot), edited[slot].clone());
                    write(replica, device.row, &edited).await;
                    replica.seal().await.unwrap();
                    let writer = replica.writer();
                    made.insert((writer, replica.stored_vector().await.get(&writer)));
                    tally.edits += 1;
                }
            }
        }
        for to in 0..count {
            for from in 0..count {
                if to == from
                    || due[to][from] > now
                    || devices[to].offline_until > now
                    || devices[from].offline_until > now
                {
                    continue;
                }
                due[to][from] = now + between(&mut rng, DELIVERY_SECONDS);
                let (receiver, sender) = pair(&mut replicas, to, from);
                let known = receiver.stored_vector().await;
                let ops = sender.ops_since(&known).await;
                if ops.is_empty() {
                    continue;
                }
                receiver.receive(&ops).await;
                receiver.apply_all().await.unwrap();
                // A pass ends by sealing what it settled.
                receiver.seal().await.unwrap();
                acknowledge(&mut rng, receiver).await;
            }
        }
        for &editor in &editors {
            for row in 0..ROWS {
                let key = row_key(row);
                let since = &mut devices[editor].card_since[row];
                if !has_card(&mut replicas[editor], &key).await {
                    *since = None;
                } else if now - *since.get_or_insert(now) >= CARD_SECONDS {
                    pick_shown(&mut replicas[editor], &key).await;
                    tally.cards += 1;
                    *since = None;
                }
            }
        }
    }
    converge(&mut replicas).await;
    let expected = replicas[0].dump().await;
    for replica in &mut replicas {
        assert_eq!(
            replica.dump().await,
            expected,
            "replica {} diverged",
            replica.index
        );
    }
    for row in 0..ROWS {
        let shown = words(&mut replicas[0], row).await.expect("the text stays");
        assert_eq!(shown.len(), first_words().len());
        for ((edited, slot), word) in &last_words {
            if *edited == row {
                tally.words += 1;
                tally.kept += u64::from(shown[*slot] == *word);
            }
        }
    }
    tally.sets = outcomes(&ledger);
    let ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
    tally.plain = plain(&ledger, &made);
    tally
}

/// The outcomes of the sets of exactly two versions that are both edits in `made`.
fn plain(
    ledger: &Ledger,
    made: &std::collections::BTreeSet<(ganbaru_sync_contracts::WriterId, u64)>,
) -> BTreeMap<Outcome, u64> {
    let mut counts = BTreeMap::new();
    for ((_, versions), decided) in &ledger.sets {
        let two_edits = versions.len() == 2
            && versions
                .iter()
                .all(|(writer, seq, ..)| made.contains(&(*writer, *seq)));
        let best = decided.outcomes.first().expect("a decided set").clone();
        if two_edits && best != Outcome::Equal {
            *counts.entry(best).or_default() += 1;
        }
    }
    counts
}

fn report(scenario: &str, variant: &str, seeds: u64, tally: &Tally) {
    let percent = |part: u64, whole: u64| {
        if whole == 0 {
            0.0
        } else {
            100.0 * part as f64 / whole as f64
        }
    };
    let (total, merged, third) = shares(&tally.sets);
    let (plain_total, plain_merged, plain_third) = shares(&tally.plain);
    let mut lines = vec![format!(
        "MEASURE {scenario}, {variant}: {seeds} sessions, {} edits, {total} concurrent sets, \
         merged {merged} ({:.1}%), card {} ({:.1}%), card by the third writer rules alone \
         {third} ({:.1}%); pairs of edits {plain_total}, merged {plain_merged} ({:.1}%), third \
         writer rules alone {plain_third} ({:.1}%); cards resolved {}; last words kept {} of {}",
        tally.edits,
        percent(merged, total),
        total - merged,
        percent(total - merged, total),
        percent(third, total),
        percent(plain_merged, plain_total),
        percent(plain_third, plain_total),
        tally.cards,
        tally.kept,
        tally.words,
    )];
    for (outcome, count) in &tally.sets {
        lines.push(format!(
            "MEASURE   {scenario}, {variant}: {outcome:?} {count}"
        ));
    }
    eprintln!("{}", lines.join("\n"));
}

/// Measured sessions per soak seed of the gate, which is far shorter than one session.
const GATE_SEEDS_PER_SESSION: u64 = 100;

fn measure(scenario: &str, roles: &[Role]) {
    block_on(async {
        let seeds = number(SEEDS_VARIABLE)
            .map_or(SEEDS, |seeds| (seeds / GATE_SEEDS_PER_SESSION).max(SEEDS));
        // Only a soak run asks what the rules cost.
        let relaxed = number(SEEDS_VARIABLE).is_some();
        for rules in [Rules::Derived, Rules::ThirdWriters, Rules::EqualCandidates] {
            let third_writer = roles.len() > 2;
            if rules != Rules::Derived && !relaxed || rules == Rules::ThirdWriters && !third_writer
            {
                continue;
            }
            let mut total = Tally::default();
            for seed in 0..seeds {
                total.add(session(seed, roles, rules).await);
            }
            report(scenario, &format!("{rules:?}"), seeds, &total);
        }
    });
}

use Role::{Editor, Reader, Unrelated};

#[test]
fn measured_sessions_converge_with_two_writers() {
    measure("(a) two writers", &[Editor, Editor]);
}

#[test]
fn measured_sessions_converge_with_three_writers() {
    measure("(b) three writers", &[Editor, Editor, Editor]);
}

#[test]
fn measured_sessions_converge_with_two_devices_each_that_acknowledge() {
    measure(
        "(c) two people, extra devices acknowledge",
        &[Editor, Editor, Reader, Reader],
    );
}

#[test]
fn measured_sessions_converge_with_two_devices_each_that_edit_elsewhere() {
    measure(
        "(c) two people, extra devices edit elsewhere",
        &[Editor, Editor, Unrelated, Unrelated],
    );
}

#[test]
fn measured_sessions_converge_with_four_writers() {
    measure("(d) four writers", &[Editor; 4]);
}
