//! One native desktop observation owner, independent of WebView lifecycle.

mod policy;

use super::authorization::{
    configured_close_authorization, desktop_blocker_for_phase, limit_entry_process_names,
};
use super::catalog::{DesktopCatalogIndex, desktop_catalog_index};
use super::*;
use ganbaru_distractions::accounting;
use ganbaru_distractions::app_categories::excepted_desktop_names;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::AbortHandle;

pub const OBSERVATION_INTERVAL: Duration = Duration::from_secs(5);
const MAX_ACTION_AGE: Duration = Duration::from_secs(5);
const FREEZE_TIMEOUT: Duration = Duration::from_secs(5);
const LIMIT_CLOSE_INTERVAL: Duration = Duration::from_secs(60);
const MAX_CLOSES_PER_OBSERVATION: usize = 8;
const MAX_PENDING_INTERVALS: usize = 4_000;
const MAX_CLOSE_KEYS: usize = 4_096;
const MAX_NOTIFICATION_TIMES: usize = 5;

/// Observation lifecycle of the owner. `Active` and `Frozen` alternate across vault replacements;
/// `Stopped` precedes process exit and is terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameState {
    Active,
    Frozen,
    Stopped,
}

impl FrameState {
    /// The state after a requested move; nothing leaves `Stopped`.
    fn after(self, requested: FrameState) -> FrameState {
        match self {
            Self::Stopped => Self::Stopped,
            Self::Active | Self::Frozen => requested,
        }
    }
}

struct Frame {
    generation: u64,
    state: FrameState,
}

impl Frame {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            state: FrameState::Active,
        }
    }
}

struct Control {
    frame: Mutex<Frame>,
    /// Lock-free mirror of the frame generation, written only by [`Control::advance`].
    generation: AtomicU64,
    wake: Notify,
}

impl Control {
    fn new(generation: u64) -> Self {
        Self {
            frame: Mutex::new(Frame::new(generation)),
            generation: AtomicU64::new(generation),
            wake: Notify::new(),
        }
    }

    fn current(&self, generation: u64) -> Result<std::sync::MutexGuard<'_, Frame>, String> {
        let frame = self
            .frame
            .lock()
            .map_err(|_| "Distractions runtime control is unavailable")?;
        if frame.state != FrameState::Active || frame.generation != generation {
            return Err("Distractions observation was invalidated".into());
        }
        Ok(frame)
    }

    /// Moves the locked frame toward `requested`, revokes every earlier generation, and
    /// publishes the new generation to the mirror. Returns the new generation.
    fn advance(&self, frame: &mut Frame, requested: FrameState) -> u64 {
        frame.state = frame.state.after(requested);
        frame.generation = frame.generation.wrapping_add(1);
        self.generation.store(frame.generation, Ordering::Release);
        frame.generation
    }
}

struct Freeze {
    generation: u64,
    reply: oneshot::Sender<Result<(), String>>,
}

/// What the owner shares with its callers.
pub(super) struct RuntimeState {
    control: Arc<Control>,
    sender: mpsc::Sender<Freeze>,
    foreground: Arc<Mutex<(Instant, DistractionsForegroundDesktopAppStatus)>>,
    projection: Mutex<Option<(u64, Instant, limits_read::UsageProjection)>>,
    /// Ends the owner, which starts together with its state.
    task: OnceLock<AbortHandle>,
}

struct Context {
    generation: u64,
    vault_id: String,
    root_path: PathBuf,
    device_id: String,
    rules_revision: u64,
    config: Value,
    limits: limits::LimitsConfig,
    /// Name keys of the apps that no category covers.
    excepted: HashSet<String>,
    observation: accounting::Observation,
    foreground: DistractionsForegroundDesktopAppStatus,
    phase: Option<DistractionsRuntimeState>,
    phase_matches: Vec<DistractionsRunningDesktopAppMatch>,
    open_matches: Vec<DistractionsRunningDesktopAppMatch>,
}

impl Context {
    fn validate_binding(&self, vault: &VaultAccess) -> Result<(), String> {
        if vault.vault_id()? != self.vault_id || vault.vault_path()? != self.root_path {
            return Err("Distractions vault context changed".into());
        }
        Ok(())
    }

    /// Guard process-closing actions, which must act on a recent foreground and process scan.
    fn validate(&self, vault: &VaultAccess) -> Result<(), String> {
        if Instant::now().saturating_duration_since(self.observation.monotonic) > MAX_ACTION_AGE {
            return Err("Distractions observation is stale".into());
        }
        self.validate_configuration(vault)
    }

    /// Guard projection publication, which stays valid while the vault and rules are unchanged.
    fn validate_configuration(&self, vault: &VaultAccess) -> Result<(), String> {
        self.validate_binding(vault)?;
        if !rule_store::is_current(self.rules_revision) {
            return Err("Distractions configuration changed".into());
        }
        Ok(())
    }
}

