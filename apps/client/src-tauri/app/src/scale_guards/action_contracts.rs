//! Action contracts: what each common user action costs on a seeded vault.
//!
//! [`ACTIONS`] names the actions. Each one is a function that makes exactly the backend calls
//! the frontend makes for it, and names the frontend file it follows. A run opens one seeded
//! vault copy through the product's pool registry, performs every action in registry order, and
//! writes one JSON report under the target directory. Nothing here fails on a cost: the actions
//! assert that they did their work, and the numbers go to the report.
//!
//! Each action runs several passes. The first one pays for anything done once and is reported on
//! its own, the second gives the reported counts, and the rest give the median time. Counting
//! installs hooks that slow SQLite down, so no pass counts and times at once.
//!
//! The actions read the clock as noon on the last seeded day. Two kinds of actions read the real
//! clock instead and are marked in the report: an occurrence edit, which the product refuses in
//! the past, and the work that takes no clock (the sync service, a Chat post, a Quick note
//! save, a project checkpoint, and vault open). They run after the others, so the real date never
//! reaches an action that reads the seeded one. The Android notification reconcile runs after
//! everything else, because it plans a year of events that no other action may see.
//!
//! `pnpm -w run action-contracts -- run <tiny | y1 | y4> [label] [action]` writes a report, of
//! one action when it is named, and
//! `pnpm -w run action-contracts -- compare [<report> <report>]` compares two.

mod app;
mod content;
mod instruments;
mod planning;
mod report;

use super::actions::{self, ChatTargets, Clock, done};
use crate::benchmark::seeded_vault::{
    DEFAULT_SEED, SEEDED_VAULT_ID, SEEDER_VERSION, SeedOptions, SeedProfile, names, seeded_database,
};
use planning::ProjectTarget;
use report::{ActionReport, Calls, PassCost, RunReport, SeedIdentity};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::async_runtime::block_on;

/// Timed passes behind each median.
const TIMED_PASSES: usize = 5;
/// Profile of a run started by the command, `tiny`, `y1`, or `y4`.
const PROFILE_VARIABLE: &str = "GANBARU_ACTION_PROFILE";
/// Label of a run started by the command, part of its report file name.
const LABEL_VARIABLE: &str = "GANBARU_ACTION_LABEL";
/// The only action a run started by the command performs; unset for all of them.
const ONLY_VARIABLE: &str = "GANBARU_ACTION_ONLY";

/// One user action of the registry.
struct ActionSpec {
    id: &'static str,
    /// Whether the user asks for a page, a window, or one item, so the cost should not grow
    /// with the age of the vault.
    window_bounded: bool,
    /// What the reported response rows are.
    rows_are: &'static str,
    /// Table a counted statement must mention, proof that the action did its work. Empty for an
    /// action that may run no statement.
    touches: &'static str,
    /// Whether the action reads the real clock.
    wall_clock: bool,
}

const fn bounded(id: &'static str, rows_are: &'static str, touches: &'static str) -> ActionSpec {
    ActionSpec {
        id,
        window_bounded: true,
        rows_are,
        touches,
        wall_clock: false,
    }
}

const fn whole(id: &'static str, rows_are: &'static str, touches: &'static str) -> ActionSpec {
    ActionSpec {
        id,
        window_bounded: false,
        rows_are,
        touches,
        wall_clock: false,
    }
}

const fn on_wall_clock(spec: ActionSpec) -> ActionSpec {
    ActionSpec {
        wall_clock: true,
        ..spec
    }
}

