//! Idle ledger: what the background owners cost in one hour without input or changes.
//!
//! Each owner that runs on a timer is driven through one simulated hour: the Focus owner with
//! its activity probes, the distraction owner, the Music session owner, the sync service,
//! contact request polling, the collaboration mailbox pass, and the automatic backup scheduler.
//! The job timers (`ganbaru-host/src/job_timers.rs`) sleep until due work and never poll, so a vault
//! without due work gives them no row. The Notes history timer still has its maintenance pass.
//! The ledger owns the clock. It wakes the owners in time order at the intervals their own
//! modules export, runs the vault work of that wake for real, and counts it. Nothing sleeps.
//!
//! # What is counted
//!
//! - Wakes: how often the owner ran. The Focus owner also wakes every second of a running run to
//!   refresh its presentation, which touches neither the vault nor a process and is left out.
//!   The Music owner ticks every 250 ms without touching the vault, which is left out too; its
//!   wakes are its Calendar soundtrack checks. Seeded vaults have no Calendar soundtrack, so the
//!   check it runs as it starts settles it, and only an open Focus run keeps it on its short
//!   interval.
//!   The sync service's wakes are its passes: the check that ends a commit's debounce counts its
//!   statements but no wake.
//! - SQL: statements SQLite ran, without the `BEGIN` and `COMMIT` around them.
//! - Writes: write transactions, as the commit hook of the vault connection sees them. One that
//!   changed no row counts, because it holds the write lock and wakes the sync service.
//! - Processes: one `gdbus` call per activity probe, from the probe's code. The ledger runs no
//!   process, so a desktop without the idle monitor, where `xprintidle` follows, costs twice that.
//! - Round trips: requests the hub answered, plus one request per long poll between two passes.
//! - Events: emissions to windows, one per changed sync status or Focus revision.
//!
//! # Vaults
//!
//! The standalone vault is the seeded one, on `tiny` in the normal gate and on `y1` in an ignored
//! test. Both give the same counts, and none of this work may grow with the vault. The
//! paired vault is a small phone vault enrolled with a served coordinator, because its passes
//! need the device keys of a real pairing. It follows the coordinator, has no shared space, and
//! has nothing to send. The normal gate runs its first minutes, and ignored tests the whole hours.
//!
//! # What is not counted
//!
//! Owners take the app handle for their keyring, device files, and delivery, so those parts are
//! left out: the limit state file the distraction owner writes on every wake, the device folder
//! reads, and the person key. Sync passes read the wall clock, which the ledger does not move, so
//! upkeep they run by the hour (compaction, asset collection) shows only when it was already due.
//!
//! The expected tables hold today's costs. A step that removes a cost lowers its number here in
//! the same change.

use crate::benchmark::seeded_vault::{
    SEEDED_VAULT_ID, SeedOptions, SeedProfile, names, rng, seeded_database,
};
use chrono::{DateTime, Utc};
use ganbaru_calendar::reads::focus_context;
use ganbaru_calendar::recurrence::canonical::Window;
use ganbaru_db::test_support::sql_trace::SqlTrace;
use ganbaru_distractions_services::{runtime as distraction_runtime, spool};
use ganbaru_focus_services::{self as focus_runtime, apply_observation_in_transaction};
use ganbaru_host::SYNC_DOMAINS;
use ganbaru_music_services::session::runtime as music_runtime;
use ganbaru_peers::collaboration;
use ganbaru_peers::contacts::requests;
use ganbaru_peers::sync::hub::WAIT_TIMEOUT;
use ganbaru_peers::test_support::{LedgerService, PairedVault};
use ganbaru_people as people;
use ganbaru_people::store::RequestDirection;
use ganbaru_pomodoro::{
    FocusActivityObservation, FocusCommand, FocusExecutionContext, FocusExecutionSnapshot,
    FocusIntent, FocusObservation, FocusPlatform, focus_execute_command_tx,
};
use ganbaru_sync_replica::service::test_support::{COMMIT_DEBOUNCE, FALLBACK_INTERVAL, PassEnd};
use ganbaru_vault_backup::automatic_backup;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::async_runtime::block_on;

const HOUR_MS: i64 = 60 * 60 * 1000;
const MINUTE_MS: i64 = 60 * 1000;
/// The stretch of a paired hour the normal gate runs, in which every periodic owner wakes.
const GATE_SPAN_MS: i64 = 5 * MINUTE_MS;
/// Passes that settle a new service run before the hour starts. The last one commits nothing.
const MAX_SETTLING_PASSES: usize = 8;
/// Event that commits the open Focus run for longer than the hour.
const FOCUS_EVENT_ID: &str = "idle-ledger-focus";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Focus,
    IdleProbes,
    Distraction,
    Music,
    Sync,
    Contacts,
    Collaboration,
    Backup,
}