/// The state of a new owner and the requests it answers.
pub(super) fn state() -> (RuntimeState, Requests) {
    let control = Arc::new(Control::new(1));
    let foreground = Arc::new(Mutex::new((
        Instant::now(),
        unavailable_foreground_desktop_app_status("native observation has not run"),
    )));
    let (sender, receiver) = mpsc::channel::<Freeze>(4);
    let state = RuntimeState {
        control,
        sender,
        foreground,
        projection: Mutex::new(None),
        task: OnceLock::new(),
    };
    (state, Requests(receiver))
}

/// The control requests of the one owner.
pub(super) struct Requests(mpsc::Receiver<Freeze>);

/// Starts the one serialized owner with bounded control requests and blocking work.
pub(super) fn start(started: &DistractionsService, Requests(mut receiver): Requests) {
    let (service, state) = (started.clone(), started.runtime_state());
    let (control, foreground) = (state.control.clone(), state.foreground.clone());
    let task = started.vault().runtime().spawn(async move {
        let mut owner = Owner {
            service,
            control,
            foreground,
            accounting: accounting::Accounting::default(),
            binding: None,
            session: None,
            pending: None,
            attempts: HashMap::new(),
            notifications: Vec::new(),
            last_error: None,
            published_rules: None,
            rules: None,
            usage_cache: None,
            usage_diagnostics: limits::UsageReadDiagnostics::default(),
            limit_state_diagnostics: limits::UsageReadDiagnostics::default(),
        };
        loop {
            tokio::select! {
                biased;
                request = receiver.recv() => {
                    let Some(request) = request else { break };
                    owner.accounting.clear(); owner.binding = None;
                    let result = owner.flush_pending().await;
                    let current = owner.control.generation.load(Ordering::Acquire);
                    let result = if current != request.generation { Err("Distractions freeze was superseded".into()) } else { result };
                    let _ = request.reply.send(result);
                }
                _ = owner.control.wake.notified() => { owner.tick().await; }
                _ = tokio::time::sleep(OBSERVATION_INTERVAL) => { owner.tick().await; }
            }
        }
    });
    let _ = state.task.set(task.abort_handle());
}

/// UI reads cannot race the accounting worker for query admission or trigger publication.
pub(super) fn usage_projection(
    service: &DistractionsService,
) -> Result<limits_read::UsageProjection, String> {
    let runtime = service.runtime_state();
    let generation = runtime.control.generation.load(Ordering::Acquire);
    let _guard = runtime.control.current(generation)?;
    let cached = runtime
        .projection
        .lock()
        .map_err(|_| "native usage projection is unavailable")?;
    let (published_generation, observed_at, projection) = cached
        .as_ref()
        .ok_or("native usage observation is not ready")?;
    if *published_generation != generation || usage_is_stale(*observed_at, Instant::now()) {
        return Err("native usage projection is stale".into());
    }
    Ok(projection.clone())
}

/// Whether totals observed at `observed_at` are too old to show at `now`.
fn usage_is_stale(observed_at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(observed_at) > OBSERVATION_INTERVAL + MAX_ACTION_AGE
}

/// Capture the publication generation before any asynchronous snapshot work begins.
pub(super) fn capture_publication_generation(service: &DistractionsService) -> u64 {
    service
        .runtime_state()
        .control
        .generation
        .load(Ordering::Acquire)
}

/// Check a synchronous caller's current publication authority.
pub(super) fn publication_token(service: &DistractionsService) -> Result<u64, String> {
    let runtime = service.runtime_state();
    let generation = runtime.control.generation.load(Ordering::Acquire);
    drop(runtime.control.current(generation)?);
    Ok(generation)
}

/// Serialize file publication with revocation so old reads cannot republish after shutdown.
pub(super) fn publish<T>(
    service: &DistractionsService,
    expected: u64,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _guard = service.runtime_state().control.current(expected)?;
    action()
}

fn invalidate(service: &DistractionsService, stop: bool) -> Result<u64, String> {
    let runtime = service.runtime_state();
    let mut frame = runtime
        .control
        .frame
        .lock()
        .map_err(|_| "Distractions runtime control is unavailable")?;
    let requested = if stop {
        FrameState::Stopped
    } else {
        FrameState::Frozen
    };
    let generation = runtime.control.advance(&mut frame, requested);
    state_files::clear_enforcement_state(service.vault().config_dir())?;
    if let Ok(mut foreground) = runtime.foreground.lock() {
        *foreground = (
            Instant::now(),
            unavailable_foreground_desktop_app_status("native observation was invalidated"),
        );
    }
    runtime.control.wake.notify_one();
    Ok(generation)
}

/// Cancel destructive work and file publication before an irreversible process exit.
pub(super) fn stop_and_clear(service: &DistractionsService) -> Result<(), String> {
    invalidate(service, true).map(|_| ())
}