/// Every action, in the order a run performs them: reads before the writes that change what
/// they see, then the real clock, and last the reconcile that plans its own events.
const ACTIONS: &[ActionSpec] = &[
    bounded("calendar-week-render", "occurrences", "calendar_events"),
    bounded("calendar-week-focus", "occurrences", "calendar_events"),
    bounded("calendar-day-music", "occurrences", "calendar_events"),
    bounded(
        "calendar-week-notifications",
        "occurrences",
        "calendar_events",
    ),
    bounded(
        "focus-snapshot-no-run",
        "snapshots",
        "pomodoro_execution_state",
    ),
    whole("projects-workspace-load", "workspace rows", "projects"),
    bounded("project-list-page-1", "tasks", "project_tasks"),
    bounded("project-list-page-5", "tasks", "project_tasks"),
    bounded("project-kanban-load", "tasks", "project_tasks"),
    bounded("project-gantt-load", "tasks", "project_tasks"),
    bounded("task-detail-open", "tasks", "project_tasks"),
    whole("notes-workspace-shell", "shell rows", "notes_pages"),
    bounded("notes-page-open-5000-blocks", "blocks", "notes_blocks"),
    whole("chat-channel-list", "channels", "chat_channels"),
    bounded(
        "chat-channel-page-50",
        "messages",
        "chat_conversation_items",
    ),
    bounded("chat-reply-thread", "replies", "chat_conversation_items"),
    bounded("agent-timeline-page", "timeline items", "chat_"),
    whole("personal-notices", "notices", "chat_"),
    bounded("quick-notes-page-1", "notes", "quick_notes"),
    bounded("quick-notes-page-10", "notes", "quick_notes"),
    whole("search-tab-open", "Notes places", "notes_pages"),
    whole("desktop-boot", "occurrences", "calendar_events"),
    bounded("task-done-toggle", "tasks", "project_tasks"),
    bounded("task-move", "tasks", "project_tasks"),
    bounded("task-done-toggle-16000-completed", "tasks", "project_tasks"),
    bounded("notes-block-save", "blocks", "notes_blocks"),
    bounded("notes-search-after-edit", "results", "notes_search"),
    whole("sync-status", "none", "sync_"),
    on_wall_clock(bounded(
        "calendar-occurrence-edit",
        "occurrences",
        "calendar_events",
    )),
    // A launch reads asset references only for managed files older than the collection grace, so
    // a vault without such files reads no sync table.
    on_wall_clock(whole("sync-launch-pass", "none", "")),
    on_wall_clock(whole("sync-idle-pass", "none", "")),
    on_wall_clock(bounded(
        "chat-message-post",
        "messages",
        "chat_conversation_items",
    )),
    on_wall_clock(bounded("quick-note-save", "notes", "quick_notes")),
    on_wall_clock(bounded(
        "project-checkpoint",
        "versions",
        "notes_project_history_versions",
    )),
    on_wall_clock(whole("vault-open", "none", "")),
    bounded(
        "android-notification-reconcile",
        "occurrences",
        "calendar_events",
    ),
];

/// Performs one pass of the action `id` and returns its response rows.
///
/// The futures are boxed because their sum does not fit a test thread's stack.
async fn perform(id: &str, run: &mut Run) -> u64 {
    match id {
        "calendar-week-render" => Box::pin(planning::week_render(run)).await,
        "calendar-week-focus" => Box::pin(planning::week_focus(run)).await,
        "calendar-day-music" => Box::pin(planning::day_music(run)).await,
        "calendar-week-notifications" => Box::pin(planning::week_notifications(run)).await,
        "focus-snapshot-no-run" => Box::pin(planning::focus_snapshot(run)).await,
        "projects-workspace-load" => Box::pin(planning::projects_workspace(run)).await,
        "project-list-page-1" => Box::pin(planning::list_first_page(run)).await,
        "project-list-page-5" => Box::pin(planning::list_deep_page(run)).await,
        "project-kanban-load" => Box::pin(planning::kanban(run)).await,
        "project-gantt-load" => Box::pin(planning::gantt(run)).await,
        "task-detail-open" => Box::pin(planning::task_detail(run)).await,
        "notes-workspace-shell" => Box::pin(content::notes_shell(run)).await,
        "notes-page-open-5000-blocks" => Box::pin(content::page_open(run)).await,
        "chat-channel-list" => Box::pin(content::channel_list(run)).await,
        "chat-channel-page-50" => Box::pin(content::channel_page(run)).await,
        "chat-reply-thread" => Box::pin(content::reply_thread(run)).await,
        "agent-timeline-page" => Box::pin(content::agent_timeline(run)).await,
        "personal-notices" => Box::pin(content::personal_notices(run)).await,
        "quick-notes-page-1" => Box::pin(content::quick_notes_first_page(run)).await,
        "quick-notes-page-10" => Box::pin(content::quick_notes_deep_page(run)).await,
        "search-tab-open" => Box::pin(content::search_tab_open(run)).await,
        "desktop-boot" => Box::pin(app::desktop_boot(run)).await,
        "task-done-toggle" => Box::pin(planning::task_done(run)).await,
        "task-move" => Box::pin(planning::task_move(run)).await,
        "task-done-toggle-16000-completed" => {
            Box::pin(planning::task_done_among_completed(run)).await
        }
        "notes-block-save" => Box::pin(content::block_save(run)).await,
        "notes-search-after-edit" => Box::pin(content::search_after_edit(run)).await,
        "sync-status" => Box::pin(app::sync_status(run)).await,
        "calendar-occurrence-edit" => Box::pin(planning::occurrence_edit(run)).await,
        "sync-launch-pass" => Box::pin(app::sync_launch_pass(run)).await,
        "sync-idle-pass" => Box::pin(app::sync_idle_pass(run)).await,
        "chat-message-post" => Box::pin(content::message_post(run)).await,
        "quick-note-save" => Box::pin(content::quick_note_save(run)).await,
        "project-checkpoint" => Box::pin(content::project_checkpoint(run)).await,
        "vault-open" => Box::pin(app::vault_open(run)).await,
        "android-notification-reconcile" => Box::pin(planning::android_reconcile(run)).await,
        other => panic!("{other} has no action function"),
    }
}