const OWNERS: [(Owner, &str); 8] = [
    (Owner::Focus, "Focus"),
    (Owner::IdleProbes, "Idle probes"),
    (Owner::Distraction, "Distraction"),
    (Owner::Music, "Music session"),
    (Owner::Sync, "Sync service"),
    (Owner::Contacts, "Contact requests"),
    (Owner::Collaboration, "Collaboration mailbox"),
    (Owner::Backup, "Automatic backup"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cost {
    wakes: usize,
    sql: usize,
    writes: usize,
    processes: usize,
    round_trips: usize,
    events: usize,
}

const fn cost(
    wakes: usize,
    sql: usize,
    writes: usize,
    processes: usize,
    round_trips: usize,
    events: usize,
) -> Cost {
    Cost {
        wakes,
        sql,
        writes,
        processes,
        round_trips,
        events,
    }
}

/// Costs of one hour in the order of [`OWNERS`].
type Ledger = [Cost; OWNERS.len()];

fn print_ledger(title: &str, ledger: &Ledger) {
    let row = |name: &str, cells: [String; 6]| {
        println!(
            "{name:<22} {:>6} {:>7} {:>7} {:>10} {:>12} {:>7}",
            cells[0], cells[1], cells[2], cells[3], cells[4], cells[5]
        );
    };
    let cells = |cost: &Cost| {
        [
            cost.wakes,
            cost.sql,
            cost.writes,
            cost.processes,
            cost.round_trips,
            cost.events,
        ]
        .map(|count| count.to_string())
    };
    println!("\n{title}");
    row(
        "owner",
        [
            "wakes",
            "SQL",
            "writes",
            "processes",
            "round trips",
            "events",
        ]
        .map(str::to_string),
    );
    let mut total = Cost::default();
    for ((_, name), cost) in OWNERS.iter().zip(ledger) {
        row(name, cells(cost));
        total.wakes += cost.wakes;
        total.sql += cost.sql;
        total.writes += cost.writes;
        total.processes += cost.processes;
        total.round_trips += cost.round_trips;
        total.events += cost.events;
    }
    row("total", cells(&total));
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).expect("interval fits")
}

fn at(now_ms: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(now_ms).expect("ledger instant")
}

/// Runs owner work on the one vault connection and books what it cost.
struct Meter {
    pool: SqlitePool,
    commits: Arc<AtomicU64>,
    ledger: Ledger,
}

impl Meter {
    /// Counts the commits of `pool`, whose single connection keeps the hook.
    async fn new(pool: SqlitePool) -> Self {
        assert_eq!(pool.options().get_max_connections(), 1);
        let commits = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&commits);
        pool.acquire()
            .await
            .expect("acquire vault connection")
            .lock_handle()
            .await
            .expect("lock vault connection")
            .set_commit_hook(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                true
            });
        Self {
            pool,
            commits,
            ledger: Ledger::default(),
        }
    }

    fn cost(&mut self, owner: Owner) -> &mut Cost {
        let index = OWNERS
            .iter()
            .position(|(listed, _)| *listed == owner)
            .expect("listed owner");
        &mut self.ledger[index]
    }

    /// Runs `work`, books its statements and write transactions on `owner`, and returns how many
    /// write transactions it committed.
    async fn run<T>(&mut self, owner: Owner, work: impl Future<Output = T>) -> (T, usize) {
        let before = self.commits.load(Ordering::SeqCst);
        let trace = SqlTrace::start(&self.pool).await;
        let output = work.await;
        let sql = trace.finish().await.statements.len();
        let writes = usize::try_from(self.commits.load(Ordering::SeqCst) - before)
            .expect("commit count fits");
        let cost = self.cost(owner);
        cost.sql += sql;
        cost.writes += writes;
        (output, writes)
    }
}

/// The timers of the native Focus owner and the projection they follow.
struct FocusOwner {
    device_id: String,
    snapshot: FocusExecutionSnapshot,
    next_boundary_ms: Option<i64>,
    calendar_commitment: bool,
    next_heartbeat_ms: i64,
    /// The device-local date of the last heartbeat, which the attach observes.
    heartbeat_date: chrono::NaiveDate,
    next_activity_ms: i64,
    ticked_ms: i64,
}

fn local_date(now: i64) -> chrono::NaiveDate {
    let zone = ganbaru_civil_time::system_zone().expect("device zone");
    ganbaru_civil_time::instant_to_local(now, &zone)
        .expect("local day")
        .date()
}