/// Preserve already captured interval batches before a vault replacement closes the vault database.
pub(super) async fn stop_for_vault_replacement(
    service: &DistractionsService,
) -> Result<(), String> {
    let runtime = service.runtime_state();
    let generation = invalidate(service, false)?;
    let (reply, result) = oneshot::channel();
    tokio::time::timeout(FREEZE_TIMEOUT, async {
        runtime
            .sender
            .send(Freeze { generation, reply })
            .await
            .map_err(|_| "Distractions owner stopped".to_string())?;
        result
            .await
            .map_err(|_| "Distractions owner did not acknowledge freeze".to_string())?
    })
    .await
    .map_err(|_| {
        "Distractions observation has not drained; vault replacement was cancelled".to_string()
    })?
}

/// Ends enforcement, keeps the intervals already captured, and ends the owner for good.
pub(super) async fn stop(service: &DistractionsService) -> Result<(), String> {
    let cleared = stop_and_clear(service);
    let drained = stop_for_vault_replacement(service).await;
    if let Some(task) = service.runtime_state().task.get() {
        task.abort();
    }
    cleared.and(drained)
}

/// Reactivate only after vault activation or snapshot rollback has finished.
pub(super) fn resume_after_vault_replacement(service: &DistractionsService) -> Result<(), String> {
    let runtime = service.runtime_state();
    let mut frame = runtime
        .control
        .frame
        .lock()
        .map_err(|_| "Distractions runtime control is unavailable")?;
    if frame.state == FrameState::Stopped {
        return Ok(());
    }
    runtime.control.advance(&mut frame, FrameState::Active);
    state_files::clear_enforcement_state(service.vault().config_dir())?;
    runtime.control.wake.notify_one();
    Ok(())
}

/// Serialize persisted rule edits with the final close boundary and revoke old observations.
pub(super) fn commit_configuration(
    service: &DistractionsService,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let runtime = service.runtime_state();
    let mut frame = runtime
        .control
        .frame
        .lock()
        .map_err(|_| "Distractions runtime control is unavailable")?;
    let result = write();
    let state = frame.state;
    runtime.control.advance(&mut frame, state);
    runtime.control.wake.notify_one();
    result
}

pub(super) fn foreground_projection(
    service: &DistractionsService,
) -> DistractionsForegroundDesktopAppStatus {
    let runtime = service.runtime_state();
    let generation = runtime.control.generation.load(Ordering::Acquire);
    let Ok(_guard) = runtime.control.current(generation) else {
        return unavailable_foreground_desktop_app_status("native runtime is frozen");
    };
    let Ok((observed, status)) = runtime.foreground.lock().map(|value| value.clone()) else {
        return unavailable_foreground_desktop_app_status(
            "native observation state is unavailable",
        );
    };
    if observed.elapsed() > OBSERVATION_INTERVAL + MAX_ACTION_AGE {
        return unavailable_foreground_desktop_app_status("native foreground observation is stale");
    }
    status
}

/// What usage totals were computed for: another generation, vault, or rule set never reuses them.
#[derive(Clone, PartialEq, Eq)]
struct UsageBinding {
    generation: u64,
    vault_id: String,
    rules_revision: u64,
}

/// The last projection a usage read accepted.
struct UsageProjectionCache {
    binding: UsageBinding,
    observed_at: Instant,
    projection: limits_read::UsageProjection,
}

/// A usage projection and the instant its totals were read.
struct SettledUsage {
    observed_at: Instant,
    projection: limits_read::UsageProjection,
}

/// The projection enforcement runs on after a usage read. A failed read reuses the cached totals
/// of the same binding and local date and keeps their read instant, so Settings sees them age out;
/// with none, limits have no totals until a read succeeds while phase enforcement continues.
fn settle_usage_read(
    cache: &mut Option<UsageProjectionCache>,
    read: Result<limits_read::UsageProjection, String>,
    binding: &UsageBinding,
    local_date: Option<&str>,
    read_at: Instant,
) -> Option<SettledUsage> {
    match read {
        Ok(projection) => {
            *cache = Some(UsageProjectionCache {
                binding: binding.clone(),
                observed_at: read_at,
                projection: projection.clone(),
            });
            Some(SettledUsage {
                observed_at: read_at,
                projection,
            })
        }
        Err(_) => cache
            .as_ref()
            .filter(|cached| {
                cached.binding == *binding
                    && Some(cached.projection.local_date.as_str()) == local_date
            })
            .map(|cached| SettledUsage {
                observed_at: cached.observed_at,
                projection: cached.projection.clone(),
            }),
    }
}

/// The observation's calendar date, the same form a usage projection carries.
fn observation_local_date(observation: &accounting::Observation) -> Result<String, String> {
    ganbaru_civil_time::local_date_key(observation.wall_ms, &observation.zone)
}

struct Pending {
    vault_id: String,
    device_id: String,
    rows: Vec<DistractionsUsageSampleRow>,
}

/// Whether rules read in frame `read_generation` still hold. A local or synced rule change bumps
/// the rule revision and advances the frame; a vault replacement advances the frame; a vault
/// switch changes the vault id.
fn rules_reusable(
    read_generation: u64,
    rules: &rule_store::RulesSnapshot,
    generation: u64,
    vault_id: &str,
    is_current: impl Fn(u64) -> bool,
) -> bool {
    read_generation == generation && rules.vault_id == vault_id && is_current(rules.revision)
}

