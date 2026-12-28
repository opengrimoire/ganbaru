use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::{Instant, advance};

const START_MS: i64 = 1_800_000_000_000;

/// One timer over a paused Tokio clock and a wall clock that can also jump on its own.
struct Bench {
    timer: JobTimer,
    passes: Arc<AtomicUsize>,
    results: Arc<Mutex<VecDeque<PassResult>>>,
    /// A pass takes one permit before it ends.
    finish: Arc<Semaphore>,
    jump_ms: Arc<AtomicI64>,
    driver: JoinHandle<()>,
}

impl Bench {
    /// Passes report `results` in order, then that nothing is due.
    fn new(results: impl IntoIterator<Item = PassResult>) -> Self {
        let jump_ms = Arc::new(AtomicI64::new(0));
        let (began, jumped) = (Instant::now(), Arc::clone(&jump_ms));
        let timer = JobTimer::with_wall_clock(
            "Test job",
            Arc::new(move || {
                let elapsed = i64::try_from(began.elapsed().as_millis()).unwrap();
                START_MS + elapsed + jumped.load(Ordering::SeqCst)
            }),
        );
        let passes = Arc::new(AtomicUsize::new(0));
        let results = Arc::new(Mutex::new(results.into_iter().collect::<VecDeque<_>>()));
        let finish = Arc::new(Semaphore::new(Semaphore::MAX_PERMITS));
        let (counted, reported, gate) = (passes.clone(), results.clone(), finish.clone());
        let driver = tokio::spawn(timer.clone().run(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let (reported, gate) = (reported.clone(), gate.clone());
            async move {
                gate.acquire().await.unwrap().forget();
                reported.lock().unwrap().pop_front().unwrap_or(Ok(None))
            }
        }));
        Self {
            timer,
            passes,
            results,
            finish,
            jump_ms,
            driver,
        }
    }

    /// Makes passes wait until [`finish_pass`](Self::finish_pass).
    fn hold_passes(&self) {
        self.finish.forget_permits(Semaphore::MAX_PERMITS);
    }

    async fn finish_pass(&self) {
        self.finish.add_permits(1);
        settle().await;
    }

    fn passes(&self) -> usize {
        self.passes.load(Ordering::SeqCst)
    }

    async fn after(&self, ms: u64) -> usize {
        advance(Duration::from_millis(ms)).await;
        settle().await;
        self.passes()
    }
}

/// Lets the driver reach its next wait.
async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_pass_runs_at_the_start_and_at_the_due_time_it_reported() {
    let bench = Bench::new([Ok(Some(START_MS + 100)), Ok(None)]);
    settle().await;
    assert_eq!(bench.passes(), 0, "nothing runs before the start");

    bench.timer.start();
    settle().await;
    assert_eq!(bench.passes(), 1);
    assert_eq!(bench.after(99).await, 1);
    assert_eq!(bench.after(1).await, 2);
    assert_eq!(
        bench.after(86_400_000).await,
        2,
        "nothing due means no pass until a change"
    );
}

#[tokio::test(start_paused = true)]
async fn a_change_runs_a_pass_only_after_the_start() {
    let bench = Bench::new([]);
    bench.timer.wake();
    bench.timer.schedule_at(START_MS);
    settle().await;
    assert_eq!(bench.passes(), 0);

    bench.timer.start();
    settle().await;
    bench.timer.wake();
    settle().await;
    assert_eq!(bench.passes(), 2);
}

#[tokio::test(start_paused = true)]
async fn changes_during_a_pass_lead_to_one_more_and_replace_its_due_time() {
    let bench = Bench::new([Ok(Some(START_MS + 10)), Ok(Some(START_MS + 500))]);
    bench.hold_passes();
    bench.timer.start();
    settle().await;
    for _ in 0..3 {
        bench.timer.wake();
        settle().await;
    }
    assert_eq!(bench.passes(), 1, "passes never overlap");

    bench.finish_pass().await;
    assert_eq!(bench.passes(), 2);
    bench.finish_pass().await;
    assert_eq!(bench.after(499).await, 2, "the older due time is dropped");
    assert_eq!(bench.after(1).await, 3);
}

#[tokio::test(start_paused = true)]
async fn a_known_due_time_replaces_the_planned_one() {
    let bench = Bench::new([Ok(Some(START_MS + 1_000))]);
    bench.timer.start();
    settle().await;
    bench.timer.schedule_at(START_MS + 200);
    assert_eq!(bench.after(199).await, 1);
    assert_eq!(bench.after(1).await, 2);

    bench.timer.schedule_at(START_MS - 5_000);
    settle().await;
    assert_eq!(bench.passes(), 3, "a past due time runs at once");
}

#[tokio::test(start_paused = true)]
async fn a_known_due_time_during_a_pass_replaces_its_result() {
    let bench = Bench::new([Ok(Some(START_MS + 10))]);
    bench.hold_passes();
    bench.timer.start();
    settle().await;
    bench.timer.schedule_at(START_MS + 300);
    bench.finish_pass().await;
    assert_eq!(bench.after(299).await, 1);
    assert_eq!(bench.after(1).await, 2);
}

