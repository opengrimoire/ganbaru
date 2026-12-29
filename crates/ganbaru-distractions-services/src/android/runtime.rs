//! One native Android shared-accounting publisher above the independent Guardian observer.

use super::{
    GUARDIAN_SYNC, MAX_DRAIN_BATCHES,
    projection::{GuardianCapture, LastGoodUsage, NotificationCopy, fallback_sources},
    retry_until, synchronize_locked,
};
use crate::{limits, service::DistractionsService};
use ganbaru_distractions::device_apps::{self, PublishSchedule};
use ganbaru_sync::domains::distractions::DeviceApp;
use ganbaru_vault::quiescence::RUNTIME_PAUSE_LIMIT;
use serde_json::Value;
use std::{
    sync::{
        Arc, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const MAX_VIEW_AGE: Duration = Duration::from_secs(10);
/// Pause between attempts to take the publication frame or reach Guardian during a vault change.
const PAUSE_RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// How long reactivation waits for a configuration edit that still holds the publication frame.
const RESUME_WAIT: Duration = Duration::from_secs(2);

struct Frame {
    generation: u64,
    active: bool,
    copy: Option<NotificationCopy>,
    view: Option<(Instant, Value)>,
}

#[derive(Default)]
struct UsageReadState {
    last_good: Option<LastGoodUsage>,
    diagnostics: limits::UsageReadDiagnostics,
}

/// What the publisher shares with its callers.
pub struct Control {
    frame: Mutex<Frame>,
    usage: Mutex<UsageReadState>,
    device_apps: Mutex<PublishSchedule>,
    wake: tokio::sync::Notify,
    stopped: AtomicBool,
}

/// Avoid waiting for a Guardian IPC call while reading, editing, or invalidating native context.
fn current_frame(control: &Control) -> Result<MutexGuard<'_, Frame>, String> {
    control.frame.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => "Guardian publication is busy; retry this operation".into(),
        TryLockError::Poisoned(_) => "Guardian publication control is unavailable".into(),
    })
}

fn revise(frame: &mut Frame) -> Result<(), String> {
    frame.generation = frame
        .generation
        .checked_add(1)
        .ok_or("Guardian publication generation exhausted")?;
    frame.view = None;
    Ok(())
}

/// The state of a new publisher.
pub fn state() -> Arc<Control> {
    Arc::new(Control {
        frame: Mutex::new(Frame {
            generation: 1,
            active: true,
            copy: None,
            view: None,
        }),
        usage: Mutex::new(UsageReadState::default()),
        device_apps: Mutex::new(PublishSchedule::default()),
        wake: tokio::sync::Notify::new(),
        stopped: AtomicBool::new(false),
    })
}

/// Start one serialized native loop. Guardian continues observing when the application process is absent.
pub fn start(service: DistractionsService) {
    let control = Arc::clone(service.control());
    let runtime = service.vault().runtime().clone();
    runtime.spawn(async move {
        let mut previous_error = None;
        loop {
            if control.stopped.load(Ordering::Acquire) {
                return;
            }
            let context = match control.frame.try_lock() {
                Ok(frame) => Some((frame.generation, frame.active)),
                Err(TryLockError::WouldBlock) => None,
                Err(TryLockError::Poisoned(_)) => {
                    eprintln!("Guardian publication control is unavailable");
                    return;
                }
            };
            let Some((generation, active)) = context else {
                tokio::select! { _ = control.wake.notified() => {}, _ = tokio::time::sleep(REFRESH_INTERVAL) => {} }
                continue;
            };
            if active {
                let result = refresh(&service, &control, generation).await;
                if let Err(error) = result {
                    if previous_error.as_ref() != Some(&error) {
                        eprintln!("native Guardian publication deferred: {error}");
                    }
                    previous_error = Some(error);
                    if let Err(error) = revoke_failed_publication(&service, &control, generation).await
                    {
                        eprintln!("native Guardian publication could not be revoked: {error}");
                    }
                } else {
                    previous_error = None;
                }
                if let Err(error) = publish_device_apps(&service, &control.device_apps).await {
                    eprintln!("phone app list was not shared: {error}");
                }
            }
            tokio::select! { _ = control.wake.notified() => {}, _ = tokio::time::sleep(REFRESH_INTERVAL) => {} }
        }
    });
}