/// The outcome of retrying the unflushed interval batch before an observation.
#[derive(Debug)]
enum SpoolRetry {
    /// The spool holds every earlier interval, so accounting may produce the next batch.
    Accepted,
    /// The batch stays unflushed. Accounting produces no further batch, because the receipt
    /// names only the last one, while enforcement and the usage read that drains the spool run.
    Held(String),
}

impl SpoolRetry {
    fn of(result: Result<(), String>) -> Self {
        match result {
            Ok(()) => Self::Accepted,
            Err(error) => Self::Held(error),
        }
    }

    fn accounts(&self) -> bool {
        matches!(self, Self::Accepted)
    }

    /// Reports an enforcement failure first, then a held batch.
    fn into_result(self, enforced: Result<(), String>) -> Result<(), String> {
        enforced?;
        match self {
            Self::Accepted => Ok(()),
            Self::Held(error) => Err(error),
        }
    }
}

struct Owner {
    service: DistractionsService,
    control: Arc<Control>,
    foreground: Arc<Mutex<(Instant, DistractionsForegroundDesktopAppStatus)>>,
    accounting: accounting::Accounting,
    binding: Option<(u64, String)>,
    session: Option<String>,
    pending: Option<Pending>,
    attempts: HashMap<String, Instant>,
    notifications: Vec<Instant>,
    last_error: Option<String>,
    published_rules: Option<(PathBuf, Value)>,
    /// The rules the last observation read, with the frame generation it read them in.
    rules: Option<(u64, rule_store::RulesSnapshot)>,
    usage_cache: Option<UsageProjectionCache>,
    usage_diagnostics: limits::UsageReadDiagnostics,
    limit_state_diagnostics: limits::UsageReadDiagnostics,
}

impl Owner {
    fn spawn_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> tokio::task::JoinHandle<T> {
        self.service.vault().runtime().spawn_blocking(work)
    }

    async fn flush_pending(&mut self) -> Result<(), String> {
        if let Some(pending) = &self.pending {
            crate::spool::enqueue_native_samples(
                self.service.vault().config_dir(),
                &pending.vault_id,
                &pending.device_id,
                &pending.rows,
            )
            .await?;
        }
        self.pending = None;
        Ok(())
    }

    async fn tick(&mut self) {
        let result = self.observe().await;
        if let Err(error) = result {
            self.accounting.clear();
            if self.last_error.as_ref() != Some(&error) {
                eprintln!("native Distractions runtime: {error}");
            }
            self.last_error = Some(error);
        } else {
            self.last_error = None;
        }
    }

    /// A batch the spool refuses never holds back enforcement; its error still reaches `tick`.
    async fn observe(&mut self) -> Result<(), String> {
        let retry = SpoolRetry::of(self.flush_pending().await);
        let enforced = self.observe_after_retry(retry.accounts()).await;
        retry.into_result(enforced)
    }