impl FocusOwner {
    /// Attaches to the vault at `now` as a start does: the owner recovers, then observes a
    /// heartbeat. The hour starts after both.
    async fn attach(pool: &SqlitePool, device_id: &str, now: i64) -> Self {
        let mut snapshot = None;
        let mut boundary = None;
        let mut commitment = false;
        for observation in [FocusObservation::Recover, FocusObservation::Heartbeat] {
            let observed = observe(pool, device_id, &observation, now).await;
            snapshot = Some(observed.snapshot);
            boundary = observed.next_boundary_ms;
            commitment = observed.calendar_commitment;
        }
        Self {
            device_id: device_id.to_string(),
            snapshot: snapshot.expect("observed snapshot"),
            next_boundary_ms: boundary,
            calendar_commitment: commitment,
            next_heartbeat_ms: now + focus_runtime::HEARTBEAT_INTERVAL_MS,
            heartbeat_date: local_date(now),
            next_activity_ms: now + focus_runtime::ACTIVITY_RETRY_INTERVAL_MS,
            ticked_ms: now,
        }
    }

    /// Starts a run at `now` and takes the state a heartbeat reads after it. Attaching recovers,
    /// which ends an open run as a restart of the app does, so a run starts after it.
    async fn start_run(&mut self, pool: &SqlitePool, now: i64) {
        start_focus_run(pool, &self.device_id, now).await;
        let observed = observe(pool, &self.device_id, &FocusObservation::Heartbeat, now).await;
        self.snapshot = observed.snapshot;
        self.next_boundary_ms = observed.next_boundary_ms;
        self.calendar_commitment = observed.calendar_commitment;
    }

    fn running(&self) -> bool {
        self.snapshot
            .run
            .as_ref()
            .is_some_and(|run| run.ended_at_ms.is_none())
    }

    fn deadline(&self) -> i64 {
        let planned_end = self
            .snapshot
            .run
            .as_ref()
            .filter(|run| run.ended_at_ms.is_none())
            .map_or(i64::MAX, |run| run.planned_end_ms);
        planned_end.min(self.snapshot.phase_deadline_ms.unwrap_or(i64::MAX))
    }

    fn next_wake(&self) -> i64 {
        self.next_boundary_ms
            .unwrap_or(i64::MAX)
            .min(self.deadline())
            .min(self.next_heartbeat_ms)
            .min(self.next_activity_ms)
            .max(self.ticked_ms + 1)
    }

    /// One owner tick in the order the native owner takes its steps. Returns the write
    /// transactions it committed.
    async fn tick(&mut self, meter: &mut Meter, now: i64) -> usize {
        self.ticked_ms = now;
        meter.cost(Owner::Focus).wakes += 1;
        let mut writes = 0;
        let today = local_date(now);
        let mut heartbeat_due = now >= self.next_heartbeat_ms;
        if heartbeat_due
            && !focus_runtime::heartbeat_needs_write(
                Some(&self.snapshot),
                Some(self.heartbeat_date),
                today,
            )
        {
            heartbeat_due = false;
            self.next_heartbeat_ms = now + focus_runtime::HEARTBEAT_INTERVAL_MS;
        }
        if heartbeat_due {
            self.heartbeat_date = today;
        }
        if self
            .next_boundary_ms
            .is_some_and(|boundary| now >= boundary)
        {
            let observation = if heartbeat_due {
                self.next_heartbeat_ms = now + focus_runtime::HEARTBEAT_INTERVAL_MS;
                heartbeat_due = false;
                FocusObservation::Heartbeat
            } else {
                FocusObservation::CalendarChanged
            };
            writes += self.observe(meter, &observation, now).await;
        }
        if now >= self.deadline() {
            writes += self.observe(meter, &FocusObservation::Deadline, now).await;
        }
        if heartbeat_due {
            writes += self.observe(meter, &FocusObservation::Heartbeat, now).await;
            self.next_heartbeat_ms = now + focus_runtime::HEARTBEAT_INTERVAL_MS;
        }
        if now >= self.next_activity_ms {
            self.next_activity_ms = now + focus_runtime::ACTIVITY_RETRY_INTERVAL_MS;
            let active = self.running();
            if active || self.calendar_commitment {
                let probes = meter.cost(Owner::IdleProbes);
                probes.wakes += 1;
                probes.processes += 1;
                let activity = FocusActivityObservation {
                    observed_at_ms: now,
                    idle_ms: Some(0),
                    webcam_in_use: false,
                };
                let observation = if active {
                    FocusObservation::Activity(activity)
                } else {
                    FocusObservation::AutomaticAdmission(activity)
                };
                writes += self.observe(meter, &observation, now).await;
            }
        }
        writes
    }

