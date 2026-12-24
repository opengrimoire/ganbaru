//! Schedules the random runs do not reach: a row shared into another space while versions of
//! the old one were retained, an installation that bootstraps from a checkpoint after the true
//! base of a pair was displaced, and texts as large as a block holds.

use std::sync::Arc;
use std::time::Instant;

use super::super::spaces::{apply_spaces, exchange, found, seal_spaces, settle, task_sql, vault};
use super::*;
use crate::manifest::vault::projects::TASKS_TABLE;
use crate::tests::checkpoint::{Source, confirm, guest_device, import, source};
use crate::tests::merge_base::MANIFEST as TITLES;
use crate::tests::replica::{Identity, device_key};

const TASK: &str = "task-1";
/// The bound of Notes on the bytes of one text.
const MAX_BLOCK_TEXT_BYTES: usize = 256 * 1024;
/// The bound of the word merge on the tokens of a side its search looks at.
const MAX_MIDDLE_TOKENS: usize = 8 * 1024;
/// Every how many words of such a middle one is replaced to stay just within the bound of 512
/// insertions and deletions.
const EDIT_DISTANCE_WORDS: usize = 17;

/// Makes `replica` settle task titles with the word merge.
fn merging_titles(replica: &mut Replica, ledger: &SharedLedger) {
    replica.engine = Engine::with(
        &TITLES,
        test_adapters(),
        with_notes_hooks(vault_hooks())
            .with(LISTS_TABLE, Box::new(FixtureHook))
            .with(OVERRIDES_TABLE, Box::new(OverrideHook::default()))
            .with(
                TASKS_TABLE,
                Box::new(MergeWords {
                    device: replica.index,
                    ledger: Arc::clone(ledger),
                    rules: Rules::Derived,
                    table: TASKS_TABLE,
                    group: task_group::TITLE,
                }),
            ),
    )
    .expect("the manifest and hooks should agree");
}

async fn title(replica: &mut Replica) -> Vec<String> {
    let title: String = sqlx::query_scalar("SELECT title FROM project_tasks WHERE id = ?")
        .bind(TASK)
        .fetch_one(&mut replica.conn)
        .await
        .unwrap();
    decoded(&title)
}

/// Rewrites word `at` of the title as `replica` shows it.
async fn retitle(replica: &mut Replica, at: usize, word: &str) {
    let mut words = title(replica).await;
    words[at] = word.to_owned();
    let title = quoted(&encoded(&words));
    replica
        .exec(&format!(
            "UPDATE project_tasks SET title = {title} WHERE id = '{TASK}'"
        ))
        .await;
}

/// Asserts that a pair merged since `before` sets were decided, and that every base is right.
async fn assert_merged_since(
    before: usize,
    ledger: &SharedLedger,
    archive: &mut Archive,
    replicas: &mut [&mut Replica],
) {
    for replica in replicas.iter_mut() {
        archive.harvest(replica).await;
    }
    let ledger = locked(ledger);
    ledger.check(archive);
    let merged = ledger
        .sets
        .values()
        .filter(|decided| decided.merged.is_some())
        .count();
    assert!(merged > before, "nothing merged: {:?}", ledger.counts());
}

