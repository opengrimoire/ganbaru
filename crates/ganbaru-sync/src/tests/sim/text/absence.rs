//! Measures what two people meet on each text once they are connected again after hours apart,
//! for several caps on the retained versions.
//!
//! Both edit texts in separate places while their devices have no path to each other, with the
//! versions a steady typist leaves in the block editor. Nobody edits or picks a version after
//! the reconnection, so every text both edited ends with one text or on a conflict card. The
//! runs assert only that the devices converge and that a text without a card holds the edits of
//! both; the fractions are reported. Only a soak run measures, one session per soak seed.

use std::collections::BTreeMap;

use super::super::super::block_on;
use super::super::super::fixture::TEXTS_TABLE;
use super::super::super::replica::{Replica, converge};
use super::super::{Rng, SEEDS_VARIABLE, SeedGuard, acknowledge, number};
use super::{
    Outcome, Rules, SharedLedger, WORDS, create, first_words, locked, merging, open_conflicts,
    row_key, words, write,
};
use crate::merge_base::{BYTES_PER_SPACE, CapsOverride, VERSIONS_PER_GROUP};

const TEXTS: usize = 12;
/// Chance in percent that a person edits a text while apart.
const EDIT_PERCENT: u64 = 80;
/// Most visits of a person to one text while apart.
const MOST_VISITS: usize = 3;
/// Time between visits, which spreads a session over hours.
const VISIT_MS: u64 = 5 * 60_000;
/// Letters of every typed word.
const LETTERS: usize = 5;

/// The block editor saves a text once nothing was typed for this long; a save wakes the sync
/// service, which waits the second time and seals all that was saved in a pass of about the third.
const SAVE_DEBOUNCE_MS: u64 = 350;
const COMMIT_DEBOUNCE_MS: u64 = 750;
const PASS_MS: u64 = 100;

/// Gaps of a steady typist between the letters of a word, before a word, and before every eighth
/// word on average, in milliseconds.
const LETTER_MS: (u64, u64) = (90, 260);
const WORD_MS: (u64, u64) = (150, 700);
const PAUSE_MS: (u64, u64) = (1_000, 4_000);

fn between(rng: &mut Rng, (low, high): (u64, u64)) -> u64 {
    low + rng.next() % (high - low + 1)
}

/// The versions of `letters` typed letters, as how many of them each holds, and the time taken.
fn versions(rng: &mut Rng, letters: usize) -> (Vec<usize>, u64) {
    let mut keys = Vec::with_capacity(letters);
    let mut at = 0;
    for letter in 0..letters {
        at += if letter % LETTERS != 0 {
            between(rng, LETTER_MS)
        } else if rng.below(8) == 0 {
            between(rng, PAUSE_MS)
        } else {
            between(rng, WORD_MS)
        };
        keys.push(at);
    }
    // When each save happens, and how many letters it holds.
    let saves: Vec<(u64, usize)> = (0..letters)
        .filter(|key| {
            keys.get(key + 1)
                .is_none_or(|next| next - keys[*key] > SAVE_DEBOUNCE_MS)
        })
        .map(|key| (keys[key] + SAVE_DEBOUNCE_MS, key + 1))
        .collect();
    let mut held = Vec::new();
    let mut next = 0;
    let mut free = 0;
    while next < saves.len() {
        let sealed = saves[next].0.max(free) + COMMIT_DEBOUNCE_MS;
        while next < saves.len() && saves[next].0 <= sealed {
            next += 1;
        }
        held.push(saves[next - 1].1);
        free = sealed + PASS_MS;
    }
    (held, at)
}

/// Words a visit types: a correction, a sentence, or a paragraph.
fn visit_words(rng: &mut Rng) -> usize {
    match rng.below(10) {
        0..=4 => 1 + rng.below(2),
        5..=8 => 6 + rng.below(10),
        _ => 30 + rng.below(40),
    }
}

/// A word of letters that no other number gives.
fn word(mut number: usize) -> String {
    let mut letters = String::new();
    for _ in 0..LETTERS {
        letters.push(char::from(b'a' + (number % 26) as u8));
        number /= 26;
    }
    letters
}

/// Bounds on the versions of the side that wrote more, by which the texts are reported.
const BUCKETS: [usize; 6] = [4, 8, 16, 32, 128, usize::MAX];

#[derive(Default)]
struct Tally {
    /// Texts both edited that ended without a card, and all, by [`BUCKETS`].
    buckets: [(u64, u64); BUCKETS.len()],
    /// The first cause of each card.
    causes: BTreeMap<String, u64>,
    /// Versions each side wrote to each text both edited.
    versions: Vec<usize>,
    typed_ms: u64,
    sealed: u64,
}

