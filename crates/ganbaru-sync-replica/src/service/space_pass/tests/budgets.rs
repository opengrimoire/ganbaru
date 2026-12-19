//! Service pass cost with many shared spaces, recorded and never asserted: a coordinator and a
//! enrolled computer in one process, with 1, 10, or 50 idle shared spaces, and with 5 spaces that
//! each change between passes. Ignored by default because timings only mean something in the
//! release profile. Run each scenario in its own process, so the memory peak of one does not
//! carry into the next:
//! `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' service::space_pass::tests::budgets::<name> -- --ignored --exact --nocapture`.

use super::*;
use std::time::{Duration, Instant};

/// Measured passes of each device; the median is reported.
const PASSES: usize = 11;
/// Passes the pair may take to settle after the spaces are shared.
const SETTLE_LIMIT: usize = 200;

/// Process memory read from `/proc/self`, in KiB, where the platform has it.
#[derive(Clone, Copy, Debug)]
struct Memory {
    resident: u64,
    peak: u64,
    proportional: Option<u64>,
}

/// The `name:` field of a `/proc` key-value file, in KiB.
fn proc_kib(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(name))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|value| value.parse().ok())
}

/// The current process memory, or `None` off Linux, where `/proc/self` does not exist.
fn memory() -> Option<Memory> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").ok();
    Some(Memory {
        resident: proc_kib(&status, "VmRSS:")?,
        peak: proc_kib(&status, "VmHWM:")?,
        proportional: rollup.as_deref().and_then(|text| proc_kib(text, "Pss:")),
    })
}

fn mib(kib: u64) -> f64 {
    kib as f64 / 1024.0
}

fn median(mut runs: Vec<Duration>) -> Duration {
    runs.sort();
    runs[runs.len() / 2]
}

/// Runs passes on both devices until two rounds in a row exchange no shared space, within
/// [`SETTLE_LIMIT`] rounds, and returns how many rounds it took.
async fn settle_many(pair: &Pair) -> usize {
    let personal = SpaceId::personal(VAULT_ID).to_hex();
    let mut quiet = 0;
    for round in 1..=SETTLE_LIMIT {
        pair.dialed.lock().expect("dial log").clear();
        pair.coordinator.pass().await;
        pair.member.pass().await;
        let shared = pair
            .dialed()
            .iter()
            .any(|dialed| matches!(dialed, Dialed::Space(space) if *space != personal));
        quiet = if shared { 0 } else { quiet + 1 };
        if quiet == 2 {
            return round;
        }
    }
    panic!(
        "the devices did not settle: spaces {:?}",
        pair.member.runtime.space_statuses()
    );
}

/// A settled pair with `spaces` shared projects, each holding one task.
async fn pair_with_spaces(spaces: u32) -> (Pair, Option<Memory>) {
    let pair = Pair::enrolled().await;
    let before = memory();
    for index in 0..spaces {
        let project = format!("project-{index}");
        pair.coordinator.add_project(&project, index).await;
        pair.coordinator
            .add_task(&project, &format!("{project}-task"), 0)
            .await;
        pair.share(&project).await;
    }
    let started = Instant::now();
    let rounds = settle_many(&pair).await;
    println!(
        "{spaces} spaces: settled in {rounds} rounds, {:?}",
        started.elapsed()
    );
    let statuses = pair.member.runtime.space_statuses();
    assert_eq!(statuses.len(), spaces as usize);
    for status in &statuses {
        assert_eq!(status.problem, None, "{status:?}");
        assert_eq!(status.in_step, Some(true), "{status:?}");
    }
    (pair, before)
}

/// A KiB reading in MiB, or `n/a` when the platform has none.
fn shown(kib: Option<u64>) -> String {
    kib.map_or_else(|| "n/a".to_string(), |kib| format!("{:.1}", mib(kib)))
}

/// Prints the median pass time of each device and the process memory, where it is available.
fn report(label: &str, coordinator: Vec<Duration>, member: Vec<Duration>, before: Option<Memory>) {
    let after = memory();
    println!(
        "{label}: coordinator pass median {:?} of {coordinator:?}; member pass median {:?} of \
         {member:?} (the member pass includes the coordinator hub answering it in process)",
        median(coordinator.clone()),
        median(member.clone()),
    );
    println!(
        "{label}: resident {} MiB ({} MiB before sharing), peak {} MiB, proportional {} MiB, \
         for both replicas in one process",
        shown(after.map(|memory| memory.resident)),
        shown(before.map(|memory| memory.resident)),
        shown(after.map(|memory| memory.peak)),
        shown(after.and_then(|memory| memory.proportional)),
    );
}

/// Times [`PASSES`] idle passes of each device with `spaces` settled shared spaces.
fn idle_passes(spaces: u32) {
    block_on(move || async move {
        let (pair, before) = pair_with_spaces(spaces).await;
        let (mut coordinator, mut member) = (Vec::new(), Vec::new());
        for _ in 0..PASSES {
            pair.dialed.lock().expect("dial log").clear();
            let started = Instant::now();
            pair.coordinator.pass().await;
            coordinator.push(started.elapsed());
            let started = Instant::now();
            pair.member.pass().await;
            member.push(started.elapsed());
            let personal = SpaceId::personal(VAULT_ID).to_hex();
            assert!(
                !pair
                    .dialed()
                    .iter()
                    .any(|dialed| matches!(dialed, Dialed::Space(space) if *space != personal)),
                "an idle pass exchanged a shared space"
            );
        }
        report(
            &format!("{spaces} idle spaces"),
            coordinator,
            member,
            before,
        );
    });
}

/// Times passes of each device with `spaces` settled shared spaces, of which the first `active`
/// gain one task on the member before every measured member pass. Each measured member pass
/// seals and exchanges those spaces; the coordinator pass after it applies them.
fn active_passes(spaces: u32, active: u32) {
    block_on(move || async move {
        let (pair, before) = pair_with_spaces(spaces).await;
        let (mut coordinator, mut member) = (Vec::new(), Vec::new());
        for round in 0..PASSES {
            for index in 0..active {
                let project = format!("project-{index}");
                let position = u32::try_from(round).expect("round") + 1;
                pair.member
                    .add_task(&project, &format!("{project}-member-{round}"), position)
                    .await;
            }
            pair.dialed.lock().expect("dial log").clear();
            let started = Instant::now();
            pair.member.pass().await;
            member.push(started.elapsed());
            let personal = SpaceId::personal(VAULT_ID).to_hex();
            let exchanged = pair
                .dialed()
                .iter()
                .filter(|dialed| matches!(dialed, Dialed::Space(space) if *space != personal))
                .count();
            assert!(exchanged >= active as usize, "{exchanged} space requests");
            let started = Instant::now();
            pair.coordinator.pass().await;
            coordinator.push(started.elapsed());
        }
        settle_many(&pair).await;
        for index in 0..active {
            let project = format!("project-{index}");
            assert_eq!(
                pair.coordinator
                    .count("project_tasks", &format!("{project}-member-0"))
                    .await,
                1
            );
        }
        report(
            &format!("{active} active of {spaces} spaces"),
            coordinator,
            member,
            before,
        );
    });
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn pass_with_one_idle_space_is_recorded() {
    idle_passes(1);
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn pass_with_ten_idle_spaces_is_recorded() {
    idle_passes(10);
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn pass_with_fifty_idle_spaces_is_recorded() {
    idle_passes(50);
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn pass_with_five_active_spaces_is_recorded() {
    active_passes(5, 5);
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn pass_with_five_active_of_fifty_spaces_is_recorded() {
    active_passes(50, 5);
}
