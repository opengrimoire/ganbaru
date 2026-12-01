//! Shared-space seal, apply, and checkpoint costs, recorded and never asserted. Ignored by
//! default because timings only mean something in the release profile:
//! `cargo test -p ganbaru-sync --lib --release -j 1 checkpoint::budgets -- --ignored --nocapture --test-threads=1`.
//!
//! The shared space runs with the scope resolver and the write rules on: the founder's tasks
//! resolve into the space of [`PROJECT`] as they seal, and every operation a replica applies
//! is checked against its author's capabilities in the space. The same Projects workload in a
//! personal space is the control. When `GANBARU_CHECKPOINT_DIR` names a directory, each
//! measured checkpoint is written there for the replica's transfer measurement.

use std::time::{Duration, Instant};

use super::*;

/// Runs of each measurement; the median is reported.
const RUNS: usize = 5;
/// Changed tasks in one seal transaction, a burst of interactive edits.
const SEAL_TASKS: u32 = 100;
/// Single-change operations in one apply transaction: a full batch.
const APPLY_OPS: u32 = crate::MAX_OPS_PER_APPLY as u32;
/// Variable naming the directory the measured checkpoints are written to.
const CHECKPOINT_DIR_VARIABLE: &str = "GANBARU_CHECKPOINT_DIR";
/// Project sizes whose checkpoints are measured, by task count.
const CHECKPOINT_SIZES: [(&str, u32); 3] = [("small", 10), ("typical", 200), ("large", 2000)];

fn report(name: &str, mut runs: Vec<Duration>) {
    runs.sort();
    println!("{name}: median {:?} of {runs:?}", runs[runs.len() / 2]);
}

/// Writes `tasks` tasks starting at `first`, each in its own domain statement.
async fn write_tasks(replica: &mut Replica, prefix: &str, first: u32, tasks: u32) {
    for position in first..first + tasks {
        replica
            .exec(&task_sql(
                &format!("{prefix}-{position}"),
                "Write",
                position,
            ))
            .await;
    }
}

/// Writes `tasks` tasks, sealing each into its own operation.
async fn seal_each_task(replica: &mut Replica, prefix: &str, first: u32, tasks: u32) {
    for position in first..first + tasks {
        replica
            .exec(&task_sql(
                &format!("{prefix}-{position}"),
                "Write",
                position,
            ))
            .await;
        assert_eq!(replica.seal().await.unwrap().sealed_ops, 1);
    }
}

/// Receives what `from` holds that `to` lacks and times one apply transaction, which must take
/// all `ops` of them.
async fn apply_one_batch(from: &mut Replica, to: &mut Replica, ops: u32) -> Duration {
    let known = to.stored_vector().await;
    let received = from.ops_since(&known).await;
    to.receive(&received).await;
    let started = Instant::now();
    let report = to.apply_once().await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(report.applied, ops as usize, "{report:?}");
    assert!(!report.more, "one apply transaction takes every operation");
    elapsed
}

/// A founder and a guest editor both inside the shared space of [`PROJECT`], joined from a
/// checkpoint and confirmed, each having sealed and applied one warm-up task of the other.
async fn shared_pair(salt: u8) -> (Replica, Replica) {
    let mut source = source(salt, 0).await;
    let bytes = source.build().await;
    let mut joiner = source.joiner(salt).await;
    let space = source.shared.ctx.space;
    let imported = import(&mut joiner, &bytes, &source, &guest_device())
        .await
        .unwrap();
    let guest_key = device_key(&source.guest, 0);
    joiner.hold(
        imported.ctx.clone(),
        Identity::new([salt ^ 0x80; 32], &guest_key, &guest_device(), None),
    );
    joiner.enter(space);
    confirm(&mut joiner, space).await;
    let Source {
        mut founder,
        shared,
        ..
    } = source;
    let Shared { ctx, anchor, .. } = shared;
    founder.hold(ctx, anchor);
    founder.enter(space);
    // Warm-up writes prepare the statements of both sides, as on a long-lived connection.
    founder
        .exec(&task_sql("task-founder-warm", "Warm", 0))
        .await;
    assert!(founder.seal().await.unwrap().invalid_rows.is_empty());
    joiner.pull(&mut founder).await;
    joiner.exec(&task_sql("task-guest-warm", "Warm", 0)).await;
    assert!(joiner.seal().await.unwrap().invalid_rows.is_empty());
    founder.pull(&mut joiner).await;
    (founder, joiner)
}

/// A personal-space author and reader holding [`PROJECT`] and one warm-up task.
async fn personal_pair(salt: u64) -> (Replica, Replica) {
    let mut author = Replica::new(0, salt).await;
    let mut reader = Replica::new(1, salt).await;
    author.exec(&project_sql()).await;
    author.seal().await.unwrap();
    author.exec(&task_sql("task-warm", "Warm", 0)).await;
    assert_eq!(author.seal().await.unwrap().sealed_ops, 1);
    reader.pull(&mut author).await;
    (author, reader)
}