    async fn observe_after_retry(&mut self, accounts: bool) -> Result<(), String> {
        let generation = self.control.generation.load(Ordering::Acquire);
        if self.control.current(generation).is_err() {
            self.accounting.clear();
            return Ok(());
        }
        let access = self.service.vault().clone();
        let available = self
            .spawn_blocking(move || {
                vault::available_active_vault_path_in(access.config_dir())
                    .map(|path| path.is_some())
            })
            .await
            .map_err(|error| format!("desktop vault check worker: {error}"))??;
        if !available {
            self.accounting.clear();
            self.binding = None;
            return Ok(());
        }
        let rules = self.rules(generation).await?;
        let usage_rules = rules.clone();
        let access = self.service.vault().clone();
        let control = self.control.clone();
        let context = self
            .spawn_blocking(move || {
                let Some(root_path) = vault::available_active_vault_path_in(access.config_dir())?
                else {
                    return Ok(None);
                };
                let vault_id = access.vault_id()?;
                if vault_id != rules.vault_id {
                    return Err("Distractions vault changed while its rules were read".into());
                }
                let device_id = access.device_id()?;
                let config = rules.root;
                let mut limits = limits_or_phase_only(&config);
                let phase = read_fresh_runtime_state(&state_path(access.config_dir())?, now_utc());
                let catalog = desktop_catalog_index();
                limits.add_installed_apps(catalog.apps());
                let limits = limits.with_category_desktop_apps();
                let phase_rules = policy::phase_rules(&config, phase.as_ref(), &catalog)?;
                let usage_rules = policy::usage_rules(&limits, &catalog);
                let excepted = excepted_desktop_names(&config)?;
                let monotonic = Instant::now();
                let wall_ms = now_epoch_ms();
                let foreground = if usage_rules.is_empty() {
                    unavailable_foreground_desktop_app_status(
                        "no desktop usage source is configured",
                    )
                } else {
                    foreground_desktop_app_status()
                };
                let cancelled = || {
                    control.generation.load(Ordering::Acquire) != generation
                        || monotonic.elapsed() > MAX_ACTION_AGE
                };
                let phase_matches =
                    list_blocked_desktop_app_matches(phase_rules, &excepted, cancelled);
                let open_matches = if !foreground.available
                    && foreground
                        .reason
                        .as_deref()
                        .is_some_and(|reason| reason.to_ascii_lowercase().contains("wayland"))
                {
                    list_blocked_desktop_app_matches(usage_rules, &excepted, cancelled)
                } else {
                    Vec::new()
                };
                let sources = if let Some(source) =
                    policy::foreground_source(&limits, &foreground, &excepted)
                {
                    vec![source]
                } else {
                    policy::open_sources(&open_matches)
                };
                let observation = accounting::Observation {
                    wall_ms,
                    monotonic,
                    sources,
                    zone: ganbaru_civil_time::system_zone()?,
                };
                let context = Context {
                    generation,
                    vault_id,
                    root_path,
                    device_id,
                    rules_revision: rules.revision,
                    config,
                    limits,
                    excepted,
                    observation,
                    foreground,
                    phase,
                    phase_matches,
                    open_matches,
                };
                drop(control.current(generation)?);
                context.validate(&access)?;
                Ok::<_, String>(Some(context))
            })
            .await
            .map_err(|error| format!("desktop observation worker: {error}"))??;
        let Some(context) = context else {
            self.accounting.clear();
            self.binding = None;
            return Ok(());
        };
        self.publish_rules_file(&context).await;
        if let Err(error) = self.ingest_block_events(&context).await {
            eprintln!("native Distractions block event import: {error}");
        }
        if self.session.is_none() {
            self.session = Some(crate::spool::new_accounting_session()?);
        }
        let binding = (generation, context.vault_id.clone());
        if self.binding.as_ref() != Some(&binding) {
            self.accounting.clear();
            self.attempts.clear();
            self.binding = Some(binding);
        }
        let identity = format!(
            "{}|{}|{}",
            context.vault_id,
            context.device_id,
            self.session
                .as_deref()
                .ok_or("desktop interval session is unavailable")?
        );
        let late = if accounts {
            let rows = self
                .accounting
                .observe(context.observation.clone(), &identity)?;
            if rows.len() > MAX_PENDING_INTERVALS {
                return Err("desktop intervals exceed the pending limit".into());
            }
            if rows.is_empty() {
                SpoolRetry::Accepted
            } else {
                self.pending = Some(Pending {
                    vault_id: context.vault_id.clone(),
                    device_id: context.device_id.clone(),
                    rows,
                });
                SpoolRetry::of(self.flush_pending().await)
            }
        } else {
            self.accounting.clear();
            SpoolRetry::Accepted
        };
        if let Ok(mut foreground) = self.foreground.lock() {
            *foreground = (context.observation.monotonic, context.foreground.clone());
        }
        let read = limits_read::derive_usage_projection(self.service.clone(), usage_rules).await;
        let read_at = Instant::now();
        self.log_usage_read(&read);
        let read_failed = read.is_err();
        let usage_binding = UsageBinding {
            generation,
            vault_id: context.vault_id.clone(),
            rules_revision: context.rules_revision,
        };
        let local_date = observation_local_date(&context.observation).ok();
        let settled = settle_usage_read(
            &mut self.usage_cache,
            read,
            &usage_binding,
            local_date.as_deref(),
            read_at,
        );
        // A slow SQLite read must not discard accepted totals; close actions recheck their age.
        context.validate_configuration(self.service.vault())?;
        let Some(SettledUsage {
            observed_at,
            projection,
        }) = settled
        else {
            return late.into_result(self.enforce(context, Vec::new()).await);
        };
        publish(&self.service, generation, || {
            let mut cached = self
                .service
                .runtime_state()
                .projection
                .lock()
                .map_err(|_| "native usage projection is unavailable")?;
            *cached = Some((generation, observed_at, projection.clone()));
            Ok(())
        })?;
        if read_failed {
            self.republish_limit_state(generation, projection.limit_state.clone())
                .await;
        }
        late.into_result(self.enforce(context, projection.totals).await)
    }

    /// The rules of the active vault. They are read again only after a published rule change,
    /// a vault replacement, or a vault switch; every rule writer publishes through one of them.
    async fn rules(&mut self, generation: u64) -> Result<rule_store::RulesSnapshot, String> {
        let vault_id = self.service.vault().vault_id()?;
        if let Some((read_generation, rules)) = &self.rules
            && rules_reusable(
                *read_generation,
                rules,
                generation,
                &vault_id,
                rule_store::is_current,
            )
        {
            return Ok(rules.clone());
        }
        let rules = rule_store::snapshot(self.service.vault()).await?;
        self.rules = Some((generation, rules.clone()));
        Ok(rules)
    }