    async fn observe(
        &mut self,
        meter: &mut Meter,
        observation: &FocusObservation,
        now: i64,
    ) -> usize {
        let pool = meter.pool.clone();
        let (observed, writes) = meter
            .run(
                Owner::Focus,
                observe(&pool, &self.device_id, observation, now),
            )
            .await;
        if observed.snapshot.revision != self.snapshot.revision {
            meter.cost(Owner::Focus).events += 1;
        }
        self.snapshot = observed.snapshot;
        self.next_boundary_ms = observed.next_boundary_ms;
        self.calendar_commitment = observed.calendar_commitment;
        writes
    }
}

/// One Focus observation in its own write transaction, as the native owner commits it.
async fn observe(
    pool: &SqlitePool,
    device_id: &str,
    observation: &FocusObservation,
    now: i64,
) -> focus_runtime::ObservedInTransaction {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .expect("begin Focus observation");
    let observed = apply_observation_in_transaction(
        &mut tx,
        observation,
        now,
        device_id.to_string(),
        true,
        Vec::new(),
        None,
    )
    .await
    .expect("apply Focus observation");
    tx.commit().await.expect("commit Focus observation");
    observed
}

/// Starts a scheduled Focus run that stays open through the hour after `now`.
async fn start_focus_run(pool: &SqlitePool, device_id: &str, now: i64) {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .expect("begin Focus start");
    sqlx::query(
        "INSERT INTO calendar_events (id, title, start_time, end_time) VALUES (?, 'Focus', ?, ?)",
    )
    .bind(FOCUS_EVENT_ID)
    .bind(rng::instant(at(now - MINUTE_MS)))
    .bind(rng::instant(at(now + HOUR_MS + 30 * MINUTE_MS)))
    .execute(&mut *tx)
    .await
    .expect("insert Focus event");
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_configs
            (event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
         VALUES (?, 'count', 'preset', 'balanced', 3)",
    )
    .bind(FOCUS_EVENT_ID)
    .execute(&mut *tx)
    .await
    .expect("insert Focus config");
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_config_count_rhythms
            (event_id, focus_duration_minutes, short_break_minutes, long_break_minutes,
             long_break_after_focus_count)
         VALUES (?, 25, 5, 15, 4)",
    )
    .bind(FOCUS_EVENT_ID)
    .execute(&mut *tx)
    .await
    .expect("insert Focus rhythm");
    let calendar = focus_context::resolve(&mut tx, now, None)
        .await
        .expect("resolve Focus context");
    let commitment = calendar.commitment.expect("the Focus event commits now");
    assert_eq!(commitment.event_id, FOCUS_EVENT_ID);
    let context = FocusExecutionContext {
        now_ms: now,
        platform: FocusPlatform::Desktop,
        foreground: true,
        commitment: Some(commitment),
        local_time: None,
        planned_blocks: Vec::new(),
        device_id: Some(device_id.to_string()),
        peer_runs: Vec::new(),
    };
    let command = FocusCommand {
        command_id: "idle-ledger-start".to_string(),
        expected_revision: ganbaru_pomodoro::focus_apply_observation_tx(
            &mut tx,
            &FocusObservation::Recover,
            &context,
        )
        .await
        .expect("read Focus revision")
        .revision,
        intent: FocusIntent::StartScheduled {
            occurrence_id: None,
        },
    };
    let snapshot = focus_execute_command_tx(&mut tx, &command, &context)
        .await
        .expect("start Focus run");
    assert!(snapshot.run.is_some_and(|run| run.ended_at_ms.is_none()));
    tx.commit().await.expect("commit Focus start");
}

/// What the sync service loop waits for between passes.
#[derive(Clone, Copy, Debug)]
enum SyncWait {
    /// The long poll of an online pass, or the fallback interval of an idle one. A commit
    /// debounces inside the wait, and one the check finds nothing for leaves the wait in place
    /// and ends it by `deferred`.
    Quiet {
        since: i64,
        polls: bool,
        deferred: Option<i64>,
        debounce: Option<Debounce>,
    },
    /// An exchange stopped at its byte bound, so the next pass runs at once.
    Continue { at: i64 },
}

/// A commit's debounce that ends at `at`. A later commit stays stored in the notice and starts
/// another debounce once this one is over.
#[derive(Clone, Copy, Debug)]
struct Debounce {
    at: i64,
    queued: bool,
}

struct SyncLoop {
    service: LedgerService,
    wait: SyncWait,
}