/// Revoke a failed generation without clearing a newer policy or the stopped owner's background rules.
async fn revoke_failed_publication(
    service: &DistractionsService,
    control: &Arc<Control>,
    generation: u64,
) -> Result<(), String> {
    let guardian = service.guardian().clone();
    let control = Arc::clone(control);
    service
        .vault()
        .runtime()
        .spawn_blocking(move || {
            let mut frame = current_frame(&control)?;
            if frame.generation == generation
                && frame.active
                && !control.stopped.load(Ordering::Acquire)
            {
                frame.view = None;
                guardian.invalidate_rules()?;
            }
            Ok(())
        })
        .await
        .map_err(|error| format!("Guardian invalidation worker: {error}"))?
}

/// Shares this phone's launchable apps with the devices in sync when a listing is due. The apps
/// are read before the vault write is admitted, because asking Android for them is slow.
async fn publish_device_apps(
    service: &DistractionsService,
    schedule: &Mutex<PublishSchedule>,
) -> Result<(), String> {
    let vault_id = service.vault().vault_id()?;
    let started = Instant::now();
    if !device_apps_schedule(schedule).is_due(&vault_id, started) {
        return Ok(());
    }
    let result = store_device_apps(service, &vault_id).await;
    {
        let mut schedule = device_apps_schedule(schedule);
        match result {
            Ok(_) => schedule.succeeded(&vault_id, started),
            Err(_) => schedule.failed(started),
        }
    }
    if result? {
        // App categories cover the apps of this list, so the blocked packages may have changed.
        crate::rule_store::after_rules_changed(Some(service));
    }
    Ok(())
}

/// Reads this phone's launchable apps from Android.
pub async fn launchable_apps(service: &DistractionsService) -> Result<Vec<DeviceApp>, String> {
    let guardian = service.guardian().clone();
    service
        .vault()
        .runtime()
        .spawn_blocking(move || guardian.launchable_apps())
        .await
        .map_err(|error| format!("phone app list worker: {error}"))?
}

/// Stores this phone's launchable apps and returns whether the stored list changed.
async fn store_device_apps(service: &DistractionsService, vault_id: &str) -> Result<bool, String> {
    let vault = service.vault();
    let apps = launchable_apps(service).await?;
    let device_id = vault.device_id()?;
    let _sync = GUARDIAN_SYNC.lock().await;
    let _permit = vault.write_fence().acquire_managed_write()?;
    let pool = vault.connect().await?;
    if vault.vault_id()? != vault_id {
        return Err("vault changed before the phone app list was stored".into());
    }
    device_apps::publish(&pool, &device_id, &apps).await
}

/// The schedule holds no invariant a panicking holder could break.
fn device_apps_schedule(schedule: &Mutex<PublishSchedule>) -> MutexGuard<'_, PublishSchedule> {
    schedule
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Native lifecycle and persisted configuration changes wake the existing owner.
pub fn wake(service: &DistractionsService) {
    service.control().wake.notify_one();
}

/// The app came back to the foreground, so its rules are published again and the phone's apps
/// may have changed.
pub fn resumed(service: &DistractionsService) {
    let control = service.control();
    device_apps_schedule(&control.device_apps).request();
    control.wake.notify_one();
}

/// Revoke old publication and Guardian enforcement before a configuration write can become visible.
pub fn commit_configuration(
    service: &DistractionsService,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let control = service.control();
    let mut frame = current_frame(control)?;
    revise(&mut frame)?;
    let result = service.guardian().invalidate_rules().and_then(|()| write());
    drop(frame);
    control.wake.notify_one();
    result
}

/// Freeze native publication and revoke Guardian rules before a vault pointer change. Publication
/// stays frozen between attempts, so the refresh loop cannot compete with a slow Guardian start.
fn freeze_until(service: &DistractionsService, deadline: Instant) -> Result<(), String> {
    let control = service.control();
    let mut frame = retry_until(deadline, PAUSE_RETRY_INTERVAL, || current_frame(control))?;
    revise(&mut frame)?;
    let previously_active = frame.active;
    frame.active = false;
    let result = retry_until(deadline, PAUSE_RETRY_INTERVAL, || {
        service.guardian().invalidate_rules()
    });
    if result.is_err() {
        frame.active = previously_active;
        drop(frame);
        control.wake.notify_one();
    }
    result
}