#[test]
fn text_bases_of_a_shared_row_are_versions_of_its_space() {
    block_on(async {
        let ledger = SharedLedger::default();
        let mut archive = Archive::new(TASKS_TABLE, task_group::TITLE);
        let mut replicas = vault(0x5b1, 2).await;
        for replica in &mut replicas {
            merging_titles(replica, &ledger);
        }
        let first = encoded(&first_words());
        replicas[1].exec(&task_sql(TASK, 0, &first, 3)).await;
        replicas[1].seal().await.unwrap();
        settle(&mut replicas).await;
        for word in 0..4 {
            retitle(&mut replicas[1], 0, &format!("personal{word}")).await;
            replicas[1].seal().await.unwrap();
        }
        settle(&mut replicas).await;
        for replica in &mut replicas {
            assert!(
                replica.count("SELECT COUNT(*) FROM sync_merge_bases").await > 0,
                "versions from before the share"
            );
        }
        let shared = found(&mut replicas, "project-0").await;
        replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
        apply_spaces(&mut replicas[0]).await;
        settle(&mut replicas).await;
        // Concurrent edits right above the baseline, then further ones above the space's own
        // versions. The first pair has at most the baseline in common.
        let mut merged = 0;
        for round in 0..4 {
            if round > 0 {
                retitle(&mut replicas[1], 0, &format!("r{round}")).await;
                seal_spaces(&mut replicas[1]).await;
                settle(&mut replicas).await;
            }
            for (index, at) in [(1, 10), (2, 30)] {
                retitle(&mut replicas[index], at, &format!("r{round}w{index}")).await;
                seal_spaces(&mut replicas[index]).await;
            }
            let spaces = replicas[1].spaces();
            for (to, from) in [(1, 2), (2, 1)] {
                let (to, from) = pair(&mut replicas, to, from);
                exchange(to, from, &spaces).await;
            }
            settle(&mut replicas).await;
            let mut all: Vec<&mut Replica> = replicas.iter_mut().collect();
            if round > 0 {
                assert_merged_since(merged, &ledger, &mut archive, &mut all).await;
            }
            merged = locked(&ledger)
                .sets
                .values()
                .filter(|decided| decided.merged.is_some())
                .count();
            let shown = title(&mut replicas[0]).await;
            for replica in &mut replicas {
                assert_eq!(title(replica).await, shown);
            }
        }
    });
}

#[test]
fn text_bases_of_a_pair_hold_on_an_installation_from_a_checkpoint() {
    block_on(async {
        let _caps = CapsOverride::new(2, BYTES_PER_SPACE);
        let ledger = SharedLedger::default();
        let mut archive = Archive::new(TASKS_TABLE, task_group::TITLE);
        let mut source = source(0x5b, 1).await;
        let space = source.shared.ctx.space;
        merging_titles(&mut source.founder, &ledger);
        let guest_key = device_key(&source.guest, 0);
        let unused = Identity::new([0; 32], &guest_key, &guest_device(), None);
        let anchor = std::mem::replace(&mut source.shared.anchor, unused);
        source.founder.hold(source.shared.ctx.clone(), anchor);
        source.founder.enter(space);
        let first = quoted(&encoded(&first_words()));
        source
            .founder
            .exec(&format!(
                "UPDATE project_tasks SET title = {first} WHERE id = '{TASK}'"
            ))
            .await;
        source.founder.seal().await.unwrap();

        let mut joiners = Vec::new();
        // Both installations are of the guest's one device.
        let join = async |source: &mut Source, seed: u8| {
            let bytes = source.build().await;
            let mut joiner = source.joiner(0x5b).await;
            joiner.index = usize::from(seed);
            merging_titles(&mut joiner, &ledger);
            let imported = import(&mut joiner, &bytes, source, &guest_device())
                .await
                .unwrap();
            joiner.hold(
                imported.ctx,
                Identity::new([seed; 32], &guest_key, &guest_device(), None),
            );
            confirm(&mut joiner, space).await;
            joiner.enter(space);
            joiner
        };
        joiners.push(join(&mut source, 0x5c).await);
        // The founder displaces the base of the pair with the edits the joiner does not see.
        retitle(&mut joiners[0], 30, "late").await;
        joiners[0].seal().await.unwrap();
        for edit in 0..5 {
            retitle(&mut source.founder, 10, &format!("early{edit}")).await;
            source.founder.seal().await.unwrap();
        }
        assert!(
            source
                .founder
                .count("SELECT COUNT(*) FROM sync_merge_base_frontier")
                .await
                > 0
        );
        joiners.push(join(&mut source, 0x5d).await);
        // The displaced pair meets on every installation.
        for _ in 0..3 {
            for joiner in &mut joiners {
                source.founder.pull(joiner).await;
                joiner.pull(&mut source.founder).await;
            }
        }
        for replica in joiners.iter_mut().chain([&mut source.founder]) {
            archive.harvest(replica).await;
        }
        assert!(!locked(&ledger).sets.is_empty(), "no pair was decided");
        for decided in locked(&ledger).sets.values() {
            assert!(decided.merged.is_none(), "an older base was merged from");
        }
        // A newer pair, from a version all of them retain, settles on the new installation.
        retitle(&mut source.founder, 5, "resolved").await;
        source.founder.seal().await.unwrap();
        for joiner in &mut joiners {
            joiner.pull(&mut source.founder).await;
        }
        retitle(&mut source.founder, 20, "one").await;
        source.founder.seal().await.unwrap();
        retitle(&mut joiners[1], 40, "two").await;
        joiners[1].seal().await.unwrap();
        joiners[1].pull(&mut source.founder).await;
        joiners[1].seal().await.unwrap();
        source.founder.pull(&mut joiners[1]).await;
        joiners[0].pull(&mut source.founder).await;
        let shown = title(&mut source.founder).await;
        for joiner in &mut joiners {
            assert_eq!(title(joiner).await, shown);
        }
        let (one, two) = joiners.split_at_mut(1);
        let mut all = [&mut source.founder, &mut one[0], &mut two[0]];
        assert_merged_since(0, &ledger, &mut archive, &mut all).await;
    });
}