async fn session(seed: u64, tally: &mut Tally) {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let ledger = SharedLedger::default();
    let mut replicas = Vec::new();
    for index in 0..2 {
        let mut replica = Replica::new(index, seed).await;
        merging(&mut replica, &ledger, Rules::Derived);
        replicas.push(replica);
    }
    let mut fresh = 0;
    for row in 0..TEXTS {
        create(&mut replicas[0], row).await;
    }
    converge(&mut replicas).await;
    for row in 0..TEXTS {
        let replica = &mut replicas[rng.below(2)];
        let mut edited = words(replica, row).await.expect("the text stays");
        fresh += 1;
        edited[WORDS / 2] = word(fresh);
        write(replica, row, &edited).await;
        replica.seal().await.unwrap();
    }
    converge(&mut replicas).await;
    for replica in &mut replicas {
        replica.now_ms += VISIT_MS;
        acknowledge(&mut rng, replica).await;
    }
    converge(&mut replicas).await;
    let mut written = [[0_usize; 2]; TEXTS];
    let mut last_texts: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
    for (row, sides) in written.iter_mut().enumerate() {
        for (person, side) in sides.iter_mut().enumerate() {
            if !rng.chance(EDIT_PERCENT) {
                continue;
            }
            for _ in 0..1 + rng.below(MOST_VISITS) {
                let replica = &mut replicas[person];
                replica.now_ms += VISIT_MS;
                let start = words(replica, row).await.expect("the text stays");
                let offset = rng.below(WORDS / 3);
                let at = if person == 0 {
                    offset
                } else {
                    start.len() - 1 - offset
                };
                let typed = visit_words(&mut rng);
                let replacements: Vec<String> = (0..typed)
                    .map(|word_of| word(fresh + word_of + 1))
                    .collect();
                fresh += typed;
                let (held, took) = versions(&mut rng, typed * LETTERS);
                tally.typed_ms += took;
                for letters in held {
                    let mut shown = replacements[..letters / LETTERS].to_vec();
                    if letters % LETTERS > 0 {
                        let word = &replacements[letters / LETTERS];
                        shown.push(word[..letters % LETTERS].to_owned());
                    }
                    let mut edited = start.clone();
                    edited.splice(at..=at, shown);
                    replica.now_ms += SAVE_DEBOUNCE_MS + COMMIT_DEBOUNCE_MS;
                    write(replica, row, &edited).await;
                    replica.seal().await.unwrap();
                    *side += 1;
                    tally.sealed += 1;
                    last_texts.insert((row, person), edited);
                }
            }
        }
    }
    assert_eq!(open_conflicts(&mut replicas[0]).await, 0);
    let before = locked(&ledger).decisions.len();
    converge(&mut replicas).await;
    let expected = replicas[0].dump().await;
    assert_eq!(replicas[1].dump().await, expected, "the devices diverged");
    let first = &mut replicas[0];
    let cards: Vec<String> = first
        .engine
        .conflicts(&mut first.conn, TEXTS_TABLE)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.row_key)
        .collect();
    for (row, sides) in written.iter().enumerate() {
        if sides.contains(&0) {
            continue;
        }
        let key = row_key(row);
        let merged = !cards.contains(&key);
        let bucket = BUCKETS
            .iter()
            .position(|bound| sides[0].max(sides[1]) <= *bound)
            .expect("the last bucket has no bound");
        tally.versions.extend(sides);
        tally.buckets[bucket].0 += u64::from(merged);
        tally.buckets[bucket].1 += 1;
        if !merged {
            let cause = locked(&ledger).decisions[before..]
                .iter()
                .find_map(|(row, outcome)| match outcome {
                    Outcome::Core(reason) if *row == key => Some(reason.clone()),
                    Outcome::NoBase(reason, _) if *row == key => Some((*reason).to_owned()),
                    _ => None,
                })
                .unwrap_or_else(|| "not decided".to_owned());
            *tally.causes.entry(cause).or_default() += 1;
            continue;
        }
        let shown = words(&mut replicas[0], row).await.expect("the text stays");
        for person in 0..2 {
            for word in &last_texts[&(row, person)] {
                assert!(
                    shown.contains(word) || first_words().contains(word),
                    "the merge of {key} lost {word} of person {person}"
                );
            }
        }
    }
}

fn share((part, whole): (u64, u64)) -> String {
    let percent = 100.0 * part as f64 / whole.max(1) as f64;
    format!("{part} of {whole} ({percent:.1}%)")
}

fn measure(cap: i64) {
    let Some(sessions) = number(SEEDS_VARIABLE) else {
        return;
    };
    let mut tally = Tally::default();
    block_on(async {
        let _caps = CapsOverride::new(cap, BYTES_PER_SPACE);
        for seed in 0..sessions {
            session(seed, &mut tally).await;
        }
    });
    let all = tally
        .buckets
        .iter()
        .fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    tally.versions.sort_unstable();
    let quantile = |percent: usize| {
        let at = tally.versions.len().saturating_sub(1) * percent / 100;
        tally.versions.get(at).unwrap_or(&0)
    };
    let mut lines = vec![format!(
        "ABSENCE cap {cap}: {sessions} sessions, one text without a card {}; versions of a side \
         per text quartiles {}/{}/{}, p90 {}, most {}; {:.1} versions per minute typed",
        share(all),
        quantile(25),
        quantile(50),
        quantile(75),
        quantile(90),
        quantile(100),
        tally.sealed as f64 * 60_000.0 / tally.typed_ms.max(1) as f64,
    )];
    for (bound, bucket) in BUCKETS.iter().zip(tally.buckets) {
        lines.push(format!(
            "ABSENCE   cap {cap}: at most {bound} versions on a side: {}",
            share(bucket)
        ));
    }
    for (cause, cards) in &tally.causes {
        lines.push(format!("ABSENCE   cap {cap}: card, {cause}: {cards}"));
    }
    eprintln!("{}", lines.join("\n"));
}

#[test]
fn measured_absences_converge_with_the_cap() {
    measure(VERSIONS_PER_GROUP);
}

#[test]
fn measured_absences_converge_with_32_versions() {
    measure(32);
}

#[test]
fn measured_absences_converge_with_128_versions() {
    measure(128);
}