/// Wait for the sole capture/import operation before SQLite is fenced for a vault replacement.
pub async fn stop_for_vault_replacement(service: &DistractionsService) -> Result<(), String> {
    let deadline = Instant::now() + RUNTIME_PAUSE_LIMIT;
    let freezing = service.clone();
    service
        .vault()
        .runtime()
        .spawn_blocking(move || freeze_until(&freezing, deadline))
        .await
        .map_err(|error| format!("Guardian vault replacement invalidation worker: {error}"))??;
    let guard = tokio::time::timeout_at(deadline.into(), GUARDIAN_SYNC.lock())
        .await
        .map_err(|_| "Guardian accounting did not drain before vault replacement")?;
    drop(guard);
    Ok(())
}

/// Reactivate from the newly selected native context after database/write fences release.
pub fn resume_after_vault_replacement(service: &DistractionsService) -> Result<(), String> {
    let control = service.control();
    let mut frame = retry_until(Instant::now() + RESUME_WAIT, PAUSE_RETRY_INTERVAL, || {
        current_frame(control)
    })?;
    if !control.stopped.load(Ordering::Acquire) {
        revise(&mut frame)?;
        frame.active = true;
    }
    drop(frame);
    control.wake.notify_one();
    Ok(())
}

/// Stop application publication while retaining Guardian's independent background policy.
pub fn stop(service: &DistractionsService) {
    let control = service.control();
    control.stopped.store(true, Ordering::Release);
    if let Ok(mut frame) = current_frame(control) {
        frame.active = false;
        frame.view = None;
    }
    control.wake.notify_one();
}

/// Accept localized notification copy without accepting frontend rules, totals, clocks, or vault IDs.
pub(crate) fn update_copy(
    service: &DistractionsService,
    copy: NotificationCopy,
) -> Result<(), String> {
    copy.validate()?;
    let control = service.control();
    let mut frame = current_frame(control)?;
    if frame.copy.as_ref() != Some(&copy) {
        revise(&mut frame)?;
        frame.copy = Some(copy);
    }
    drop(frame);
    control.wake.notify_one();
    Ok(())
}

/// Read only the last native projection; presentation cannot schedule policy calculation or enforcement.
pub(crate) fn usage_projection(service: &DistractionsService) -> Result<Value, String> {
    let control = service.control();
    let frame = current_frame(control)?;
    if !frame.active || control.stopped.load(Ordering::Acquire) {
        return Err("native Guardian publisher is frozen".into());
    }
    let (at, view) = frame
        .view
        .as_ref()
        .filter(|(at, _)| at.elapsed() <= MAX_VIEW_AGE)
        .ok_or("native Guardian usage is not ready or has expired")?;
    let _ = at;
    if view["vaultId"].as_str() != Some(service.vault().vault_id()?.as_str()) {
        return Err("native Guardian usage belongs to another vault".into());
    }
    Ok(view.clone())
}

/// Reads the budget sources and proves they can be totaled, so a window the engine would refuse
/// takes the same fallback as a failed read.
async fn read_usage_window(
    pool: &sqlx::SqlitePool,
    device_id: &str,
    capture: &GuardianCapture,
    config: limits::LimitsConfig,
    runtime: &tokio::runtime::Handle,
) -> Result<limits::UsageWindow, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin Guardian native accounting: {error}"))?;
    let scope = limits::store::budget_scope(
        &mut tx,
        &config,
        device_id,
        &capture.week_start_local_date,
        &capture.local_date,
    )
    .await?;
    let read = limits::store::read_source_days(
        &mut tx,
        device_id,
        &capture.week_start_local_date,
        &capture.local_date,
        &scope,
    )
    .await?;
    let already_imported = super::canonical_pending_ids(&mut tx, capture).await?;
    let merged = super::projection::include_pending(read.sources, capture, &already_imported)?;
    tx.commit()
        .await
        .map_err(|error| format!("finish Guardian native accounting: {error}"))?;
    let mut window = limits::UsageWindow {
        truncated: read.truncated || merged.truncated,
        sources: merged.sources,
    };
    let local_date = capture.local_date.clone();
    runtime
        .spawn_blocking(move || {
            window.truncated |= limits::totals(&config, &window.sources, &local_date)?.truncated;
            Ok(window)
        })
        .await
        .map_err(|error| format!("Guardian accounting worker: {error}"))?
}

