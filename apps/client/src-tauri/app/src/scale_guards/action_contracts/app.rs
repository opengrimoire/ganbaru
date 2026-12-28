//! Desktop boot, sync, and vault open.

use super::{Run, content, planning};
use crate::benchmark::seeded_vault::SEEDED_VAULT_ID;
use crate::scale_guards::actions::{done, week_view};
use crate::vault::process_managers::ProcessManagers;
use ganbaru_peers::sync::SyncRuntime;
use ganbaru_peers::sync::host::HeadlessHost;
use ganbaru_projects::workspace;
use ganbaru_sync_replica::service::test_support::ServicePasses;
use std::path::Path;

/// The backend calls of a desktop start that read the vault, in their order (`App.svelte` and
/// `lib/windows/desktop-workspace-readiness.ts`): the project workspace, the Notes shell and
/// the Chat prewarm (`stores/chat.svelte.ts`), the personal notices, the Focus owner's first tick
/// (`crates/ganbaru-focus-services/src/runtime.rs`, which recovers and then writes a heartbeat),
/// the one read-only snapshot of the Focus attachment (`lib/api/focus.ts`), and the week, which
/// loads alongside the Focus attachment.
///
/// The frontend sends some of them at once; one connection runs them in turn, so their costs
/// add up either way. Left out are the reads this contract set does not compose: the calendar
/// list, Chat settings, agents, working folders, turn recovery and participant, Quick notes
/// reminders, distraction usage, Music, restored workspace tabs, and the first passes of the
/// job timers, which start when the window shows its content.
pub(super) async fn desktop_boot(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    run.calls
        .call(
            &pool,
            "projects_load_workspace",
            workspace::load_workspace(&pool, Some(&run.large_project.id)),
        )
        .await;
    content::notes_shell(run).await;
    content::navigation_channels(run).await;
    content::project_channels(run).await;
    let channel = run.chat.channel.clone();
    content::read_channel(run, channel).await;
    content::personal_notices(run).await;
    planning::focus_recovery(run).await;
    planning::focus_first_heartbeat(run).await;
    planning::focus_snapshot_request(run).await;
    let (start, end) = week_view(run.clock.anchor);
    planning::render_window(run, &start, &end, true).await
}

/// The passes of one sync service run on the active vault. A pass has no time limit, unlike those
/// of the idle ledger, because the one after a launch takes minutes on a large vault.
pub(super) struct SyncPasses {
    host: HeadlessHost,
    runtime: SyncRuntime,
    passes: ServicePasses,
}

impl SyncPasses {
    /// A service run of the vault active in `config_dir` that has not run a pass.
    fn open(config_dir: &Path) -> Self {
        let runtime = SyncRuntime::default();
        Self {
            host: done(
                "open the sync host",
                HeadlessHost::open_with(
                    config_dir,
                    &ProcessManagers::for_tests(),
                    crate::runtime::vault_pools(),
                    &crate::runtime::sync_domains::SYNC_DOMAINS,
                    env!("GANBARU_APP_VERSION"),
                ),
            ),
            passes: ServicePasses::new(&runtime),
            runtime,
        }
    }

    /// Runs the next pass.
    async fn pass(&mut self) {
        self.passes.pass(&self.host, &self.runtime).await;
    }
}

/// The first pass of the sync service after a launch. A device in no synced space stops before
/// the exchange, as here, but still runs the daily collection of unreferenced assets.
pub(super) async fn sync_launch_pass(run: &mut Run) -> u64 {
    let service = SyncPasses::open(&run.config_dir);
    service_pass(run, service).await
}

/// A later pass of the same service run with nothing new, which the fallback timer starts. The
/// seeded vault has no synced space, so this is the whole cost of sync on a vault that never
/// added a device; the idle ledger covers the passes of a paired device.
pub(super) async fn sync_idle_pass(run: &mut Run) -> u64 {
    let service = match run.service.take() {
        Some(service) => service,
        None => {
            let mut service = SyncPasses::open(&run.config_dir);
            service.pass().await;
            service
        }
    };
    service_pass(run, service).await
}

/// Runs one pass of `service`, the product's own service loop, and keeps the service open.
async fn service_pass(run: &mut Run, mut service: SyncPasses) -> u64 {
    let pool = run.pool.clone();
    run.calls
        .native(&pool, "sync service pass", async {
            service.pass().await;
            Ok::<_, String>(())
        })
        .await;
    run.service = Some(service);
    0
}

/// The database reads that produce a sync status. `sync_status` itself answers from memory
/// (`src-tauri/app/src/sync/commands.rs`); the service pays for these reads when it refreshes
/// what the command returns.
pub(super) async fn sync_status(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let engine = ganbaru_sync::Engine::vault();
    let now_ms = u64::try_from(run.clock.now_ms).expect("the anchor is after the epoch");
    let context = {
        let mut connection = done("acquire", pool.acquire().await);
        done(
            "space context",
            ganbaru_sync::local::initialized_space_context(&mut connection, SEEDED_VAULT_ID).await,
        )
        .expect("the vault has a personal space")
    };
    run.calls
        .native(&pool, "sync status reads", async {
            let text = |error: &dyn std::fmt::Debug| format!("{error:?}");
            let mut connection = pool.acquire().await.map_err(|error| text(&error))?;
            engine
                .status(&mut connection, &context)
                .await
                .map_err(|error| text(&error))?;
            engine
                .far_ahead_writers(&mut connection, &context, now_ms)
                .await
                .map_err(|error| text(&error))?;
            engine
                .authorization(&mut connection, &context)
                .await
                .map(|_| ())
                .map_err(|error| text(&error))
        })
        .await;
    0
}

/// Opens the vault (`src-tauri/app/src/db.rs`): connects, which applies the connection
/// settings, the migrations, and `PRAGMA optimize`. The connection exists only after it opened,
/// so the open counts toward the time only.
pub(super) async fn vault_open(run: &mut Run) -> u64 {
    run.service = None;
    let registry = crate::runtime::vault_pools();
    done("close the vault", registry.close_path(&run.database).await);
    run.pool = run
        .calls
        .timed_only("vault connect", registry.connect_path(&run.database))
        .await;
    0
}