/// The time of one merge of the largest texts the bounds let through, as the hook measures it.
#[test]
fn text_merges_of_maximum_size_stay_within_the_budget() {
    let block = |words: &[String]| encoded(words);
    // A search that ends at the bound on edits: two words in random order, as many as the middle
    // of a side may hold together with the spaces between them.
    let mut rng = Rng(7);
    let middle_words = MAX_MIDDLE_TOKENS / 2 - 8;
    let mut random = |edge: &str| {
        let mut words = vec![edge.to_owned()];
        words.extend((0..middle_words).map(|_| ["a", "b"][rng.below(2)].to_owned()));
        words.push(edge.to_owned());
        block(&words)
    };
    let given_up = [random("x"), random("y"), random("z")];
    // Two searches that end right before that bound, whose edits alternate across the whole.
    let spread = |replaced: usize| {
        let words: Vec<String> = (0..middle_words)
            .map(|word| match word % EDIT_DISTANCE_WORDS {
                at if at == replaced => format!("e{word}"),
                _ => format!("{}", word % 7),
            })
            .collect();
        block(&words)
    };
    let searched = [
        spread(usize::MAX),
        spread(0),
        spread(EDIT_DISTANCE_WORDS / 2),
    ];
    // The largest text, with a few edits apart from each other.
    // An encoded text holds its words twice, of eight bytes each.
    let mut words: Vec<String> = (0..MAX_BLOCK_TEXT_BYTES / 16 - 64)
        .map(|word| format!("w{word:06}"))
        .collect();
    let last = words.len() - 1;
    let base = block(&words);
    assert!((MAX_BLOCK_TEXT_BYTES * 9 / 10..=MAX_BLOCK_TEXT_BYTES).contains(&base.len()));
    let mut edited = |at: usize| {
        let before = std::mem::replace(&mut words[at], "edited!".to_owned());
        let text = block(&words);
        words[at] = before;
        text
    };
    let large = [base.clone(), edited(8), edited(last - 8)];
    // A search without its bound on edits would stay within the whole budget on these texts.
    let search_budget = MERGE_BUDGET / 2;
    for (name, [base, one, two], merges, budget) in [
        ("given up", given_up, false, search_budget),
        ("searched", searched, true, search_budget),
        ("large", large, true, MERGE_BUDGET),
    ] {
        let started = Instant::now();
        let outcome = merge_block_text(&base, &one, &two);
        let took = started.elapsed();
        eprintln!("maximum-size merge, {name}: {} bytes, {took:?}", base.len());
        assert!(took < budget, "a {name} merge took {took:?}");
        assert_eq!(
            matches!(outcome, MergeOutcome::Merged(_)),
            merges,
            "{name}: {outcome:?}"
        );
    }
}