/// Chooses the sources to publish so a failed usage read keeps Guardian's rules enforcing.
fn settle_usage_read(
    control: &Control,
    read: Result<limits::UsageWindow, String>,
    capture: &GuardianCapture,
    generation: u64,
    rules_revision: u64,
) -> Result<Vec<limits::UsageSourceDay>, String> {
    let mut usage = control
        .usage
        .lock()
        .map_err(|_| "Guardian usage state is unavailable")?;
    match read {
        Ok(window) => {
            usage.diagnostics.record_success();
            if window.truncated && usage.diagnostics.record_truncation(&capture.local_date) {
                eprintln!("Guardian usage window truncated for {}", capture.local_date);
            }
            usage.last_good = Some(LastGoodUsage {
                generation,
                vault_id: capture.vault_id.clone(),
                rules_revision,
                local_date: capture.local_date.clone(),
                sources: window.sources.clone(),
                local_usage: capture.local_usage(),
            });
            Ok(window.sources)
        }
        Err(error) => {
            if usage.diagnostics.record_failure(&error) {
                eprintln!("Guardian usage read failed, keeping rules: {error}");
            }
            Ok(fallback_sources(
                usage.last_good.as_ref(),
                capture,
                generation,
                rules_revision,
            ))
        }
    }
}

async fn refresh(
    service: &DistractionsService,
    control: &Arc<Control>,
    generation: u64,
) -> Result<(), String> {
    let _sync = GUARDIAN_SYNC.lock().await;
    for _ in 0..MAX_DRAIN_BATCHES {
        match synchronize_locked(service, false).await {
            Ok(result) if result.full_batch => continue,
            Ok(_) => break,
            Err(error) => {
                eprintln!("Guardian journal synchronization deferred: {error}");
                break;
            }
        }
    }
    let access = service.vault();
    let vault_id = access.vault_id()?;
    let path = access.vault_path()?;
    let device_id = access.device_id()?;
    let rules = crate::rule_store::snapshot(access).await?;
    if rules.vault_id != vault_id {
        return Err("Guardian vault changed while its rules were read".into());
    }
    let rules_revision = rules.revision;
    let root = rules.root;
    let guardian = service.guardian().clone();
    let capture_vault = vault_id.clone();
    let capture = access
        .runtime()
        .spawn_blocking(move || {
            let encoded = guardian.accounting_snapshot(&capture_vault)?;
            let capture = GuardianCapture::decode(
                &encoded,
                &capture_vault,
                jiff::Timestamp::now().as_millisecond(),
            )?;
            Ok::<_, String>(capture)
        })
        .await
        .map_err(|error| format!("Guardian capture worker: {error}"))??;
    let copy = current_frame(control)?
        .copy
        .clone()
        .or_else(|| capture.copy.clone())
        .ok_or("Guardian notification language is not ready")?;
    let config = crate::limits_or_phase_only(&root);
    // Other devices' replicated totals, this device's own journal, and Guardian events not yet
    // imported form one bounded source window; a read needs no write permit.
    let pool = access.connect().await?;
    if access.vault_path()? != path {
        return Err("Guardian vault changed before accounting".into());
    }
    let read = read_usage_window(&pool, &device_id, &capture, config, access.runtime()).await;
    let sources = settle_usage_read(control, read, &capture, generation, rules_revision)?;
    // The pure engine enforces the bounded source window, including newly pending rows.
    let publication_access = access.clone();
    let guardian = service.guardian().clone();
    let publication_control = Arc::clone(control);
    access
        .runtime()
        .spawn_blocking(move || {
            let revision = format!("{}-{generation}", capture.observed_at_epoch_ms);
            let (rules, view) =
                super::projection::build(&root, &capture, &sources, &copy, &revision)?;
            let mut frame = current_frame(&publication_control)?;
            if !frame.active
                || publication_control.stopped.load(Ordering::Acquire)
                || frame.generation != generation
                || publication_access.vault_path()? != path
                || publication_access.vault_id()? != vault_id
                || !crate::rule_store::is_current(rules_revision)
            {
                return Err("Guardian publication context changed during accounting".into());
            }
            capture.ensure_current(&vault_id, jiff::Timestamp::now().as_millisecond())?;
            let encoded = serde_json::to_string(&rules).map_err(|error| error.to_string())?;
            guardian.apply_rules(&encoded)?;
            frame.view = Some((Instant::now(), view));
            Ok(())
        })
        .await
        .map_err(|error| format!("Guardian publication worker: {error}"))?
}