/// The open vault and everything the actions know about it.
struct Run {
    pool: SqlitePool,
    /// The database file the registry opened.
    database: PathBuf,
    config_dir: PathBuf,
    clock: Clock,
    /// Whether the profile holds the full large project, page, and channel.
    full: bool,
    zone: String,
    chat: ChatTargets,
    large_project: Arc<ProjectTarget>,
    completed_project: Arc<ProjectTarget>,
    /// Pass of the current action, counted from zero.
    pass: usize,
    calls: Calls,
    /// Facts of the current action.
    facts: BTreeMap<&'static str, u64>,
    /// Operation ids handed out, so every write is a new command.
    operations: u64,
    edit_series_start: Option<chrono::NaiveDate>,
    service: Option<app::SyncPasses>,
}

impl Run {
    /// The last week the seeded single events fill, as the Calendar's week view reads it.
    fn last_full_week(&self) -> (String, String) {
        actions::week_view(self.clock.anchor - chrono::Duration::weeks(1))
    }

    fn operation_id(&mut self, kind: &str) -> String {
        self.operations += 1;
        format!("action-contract-{kind}-{}", self.operations)
    }

    fn fact(&mut self, name: &'static str, value: u64) {
        self.facts.insert(name, value);
    }

    /// Records a size and, on the full profiles, requires it.
    fn expect_full(&mut self, name: &'static str, value: u64, expected: u64) {
        self.fact(name, value);
        assert!(
            !self.full || value == expected,
            "{name} is {value}, not the {expected} the action is named for"
        );
    }

    /// Runs every pass of one action.
    async fn measure(&mut self, spec: &ActionSpec) -> ActionReport {
        self.facts.clear();
        self.pass = 0;
        let (first_cost, _) = self.counted_pass(spec).await;
        self.pass = 1;
        let (cost, calls) = self.counted_pass(spec).await;
        assert!(
            spec.touches.is_empty()
                || calls
                    .iter()
                    .flat_map(|call| &call.statements)
                    .any(|sql| sql.contains(spec.touches)),
            "{} ran no statement on {}",
            spec.id,
            spec.touches
        );
        let mut samples_ms = Vec::with_capacity(TIMED_PASSES);
        for pass in 0..TIMED_PASSES {
            self.pass = pass + 2;
            self.calls = Calls::Timed(Duration::ZERO);
            perform(spec.id, self).await;
            let Calls::Timed(elapsed) = self.calls else {
                unreachable!("an action does not change how its calls are measured");
            };
            samples_ms.push(elapsed.as_secs_f64() * 1_000.0);
        }
        ActionReport {
            id: spec.id,
            window_bounded: spec.window_bounded,
            rows_are: spec.rows_are,
            wall_clock: spec.wall_clock,
            cost,
            first_cost,
            median_ms: report::median(&samples_ms),
            samples_ms,
            facts: std::mem::take(&mut self.facts),
            calls,
        }
    }

    async fn counted_pass(&mut self, spec: &ActionSpec) -> (PassCost, Vec<report::CallCost>) {
        self.calls = Calls::Counted(Vec::new());
        let rows = perform(spec.id, self).await;
        let calls = match &mut self.calls {
            Calls::Counted(calls) => std::mem::take(calls),
            Calls::Timed(_) => unreachable!("an action does not change how its calls are measured"),
        };
        (PassCost::of(&calls, rows), calls)
    }
}