impl SyncLoop {
    fn next_wake(&self) -> i64 {
        match self.wait {
            SyncWait::Quiet {
                since,
                polls,
                deferred,
                debounce,
            } => {
                let fallback = (!polls).then(|| since + millis(FALLBACK_INTERVAL));
                [fallback, deferred, debounce.map(|debounce| debounce.at)]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(i64::MAX)
            }
            SyncWait::Continue { at } => at,
        }
    }

    /// Runs what the sync service does at `now`: the check that ends a commit's debounce, which
    /// keeps the wait when the commit gave a pass nothing to do, or else a pass. The check counts
    /// its statements but no wake, so the wakes of the service are its passes.
    async fn wake(&mut self, meter: &mut Meter, paired: Option<&PairedVault>, now: i64) {
        if let SyncWait::Quiet {
            debounce: Some(debounce),
            ..
        } = self.wait
            && debounce.at == now
        {
            let (quiet, writes) = meter.run(Owner::Sync, self.service.commit_quiet()).await;
            assert_eq!(writes, 0, "the check after a commit commits nothing");
            if quiet {
                if let SyncWait::Quiet {
                    deferred,
                    debounce: pending,
                    ..
                } = &mut self.wait
                {
                    *pending = None;
                    deferred.get_or_insert(now + millis(FALLBACK_INTERVAL));
                }
                if debounce.queued {
                    self.commit(now);
                }
                return;
            }
        }
        self.pass(meter, paired, now).await;
    }

    /// Books the long polls the hub answered or lost since the wait began.
    fn book_polls(&self, meter: &mut Meter, now: i64) {
        if let SyncWait::Quiet {
            since, polls: true, ..
        } = self.wait
        {
            let polls = (now - since).unsigned_abs().div_ceil(
                u64::try_from(WAIT_TIMEOUT.as_millis()).expect("long poll duration fits"),
            );
            meter.cost(Owner::Sync).round_trips += usize::try_from(polls).expect("polls fit");
        }
    }

    fn commit(&mut self, now: i64) {
        match &mut self.wait {
            SyncWait::Quiet {
                debounce: Some(debounce),
                ..
            } => debounce.queued = true,
            SyncWait::Quiet { debounce, .. } => {
                *debounce = Some(Debounce {
                    at: now + millis(COMMIT_DEBOUNCE),
                    queued: false,
                });
            }
            SyncWait::Continue { .. } => {}
        }
    }

    async fn pass(&mut self, meter: &mut Meter, paired: Option<&PairedVault>, now: i64) {
        self.book_polls(meter, now);
        let queued = matches!(
            self.wait,
            SyncWait::Quiet {
                debounce: Some(Debounce { queued: true, .. }),
                ..
            }
        );
        let before = paired.map_or(0, PairedVault::round_trips);
        let pool = meter.pool.clone();
        let service = &mut self.service;
        let (pass, writes) = meter
            .run(Owner::Sync, async {
                let pass = service.pass().await;
                // The app host counts deferred mailbox messages after each pass; the headless
                // host that runs these passes has no mailbox.
                collaboration::mailbox::deferred_count(&pool)
                    .await
                    .expect("count deferred mailbox messages");
                pass
            })
            .await;
        let cost = meter.cost(Owner::Sync);
        cost.wakes += 1;
        cost.round_trips += paired.map_or(0, PairedVault::round_trips) - before;
        cost.events += usize::from(pass.status_changed);
        self.wait = match pass.end {
            PassEnd::Idle => SyncWait::Quiet {
                since: now,
                polls: false,
                deferred: None,
                debounce: None,
            },
            PassEnd::Online => SyncWait::Quiet {
                since: now,
                polls: true,
                deferred: None,
                debounce: None,
            },
            PassEnd::Continue => SyncWait::Continue { at: now },
            PassEnd::Retry => panic!("the hub stays reachable through the hour"),
        };
        if queued || writes > 0 {
            self.commit(now);
        }
    }
}

/// The vault an hour runs against.
struct HourVault<'a> {
    pool: SqlitePool,
    device_id: String,
    service: LedgerService,
    /// Folder for device-local files, which stays empty.
    device_dir: &'a Path,
    paired: Option<&'a PairedVault>,
}

/// The local day the Music owner's Calendar soundtrack check reads at `now`.
fn music_window(now: i64, zone: &jiff::tz::TimeZone) -> Window {
    let date = ganbaru_civil_time::instant_to_local(now, zone)
        .expect("local day")
        .date()
        .to_string();
    Window::new(&date, &date, zone).expect("soundtrack window")
}