#[tokio::test(start_paused = true)]
async fn a_failed_pass_repeats_after_a_minute() {
    let bench = Bench::new([Err("the database is busy".to_string()), Ok(None)]);
    bench.timer.start();
    settle().await;
    assert_eq!(bench.after(59_999).await, 1);
    assert_eq!(bench.after(1).await, 2);
    assert_eq!(bench.after(600_000).await, 2);
}

#[tokio::test(start_paused = true)]
async fn a_change_after_a_clock_jump_catches_up_once() {
    let due_ms = START_MS + 3_600_000;
    let bench = Bench::new([Ok(Some(due_ms)), Ok(None)]);
    bench.timer.start();
    settle().await;
    // A suspended computer moves the wall clock while the timer sleeps.
    bench.jump_ms.store(7_200_000, Ordering::SeqCst);
    settle().await;
    assert_eq!(bench.passes(), 1);
    bench.timer.wake();
    settle().await;
    assert_eq!(bench.passes(), 2);
    assert_eq!(bench.after(7_200_000).await, 2);
}

#[tokio::test(start_paused = true)]
async fn a_wall_clock_set_back_keeps_the_due_time() {
    let bench = Bench::new([Ok(Some(START_MS + 1_000)), Ok(None)]);
    bench.timer.start();
    settle().await;
    bench.jump_ms.store(-500, Ordering::SeqCst);
    assert_eq!(bench.after(1_000).await, 1);
    assert_eq!(bench.after(500).await, 2);
}

#[tokio::test(start_paused = true)]
async fn a_pause_waits_for_the_pass_and_a_resume_runs_another() {
    let bench = Bench::new([Ok(Some(START_MS + 100))]);
    bench.hold_passes();
    bench.timer.start();
    settle().await;
    let timer = bench.timer.clone();
    let pausing = tokio::spawn(async move { timer.pause().await });
    settle().await;
    assert!(!pausing.is_finished(), "the pass still uses the vault");

    bench.finish_pass().await;
    assert!(pausing.is_finished());
    bench.timer.wake();
    assert_eq!(bench.after(60_000).await, 1, "a paused timer runs nothing");

    bench.timer.resume();
    settle().await;
    assert_eq!(bench.passes(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_resume_without_a_pause_or_a_start_is_harmless() {
    let bench = Bench::new([]);
    bench.timer.resume();
    settle().await;
    assert_eq!(bench.passes(), 0);
    bench.timer.start();
    settle().await;
    bench.timer.resume();
    settle().await;
    assert_eq!(bench.passes(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_background_delays_a_due_pass_until_the_app_returns() {
    let bench = Bench::new([
        Ok(Some(START_MS + 100)),
        Ok(Some(START_MS + 90_000)),
        Ok(None),
    ]);
    bench.timer.start();
    settle().await;
    bench.timer.enter_background();
    assert_eq!(bench.after(5_000).await, 1);
    bench.timer.enter_foreground();
    settle().await;
    assert_eq!(bench.passes(), 2);

    bench.timer.enter_background();
    bench.timer.enter_foreground();
    settle().await;
    assert_eq!(bench.passes(), 2, "nothing is due yet");

    // A vault transition and the background hold the timer apart from each other.
    bench.timer.enter_background();
    bench.timer.pause().await;
    bench.timer.resume();
    settle().await;
    assert_eq!(bench.passes(), 2);
    bench.timer.enter_foreground();
    settle().await;
    assert_eq!(bench.passes(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_stop_waits_for_the_pass_and_plans_nothing_after_it() {
    let bench = Bench::new([Ok(Some(START_MS + 10))]);
    bench.hold_passes();
    bench.timer.start();
    settle().await;
    let timer = bench.timer.clone();
    let stopping = tokio::spawn(async move { timer.stop().await });
    settle().await;
    assert!(!stopping.is_finished());
    bench.finish_pass().await;
    assert!(stopping.await.unwrap(), "the timer had started");
    settle().await;
    assert!(bench.driver.is_finished());

    bench.timer.start();
    bench.timer.wake();
    assert_eq!(bench.after(60_000).await, 1);
    assert!(!bench.timer.stop().await);
    assert!(bench.results.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_aborted_pass_does_not_block_a_pause() {
    let bench = Bench::new([]);
    bench.hold_passes();
    bench.timer.start();
    settle().await;
    bench.driver.abort();
    tokio::time::timeout(Duration::from_secs(1), bench.timer.pause())
        .await
        .expect("no pass runs after the abort");
}

#[test]
fn due_times_need_an_rfc_3339_text() {
    assert_eq!(
        due_time_ms("2027-01-15T08:00:00.250Z"),
        Ok(1_800_000_000_250)
    );
    assert_eq!(due_time_ms("2027-01-15T10:00:00+02:00"), Ok(START_MS));
    for malformed in ["", "soon", "2027-01-15"] {
        assert!(due_time_ms(malformed).is_err(), "{malformed:?}");
    }
}