/// Times one seal of [`SEAL_TASKS`] changed tasks on `author`.
async fn timed_seal(author: &mut Replica, prefix: &str) -> Duration {
    write_tasks(author, prefix, 1, SEAL_TASKS).await;
    let started = Instant::now();
    let sealed = author.seal().await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(sealed.changes, SEAL_TASKS as usize, "{sealed:?}");
    assert!(sealed.invalid_rows.is_empty() && !sealed.more, "{sealed:?}");
    elapsed
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn shared_space_seal_and_apply_are_recorded() {
    block_on(async {
        let mut shared_seal = Vec::new();
        let mut guest_seal = Vec::new();
        let mut shared_apply = Vec::new();
        let mut guest_apply = Vec::new();
        let mut personal_seal = Vec::new();
        let mut personal_apply = Vec::new();
        for run in 0..RUNS {
            let salt = 0x90 + u8::try_from(run).unwrap();
            let (mut founder, mut guest) = shared_pair(salt).await;
            shared_seal.push(timed_seal(&mut founder, "founder-burst").await);
            guest_seal.push(timed_seal(&mut guest, "guest-burst").await);
            guest.pull(&mut founder).await;
            founder.pull(&mut guest).await;
            seal_each_task(&mut founder, "founder-op", 1, APPLY_OPS).await;
            shared_apply.push(apply_one_batch(&mut founder, &mut guest, APPLY_OPS).await);
            seal_each_task(&mut guest, "guest-op", 1, APPLY_OPS).await;
            guest_apply.push(apply_one_batch(&mut guest, &mut founder, APPLY_OPS).await);

            let (mut author, mut reader) = personal_pair(u64::from(salt)).await;
            personal_seal.push(timed_seal(&mut author, "personal-burst").await);
            reader.pull(&mut author).await;
            seal_each_task(&mut author, "personal-op", 1, APPLY_OPS).await;
            personal_apply.push(apply_one_batch(&mut author, &mut reader, APPLY_OPS).await);
        }
        let seal = format!("seal of {SEAL_TASKS} changed tasks");
        let apply = format!("apply of {APPLY_OPS} single-task operations");
        report(&format!("shared space, founder {seal}"), shared_seal);
        report(&format!("shared space, guest editor {seal}"), guest_seal);
        report(&format!("personal space control, {seal}"), personal_seal);
        report(
            &format!("shared space, guest editor {apply} from the founder"),
            shared_apply,
        );
        report(
            &format!("shared space, founder {apply} from the guest editor"),
            guest_apply,
        );
        report(&format!("personal space control, {apply}"), personal_apply);
    });
}

/// A [`Source`] whose shared space holds [`PROJECT`] with `tasks` tasks, sealed over as many
/// seal transactions as it takes.
async fn sized_source(salt: u8, tasks: u32) -> Source {
    let mut founder = Replica::anchor(0, u64::from(salt)).await;
    let mut shared = Shared::found(&mut founder, PROJECT, salt).await;
    shared.root(&mut founder, PROJECT, "active").await;
    let mut sql = project_sql();
    for position in 1..=tasks {
        sql.push_str(&task_sql(&format!("task-{position}"), "Write", position));
    }
    founder.exec(&sql).await;
    loop {
        let report = founder.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        if !report.more {
            break;
        }
    }
    loop {
        let report = shared.seal(&mut founder).await;
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        if !report.more {
            break;
        }
    }
    admit_guest(founder, shared, salt).await
}

#[test]
#[ignore = "timings are meaningful only in the release profile"]
fn checkpoint_build_and_import_are_recorded() {
    block_on(async {
        let directory = std::env::var_os(CHECKPOINT_DIR_VARIABLE).map(std::path::PathBuf::from);
        for (index, (label, tasks)) in CHECKPOINT_SIZES.into_iter().enumerate() {
            let salt = 0xa0 + u8::try_from(index).unwrap();
            let mut source = sized_source(salt, tasks).await;
            let operations = source.parts().await.1.len();
            let mut builds = Vec::with_capacity(RUNS);
            let mut bytes = Vec::new();
            for _ in 0..RUNS {
                let started = Instant::now();
                bytes = source.build().await;
                builds.push(started.elapsed());
            }
            let mut imports = Vec::with_capacity(RUNS);
            for _ in 0..RUNS {
                let mut joiner = source.joiner(salt).await;
                let started = Instant::now();
                import(&mut joiner, &bytes, &source, &guest_device())
                    .await
                    .unwrap();
                imports.push(started.elapsed());
                assert_eq!(
                    joiner
                        .count(&format!(
                            "SELECT count(*) FROM project_tasks WHERE project_id = '{PROJECT}'"
                        ))
                        .await,
                    i64::from(tasks)
                );
            }
            println!(
                "checkpoint {label}: {tasks} tasks, {operations} operations, {} sealed bytes",
                bytes.len()
            );
            report(&format!("checkpoint {label} build"), builds);
            report(&format!("checkpoint {label} import"), imports);
            if let Some(directory) = &directory {
                std::fs::create_dir_all(directory).unwrap();
                std::fs::write(directory.join(format!("{label}.checkpoint")), &bytes).unwrap();
            }
        }
    });
}