/// The first moment of the hour: noon of the last seeded day, when no seeded Focus block runs.
fn hour_start() -> i64 {
    SeedOptions::standalone(SeedProfile::Tiny)
        .anchor
        .and_hms_opt(12, 0, 0)
        .expect("noon")
        .and_utc()
        .timestamp_millis()
}

/// Runs `span_ms` of every owner, with an open Focus run when `focus_run` is set.
async fn idle_span(vault: HourVault<'_>, focus_run: bool, span_ms: i64) -> Ledger {
    let start = hour_start();
    let pool = vault.pool.clone();
    let mut focus = FocusOwner::attach(&pool, &vault.device_id, start).await;
    if focus_run {
        focus.start_run(&pool, start).await;
    }
    assert_eq!(focus.running(), focus_run);
    let mut meter = Meter::new(pool.clone()).await;
    let mut sync = SyncLoop {
        service: vault.service,
        wait: SyncWait::Quiet {
            since: start,
            polls: false,
            deferred: None,
            debounce: None,
        },
    };
    let mut settled = false;
    for _ in 0..MAX_SETTLING_PASSES {
        sync.pass(&mut meter, vault.paired, start).await;
        settled = matches!(sync.wait, SyncWait::Quiet { debounce: None, .. });
        if settled {
            break;
        }
    }
    assert!(settled, "the service has nothing left to send");
    meter.ledger = Ledger::default();

    let spool = vault.device_dir.join("distraction-spool.sqlite");
    let zone = ganbaru_civil_time::system_zone().expect("device zone");
    let mut next_distraction = start + millis(distraction_runtime::OBSERVATION_INTERVAL);
    let mut distraction_rules_read = false;
    // The Music owner checks the Calendar soundtrack as it starts, which reads whether the vault
    // has an assignment, and then sleeps until the wake that check scheduled.
    let boot_check =
        music_runtime::quiet_check_vault_work(&pool, &music_window(start, &zone), None, start)
            .await
            .expect("first soundtrack check");
    assert!(
        !boot_check.assignments,
        "seeded vaults have no Calendar soundtrack"
    );
    let mut next_music = boot_check.next_wall_ms;
    let mut next_contacts = start + millis(requests::INITIAL_POLL_DELAY);
    let mut next_collaboration = start + millis(collaboration::RESTING_INTERVAL);
    let mut next_backup = start + millis(automatic_backup::STARTUP_DELAY);
    let end = start + span_ms;
    loop {
        let wakes = [
            (focus.next_wake(), Owner::Focus),
            (next_distraction, Owner::Distraction),
            (next_music.unwrap_or(i64::MAX), Owner::Music),
            (next_contacts, Owner::Contacts),
            (next_collaboration, Owner::Collaboration),
            (next_backup, Owner::Backup),
            (sync.next_wake(), Owner::Sync),
        ];
        let (now, owner) = wakes
            .into_iter()
            .min_by_key(|(wake, _)| *wake)
            .expect("an owner to wake");
        if now > end {
            break;
        }
        let writes = match owner {
            Owner::Focus | Owner::IdleProbes => focus.tick(&mut meter, now).await,
            Owner::Distraction => {
                next_distraction = now + millis(distraction_runtime::OBSERVATION_INTERVAL);
                meter.cost(owner).wakes += 1;
                let device_id = &vault.device_id;
                let read_rules = !distraction_rules_read;
                distraction_rules_read = true;
                let (pending, writes) = meter
                    .run(owner, async {
                        // Rules are read once and reused until a rule change, which an idle hour
                        // does not have.
                        if read_rules {
                            ganbaru_distractions::config::store::read(&pool)
                                .await
                                .expect("read distraction rules");
                        }
                        spool::has_pending_block_events_at(&spool, SEEDED_VAULT_ID, device_id)
                            .await
                            .expect("look for block events")
                    })
                    .await;
                assert!(!pending);
                writes
            }
            Owner::Music => {
                // Only an open Focus run keeps the check on its short interval.
                assert!(
                    focus_run,
                    "a settled soundtrack check waits for an explicit wake"
                );
                meter.cost(owner).wakes += 1;
                let window = music_window(now, &zone);
                let (check, writes) = meter
                    .run(
                        owner,
                        music_runtime::quiet_check_vault_work(&pool, &window, Some(false), now),
                    )
                    .await;
                next_music = check.expect("soundtrack check").next_wall_ms;
                writes
            }
            Owner::Contacts => {
                next_contacts = now + millis(requests::POLL_INTERVAL);
                meter.cost(owner).wakes += 1;
                let follows = vault.paired.is_some();
                let ((), writes) = meter
                    .run(owner, poll_contact_requests(&pool, follows, at(now)))
                    .await;
                writes
            }
            Owner::Collaboration => {
                next_collaboration = now + millis(collaboration::RESTING_INTERVAL);
                meter.cost(owner).wakes += 1;
                let (pass, writes) = meter
                    .run(owner, collaboration::resting_pass_vault_work(&pool))
                    .await;
                pass.expect("resting mailbox pass");
                writes
            }
            Owner::Backup => {
                // Without a schedule the wake reads a device file and goes back to sleep.
                next_backup = now + millis(automatic_backup::LONGEST_WAIT);
                meter.cost(owner).wakes += 1;
                0
            }
            Owner::Sync => {
                sync.wake(&mut meter, vault.paired, now).await;
                0
            }
        };
        for _ in 0..writes {
            sync.commit(now);
        }
    }
    sync.book_polls(&mut meter, end);
    assert_eq!(
        focus.running(),
        focus_run,
        "the hour neither starts nor ends a Focus run"
    );
    meter.ledger
}