    /// Keeps closes authorized on the last good totals after a failed read. A failed write is
    /// logged once per message and only refuses limit closes, so phase enforcement still runs.
    async fn republish_limit_state(&mut self, generation: u64, state: DistractionsLimitState) {
        let result =
            limits_read::republish_last_good_limit_state(self.service.clone(), generation, state)
                .await;
        match result {
            Ok(()) => self.limit_state_diagnostics.record_success(),
            Err(error) => {
                if self.limit_state_diagnostics.record_failure(&error) {
                    eprintln!("native Distractions limit state republication failed: {error}");
                }
            }
        }
    }

    /// Logs a usage read failure once per message and a truncated window once per local date.
    fn log_usage_read(&mut self, read: &Result<limits_read::UsageProjection, String>) {
        match read {
            Ok(projection) => {
                self.usage_diagnostics.record_success();
                if projection.truncated
                    && self
                        .usage_diagnostics
                        .record_truncation(&projection.local_date)
                {
                    eprintln!(
                        "native Distractions usage window truncated for {}",
                        projection.local_date
                    );
                }
            }
            Err(error) => {
                if self.usage_diagnostics.record_failure(error) {
                    eprintln!("native Distractions usage read failed: {error}");
                }
            }
        }
    }

    /// Moves the block events the browser host spooled into the vault. A failure leaves them
    /// spooled for the next observation.
    async fn ingest_block_events(&self, context: &Context) -> Result<(), String> {
        let device_id = &context.device_id;
        if !crate::spool::has_pending_block_events(
            self.service.vault().config_dir(),
            &context.vault_id,
            device_id,
        )
        .await?
        {
            return Ok(());
        }
        let _permit = self.service.vault().write_fence().acquire_managed_write()?;
        context.validate_binding(self.service.vault())?;
        let pool = self.service.vault().connect().await?;
        context.validate_binding(self.service.vault())?;
        crate::spool::ingest_block_events(
            self.service.vault().config_dir(),
            &pool,
            &context.vault_id,
            device_id,
        )
        .await
        .map(|_| ())
    }

    /// Writes the rules file the browser host reads when the vault or its rules changed since
    /// the last write. A failed write is logged and retried on the next observation so browser
    /// publication never holds back desktop enforcement.
    async fn publish_rules_file(&mut self, context: &Context) {
        let published = (context.root_path.clone(), context.config.clone());
        if self.published_rules.as_ref() == Some(&published) {
            return;
        }
        let access = self.service.vault().clone();
        let (root_path, config) = published.clone();
        let result = self
            .spawn_blocking(move || {
                let contents = state_files::rules_file_contents(&root_path, &config)?;
                state_files::write_text_file_atomically(
                    &state_files::rules_path(access.config_dir())?,
                    &contents,
                )
            })
            .await
            .map_err(|error| format!("browser rules file worker: {error}"))
            .and_then(|result| result);
        match result {
            Ok(()) => self.published_rules = Some(published),
            Err(error) => eprintln!("native Distractions browser rules file: {error}"),
        }
    }

    async fn enforce(
        &mut self,
        context: Context,
        totals: Vec<limits::BudgetTotal>,
    ) -> Result<(), String> {
        self.attempts
            .retain(|_, attempted| attempted.elapsed() < LIMIT_CLOSE_INTERVAL);
        let mut targets = context
            .phase_matches
            .iter()
            .cloned()
            .map(|observed| (observed, None))
            .collect::<Vec<_>>();
        for observed in &context.open_matches {
            let source = accounting::UsageSource {
                key: app_name_key(&observed.process_name),
                label: observed.app_name.clone(),
            };
            if let Some((identity, name)) =
                policy::exhausted_rule(&context.limits, &totals, &source)
            {
                let key = format!("{:?}|{}", identity, source.key);
                if self.allow_limit_attempt(key) {
                    let mut observed = observed.clone();
                    observed.rule_identity = identity;
                    targets.push((observed, Some(name)));
                }
            }
        }
        let foreground_limit =
            policy::foreground_source(&context.limits, &context.foreground, &context.excepted)
                .and_then(|source| {
                    policy::exhausted_rule(&context.limits, &totals, &source)
                        .map(|rule| (source, rule))
                })
                .filter(|(source, (identity, _))| {
                    self.allow_limit_attempt(format!("{:?}|{}", identity, source.key))
                });
        let context = Arc::new(context);
        let mut closed = Vec::new();
        for (observed, limit_name) in targets.into_iter().take(MAX_CLOSES_PER_OBSERVATION) {
            let service = self.service.clone();
            let control = self.control.clone();
            let context = context.clone();
            let result = self
                .spawn_blocking(move || {
                    let mut guard = None;
                    let signalled = process_control::close_desktop_process_checked(
                        &service,
                        &context.config,
                        DistractionsCloseDesktopAppRequest {
                            process_id: observed.process_id,
                            process_name: observed.process_name.clone(),
                            process_identity: observed.process_identity.clone(),
                            rule_identity: observed.rule_identity.clone(),
                        },
                        || {
                            guard = None;
                            guard = Some(control.current(context.generation)?);
                            context.validate(service.vault())
                        },
                    )?;
                    Ok::<_, String>(signalled.then_some((observed, limit_name)))
                })
                .await
                .map_err(|error| format!("desktop close worker: {error}"))?;
            match result {
                Ok(Some(value)) => closed.push(value),
                Ok(None) => {}
                Err(error) => {
                    eprintln!("native Distractions close declined: {error}");
                    break;
                }
            }
        }
        if let Some((source, (identity, limit_name))) = foreground_limit {
            let service = self.service.clone();
            let control = self.control.clone();
            let context = context.clone();
            let result = self
                .spawn_blocking(move || {
                    let status = &context.foreground;
                    let expected = DistractionsForegroundDesktopAppExpectation {
                        app_name: status.app_name.clone(),
                        process_name: status.process_name.clone(),
                        process_id: status.process_id,
                        process_identity: status.process_identity.clone(),
                        match_names: status.match_names.clone(),
                    };
                    let mut guard = None;
                    close_current_foreground_desktop_app(expected, &mut |current| {
                        guard = None;
                        guard = Some(control.current(context.generation)?);
                        context.validate(service.vault())?;
                        let authorization =
                            load_close_authorization(&service, &context.config, &identity)?;
                        validate_names_authorized(
                            foreground_status_match_names(current),
                            &authorization,
                        )
                    })?;
                    Ok::<_, String>((source.label, limit_name))
                })
                .await
                .map_err(|error| format!("foreground close worker: {error}"))?;
            match result {
                Ok((label, limit_name)) => {
                    self.notify(label, Some(limit_name));
                }
                Err(error) => eprintln!("native Distractions foreground close declined: {error}"),
            }
        }
        for (observed, limit_name) in closed {
            let _permit = self.service.vault().write_fence().acquire_managed_write()?;
            context.validate_binding(self.service.vault())?;
            let pool = self.service.vault().connect().await?;
            context.validate_binding(self.service.vault())?;
            let event = usage::normalize_desktop_block_event(DistractionsDesktopBlockEventInput {
                app_name: observed.app_name.clone(),
                process_name: Some(observed.process_name),
                process_id: Some(observed.process_id),
            })?;
            usage::insert_desktop_block_event(
                &pool,
                event,
                context.phase.as_ref(),
                &now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
            )
            .await?;
            self.notify(observed.app_name, limit_name);
        }
        Ok(())
    }