/// Performs `actions` in order on a private copy of the seeded vault of `profile`.
async fn run_actions(profile: SeedProfile, actions: &[ActionSpec]) -> RunReport {
    let options = SeedOptions::standalone(profile);
    let seeded = done("seed the vault", seeded_database(options).await);
    let root = seeded
        .path
        .parent()
        .expect("the database has a folder")
        .to_path_buf();
    let config_dir = root.join("action-contracts-config");
    done("config folder", std::fs::create_dir_all(&config_dir));
    let database = done(
        "activate the vault",
        crate::vault::activate_test_vault(
            &config_dir,
            &root,
            SEEDED_VAULT_ID,
            names::SEEDED_DEVICE_ID,
        ),
    );
    let registry = crate::db::vault_pools();
    let pool = done("open the vault", registry.connect_path(&database).await);
    done(
        "convert sync keys",
        crate::db::convert_sync_keys(&pool, &database).await,
    );
    let clock = Clock::at(options);
    let mut connection = done("acquire", pool.acquire().await);
    done(
        "initialize the sync space",
        ganbaru_sync::Engine::vault()
            .init_space(
                &mut connection,
                SEEDED_VAULT_ID,
                u64::try_from(clock.now_ms).expect("the anchor is after the epoch"),
            )
            .await,
    );
    drop(connection);

    let mut run = Run {
        zone: actions::calendar_zone(&pool).await,
        chat: actions::chat_targets(&pool).await,
        large_project: Arc::new(ProjectTarget::load(&pool, names::LARGE_PROJECT_ID).await),
        completed_project: Arc::new(ProjectTarget::load(&pool, names::COMPLETED_PROJECT_ID).await),
        pool,
        database,
        config_dir,
        clock,
        full: profile != SeedProfile::Tiny,
        pass: 0,
        calls: Calls::Timed(Duration::ZERO),
        facts: BTreeMap::new(),
        operations: 0,
        edit_series_start: None,
        service: None,
    };
    let mut reports = Vec::with_capacity(actions.len());
    for spec in actions {
        let report = run.measure(spec).await;
        println!(
            "{:34} {:>6} statements {:>8} rows {:>3} writes {:>12} steps {:>12} bytes read {:>10} bytes {:>6} {} {:>10.2} ms",
            report.id,
            report.cost.counts.statements,
            report.cost.counts.rows_fetched,
            report.cost.counts.write_transactions,
            report.cost.counts.vm_steps,
            report.cost.counts.database_bytes_read,
            report.cost.response_bytes,
            report.cost.response_rows,
            report.rows_are,
            report.median_ms,
        );
        for (name, value) in &report.facts {
            println!("    {name} {value}");
        }
        reports.push(report);
    }
    let database = run.database.clone();
    drop(run);
    done("close the vault", registry.close_path(&database).await);
    RunReport::new(
        profile.name(),
        TIMED_PASSES,
        SeedIdentity {
            version: SEEDER_VERSION,
            seed: format!("{DEFAULT_SEED:x}"),
            anchor: options.anchor.to_string(),
            tables: seeded.report.tables.clone(),
        },
        reports,
    )
}

#[test]
fn every_action_reports_on_the_tiny_vault() {
    let report = block_on(run_actions(SeedProfile::Tiny, ACTIONS));
    let reported: BTreeSet<&str> = report.actions.iter().map(|action| action.id).collect();
    let registered: BTreeSet<&str> = ACTIONS.iter().map(|action| action.id).collect();
    assert_eq!(
        registered.len(),
        ACTIONS.len(),
        "an action is registered twice"
    );
    assert_eq!(reported, registered);
    let channel_page = report
        .actions
        .iter()
        .find(|action| action.id == "chat-channel-page-50")
        .expect("the channel page is registered");
    assert!(
        channel_page.cost.counts.rows_fetched >= channel_page.cost.response_rows,
        "a recording on the product's pool counts the rows behind the response"
    );
    #[cfg(target_os = "linux")]
    assert!(
        channel_page.cost.counts.database_bytes_read > 0,
        "a read that starts from an empty page cache reads the database file"
    );
}

#[test]
#[ignore = "reads a full seeded vault for minutes; run it through pnpm -w run action-contracts"]
fn write_action_contract_report_from_the_environment() {
    let variable =
        |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set"));
    let profile = done("profile", SeedProfile::parse(&variable(PROFILE_VARIABLE)));
    let label = variable(LABEL_VARIABLE);
    let actions = std::env::var(ONLY_VARIABLE).map_or(ACTIONS, |only| {
        let index = ACTIONS
            .iter()
            .position(|action| action.id == only)
            .unwrap_or_else(|| panic!("{only} is not a registered action"));
        &ACTIONS[index..=index]
    });
    let report = block_on(run_actions(profile, actions));
    println!("wrote {}", report.write(&label).display());
}