/// The vault work of one contact request poll with no request pending.
async fn poll_contact_requests(pool: &SqlitePool, follows: bool, now: DateTime<Utc>) {
    // Releasing a held person key and loading the identity each read the identity row.
    people::identity::load_identity_row(pool)
        .await
        .expect("read identity for the key release");
    requests::sweep_pending_requests(pool, follows, now)
        .await
        .expect("sweep contact requests");
    if follows {
        return;
    }
    if people::identity::load_identity_row(pool)
        .await
        .expect("read identity")
        .is_some()
    {
        let pending = people::store::pending_requests(pool, RequestDirection::Sent, now)
            .await
            .expect("read pending requests");
        assert!(pending.is_empty());
    }
}

/// Runs the hour on a copy of the standalone seeded vault of `profile`.
fn standalone_hour(profile: SeedProfile, focus_run: bool) -> Ledger {
    block_on(async {
        let options = SeedOptions::standalone(profile);
        let seeded = seeded_database(options).await.expect("seed vault");
        let root = seeded.path.parent().expect("vault folder").to_path_buf();
        let config_dir: PathBuf = root.join("idle-ledger-config");
        std::fs::create_dir_all(&config_dir).expect("create config folder");
        let database = ganbaru_vault::test_support::activate_test_vault(
            &config_dir,
            &root,
            SEEDED_VAULT_ID,
            names::SEEDED_DEVICE_ID,
        )
        .expect("activate seeded vault");
        let registry = ganbaru_host::vault_pools();
        let pool = registry
            .connect_path(&database)
            .await
            .expect("open seeded vault");
        let vault = HourVault {
            pool: pool.clone(),
            device_id: names::SEEDED_DEVICE_ID.to_string(),
            service: LedgerService::open(&config_dir, &SYNC_DOMAINS),
            device_dir: &config_dir,
            paired: None,
        };
        let ledger = idle_span(vault, focus_run, HOUR_MS).await;
        drop(pool);
        registry
            .close_path(&database)
            .await
            .expect("close seeded vault");
        ledger
    })
}

/// Runs `span_ms` on the phone of a paired vault, with the app in the foreground or not.
fn paired_span(focus_run: bool, foreground: bool, span_ms: i64) -> Ledger {
    block_on(async {
        let paired = PairedVault::open("idle-ledger-hub", &SYNC_DOMAINS).await;
        let service = paired.service();
        service.set_foreground(foreground);
        let device_dir = std::env::temp_dir().join("ganbaru-idle-ledger-absent");
        let vault = HourVault {
            pool: paired.pool().await,
            device_id: paired.device_id(),
            service,
            device_dir: &device_dir,
            paired: Some(&paired),
        };
        let ledger = idle_span(vault, focus_run, span_ms).await;
        paired.close().await;
        ledger
    })
}

// The rows follow `OWNERS`; the columns are wakes, SQL, writes, processes, round trips, events.