    fn allow_limit_attempt(&mut self, key: String) -> bool {
        if self.attempts.contains_key(&key) || self.attempts.len() >= MAX_CLOSE_KEYS {
            return false;
        }
        self.attempts.insert(key, Instant::now());
        true
    }

    fn notify(&mut self, label: String, limit: Option<String>) {
        self.notifications
            .retain(|time| time.elapsed() < LIMIT_CLOSE_INTERVAL);
        if self.notifications.len() >= MAX_NOTIFICATION_TIMES {
            return;
        }
        self.notifications.push(Instant::now());
        self.service.closed_app(super::notices::ClosedAppNotice {
            app_name: label,
            limit_name: limit,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observations_reread_rules_after_each_kind_of_rule_writer() {
        let rules = rule_store::RulesSnapshot {
            revision: 7,
            vault_id: "vault".into(),
            root: serde_json::json!({}),
        };
        let current = |revision| revision == 7;
        assert!(rules_reusable(3, &rules, 3, "vault", current));
        // A local edit or a synced rule change publishes a new revision.
        assert!(!rules_reusable(3, &rules, 3, "vault", |revision| revision == 8));
        // Publishing a rule change and replacing the vault both advance the frame.
        assert!(!rules_reusable(3, &rules, 4, "vault", current));
        // Switching vaults changes the vault the rules belong to.
        assert!(!rules_reusable(3, &rules, 3, "other", current));
    }

    fn budget_total(limit_id: &str) -> limits::BudgetTotal {
        limits::BudgetTotal {
            limit_id: limit_id.into(),
            period: "day",
            window_start_local_date: "2026-10-02".into(),
            window_end_local_date: "2026-10-02".into(),
            used_seconds: 600,
            limit_seconds: 600,
            remaining_seconds: 0,
            exhausted: true,
            entries: Vec::new(),
            categories: Vec::new(),
        }
    }

    #[test]
    fn limit_parse_failure_keeps_phase_enforcement() {
        let limits = |website_host: &str| {
            serde_json::json!({"distractions": {"limits": {"enabled": true, "items": [{
                "id": "habit", "minutesPerDay": 10,
                "entries": [{"id": "site", "websiteHost": website_host}]}]}}})
        };
        let config = crate::limits_or_phase_only(&limits(" "));
        assert!(!config.enabled);
        assert!(config.items.is_empty());

        let config = crate::limits_or_phase_only(&limits("video.example.com"));
        assert!(config.enabled);
        assert_eq!(config.items.len(), 1);
    }

    #[test]
    fn a_refused_spool_batch_holds_accounting_but_not_enforcement() {
        let held = SpoolRetry::of(Err("the Distractions usage spool is full".into()));
        assert!(!held.accounts());
        assert_eq!(
            held.into_result(Ok(())),
            Err("the Distractions usage spool is full".to_string())
        );
        let held = SpoolRetry::of(Err("spool".into()));
        assert_eq!(
            held.into_result(Err("enforce".into())),
            Err("enforce".to_string())
        );
        let accepted = SpoolRetry::of(Ok(()));
        assert!(accepted.accounts());
        assert_eq!(accepted.into_result(Ok(())), Ok(()));
    }

    #[test]
    fn observe_enforces_when_usage_read_fails() {
        let binding = UsageBinding {
            generation: 1,
            vault_id: "vault".into(),
            rules_revision: 1,
        };
        let mut cache = None;
        let good =
            limits_read::UsageProjection::with_totals("2026-10-02", vec![budget_total("habit")]);
        let at = Instant::now();
        assert!(
            settle_usage_read(&mut cache, Ok(good), &binding, Some("2026-10-02"), at).is_some()
        );

        let failed = || Err("usage source count exceeds the native limit".to_string());
        let kept = settle_usage_read(&mut cache, failed(), &binding, Some("2026-10-02"), at)
            .expect("a failed read keeps enforcing with the last totals");
        assert_eq!(kept.projection.totals[0].limit_id, "habit");

        assert!(
            settle_usage_read(&mut cache, failed(), &binding, Some("2026-10-03"), at).is_none()
        );
        assert!(settle_usage_read(&mut cache, failed(), &binding, None, at).is_none());
        for other in [
            UsageBinding {
                generation: 2,
                ..binding.clone()
            },
            UsageBinding {
                vault_id: "other".into(),
                ..binding.clone()
            },
            UsageBinding {
                rules_revision: 2,
                ..binding.clone()
            },
        ] {
            assert!(
                settle_usage_read(&mut cache, failed(), &other, Some("2026-10-02"), at).is_none()
            );
        }
    }

    #[test]
    fn fallback_marks_totals_stale() {
        let binding = UsageBinding {
            generation: 1,
            vault_id: "vault".into(),
            rules_revision: 1,
        };
        let date = Some("2026-10-02");
        let projection =
            || limits_read::UsageProjection::with_totals("2026-10-02", vec![budget_total("habit")]);
        let mut cache = None;
        let read_at = Instant::now();
        settle_usage_read(&mut cache, Ok(projection()), &binding, date, read_at)
            .expect("a good read publishes its totals");

        let later = read_at + OBSERVATION_INTERVAL + MAX_ACTION_AGE + Duration::from_secs(1);
        let failed = Err("usage read failed".to_string());
        let kept = settle_usage_read(&mut cache, failed, &binding, date, later)
            .expect("a failed read keeps enforcing with the last totals");
        assert!(
            usage_is_stale(kept.observed_at, later),
            "a failed read presented old totals as fresh"
        );
        assert_eq!(kept.observed_at, read_at);
        assert_eq!(kept.projection.totals[0].limit_id, "habit");

        let recovered = settle_usage_read(&mut cache, Ok(projection()), &binding, date, later)
            .expect("a good read publishes its totals");
        assert!(!usage_is_stale(recovered.observed_at, later));
    }

    #[test]
    fn revoked_generations_cannot_publish_or_close_after_resume() {
        let control = Control::new(1);
        assert!(control.current(1).is_ok());
        {
            let mut frame = control.frame.lock().unwrap();
            assert_eq!(control.advance(&mut frame, FrameState::Frozen), 2);
        }
        assert_eq!(control.generation.load(Ordering::Acquire), 2);
        assert!(control.current(1).is_err());
        assert!(control.current(2).is_err());
        {
            let mut frame = control.frame.lock().unwrap();
            assert_eq!(control.advance(&mut frame, FrameState::Active), 3);
        }
        assert!(control.current(1).is_err());
        assert!(control.current(3).is_ok());
    }

    #[test]
    fn stopped_frames_never_reactivate() {
        let control = Control::new(1);
        let mut frame = control.frame.lock().unwrap();
        assert_eq!(control.advance(&mut frame, FrameState::Stopped), 2);
        assert_eq!(frame.state, FrameState::Stopped);
        for requested in [FrameState::Active, FrameState::Frozen, FrameState::Stopped] {
            let generation = control.advance(&mut frame, requested);
            assert_eq!(frame.state, FrameState::Stopped);
            assert_eq!(control.generation.load(Ordering::Acquire), generation);
        }
        drop(frame);
        assert!(control.current(5).is_err());
    }

    #[test]
    fn frame_moves_follow_the_lifecycle_table() {
        use FrameState::{Active, Frozen, Stopped};
        for (from, requested, expected) in [
            (Active, Active, Active),
            (Active, Frozen, Frozen),
            (Active, Stopped, Stopped),
            (Frozen, Active, Active),
            (Frozen, Frozen, Frozen),
            (Frozen, Stopped, Stopped),
            (Stopped, Active, Stopped),
            (Stopped, Frozen, Stopped),
            (Stopped, Stopped, Stopped),
        ] {
            assert_eq!(from.after(requested), expected, "{from:?} -> {requested:?}");
        }
    }
}