/// Target: no SQL, no write, and no process in the whole hour.
const STANDALONE_IDLE: Ledger = [
    cost(240, 0, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(720, 10, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(60, 60, 0, 0, 0, 0),
    cost(60, 240, 0, 0, 0, 0),
    cost(60, 660, 0, 0, 0, 0),
    cost(4, 0, 0, 0, 0, 0),
];

/// The heartbeats of an open run stay. The sync passes they wake have no device to reach, and the
/// other owners have the targets of [`STANDALONE_IDLE`].
const STANDALONE_FOCUS: Ledger = [
    cost(240, 9_434, 482, 0, 0, 2),
    cost(240, 0, 0, 240, 0, 0),
    cost(720, 10, 0, 0, 0, 0),
    cost(720, 720, 0, 0, 0, 0),
    cost(478, 478, 0, 0, 0, 0),
    cost(60, 240, 0, 0, 0, 0),
    cost(60, 660, 0, 0, 0, 0),
    cost(4, 0, 0, 0, 0, 0),
];

/// Target: the long poll and a fallback pass each minute are the only sync work, and in the
/// background there is none.
const PAIRED_IDLE: Ledger = [
    cost(240, 0, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(720, 10, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 300, 0),
    cost(60, 120, 0, 0, 0, 0),
    cost(60, 540, 0, 0, 0, 0),
    cost(4, 0, 0, 0, 0, 0),
];

/// Target: 60 sync passes or fewer.
const PAIRED_FOCUS: Ledger = [
    cost(240, 9_434, 482, 0, 0, 2),
    cost(240, 0, 0, 240, 0, 0),
    cost(720, 10, 0, 0, 0, 0),
    cost(720, 720, 0, 0, 0, 0),
    cost(49, 8_889, 6, 0, 536, 49),
    cost(60, 120, 0, 0, 0, 0),
    cost(60, 540, 0, 0, 0, 0),
    cost(4, 0, 0, 0, 0, 0),
];

/// The start of [`PAIRED_IDLE`], with its targets.
const PAIRED_IDLE_GATE: Ledger = [
    cost(20, 0, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(60, 10, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 0, 0),
    cost(0, 0, 0, 0, 25, 0),
    cost(5, 10, 0, 0, 0, 0),
    cost(5, 45, 0, 0, 0, 0),
    cost(1, 0, 0, 0, 0, 0),
];

/// The start of [`PAIRED_FOCUS`], with its targets.
const PAIRED_FOCUS_GATE: Ledger = [
    cost(20, 780, 40, 0, 0, 0),
    cost(20, 0, 0, 20, 0, 0),
    cost(60, 10, 0, 0, 0, 0),
    cost(60, 60, 0, 0, 0, 0),
    cost(3, 539, 0, 0, 40, 3),
    cost(5, 10, 0, 0, 0, 0),
    cost(5, 45, 0, 0, 0, 0),
    cost(1, 0, 0, 0, 0, 0),
];

fn check_standalone(profile: SeedProfile) {
    let idle = standalone_hour(profile, false);
    print_ledger(&format!("standalone {profile:?}, idle hour"), &idle);
    let focus = standalone_hour(profile, true);
    print_ledger(
        &format!("standalone {profile:?}, hour of an open Focus run"),
        &focus,
    );
    assert_eq!(idle, STANDALONE_IDLE);
    assert_eq!(focus, STANDALONE_FOCUS);
}

#[test]
fn an_idle_hour_costs_what_the_ledger_lists() {
    check_standalone(SeedProfile::Tiny);
}

#[test]
#[ignore = "reads the y1 vault thousands of times; run it to fill the performance scoreboard"]
fn an_idle_hour_of_a_year_old_vault_costs_what_the_ledger_lists() {
    check_standalone(SeedProfile::Y1);
}

#[test]
#[ignore = "runs hundreds of sync passes; run it to fill the performance scoreboard"]
fn an_idle_hour_of_a_paired_vault_costs_what_the_ledger_lists() {
    let idle = paired_span(false, true, HOUR_MS);
    print_ledger("paired, idle hour", &idle);
    assert_eq!(idle, PAIRED_IDLE);
}

#[test]
#[ignore = "runs hundreds of sync passes; run it to fill the performance scoreboard"]
fn a_focus_hour_of_a_paired_vault_costs_what_the_ledger_lists() {
    let focus = paired_span(true, true, HOUR_MS);
    print_ledger("paired, hour of an open Focus run", &focus);
    assert_eq!(focus, PAIRED_FOCUS);
}

#[test]
#[ignore = "runs hundreds of sync passes; run it to fill the performance scoreboard"]
fn a_background_hour_keeps_the_sync_service_running() {
    let background = paired_span(false, false, HOUR_MS);
    print_ledger("paired, idle hour in the background", &background);
    assert_eq!(background, PAIRED_IDLE);
}

#[test]
fn a_stretch_of_a_paired_hour_costs_what_the_ledger_lists() {
    let idle = paired_span(false, true, GATE_SPAN_MS);
    print_ledger("paired, first minutes of an idle hour", &idle);
    let focus = paired_span(true, true, GATE_SPAN_MS);
    print_ledger("paired, first minutes of an open Focus run", &focus);
    assert_eq!(idle, PAIRED_IDLE_GATE);
    assert_eq!(focus, PAIRED_FOCUS_GATE);
}
