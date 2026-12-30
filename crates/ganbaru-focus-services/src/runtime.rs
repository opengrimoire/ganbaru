//! Serialized native Focus owner. Semantic state is published only after commit.

mod authority;
mod calendar;
mod calendar_edit;
pub use calendar_edit::DismissUndoRequest;
mod clock;
pub use clock::FocusClock;
#[cfg(any(test, feature = "test-support"))]
pub use clock::heartbeat_needs_write;
mod control;
pub use control::{FocusControlFailure, FocusControlStatus, OutgoingControl, RemoteControlRequest};
mod delivery;
mod effects;
mod execution;
mod follow;
#[cfg(any(test, feature = "test-support"))]
pub use execution::{ObservedInTransaction, apply_observation_in_transaction};
mod local_time;
#[cfg(any(mobile, test))]
mod mobile;
#[cfg(desktop)]
mod presentation;
mod subscriptions;
#[cfg(target_os = "android")]
pub use mobile::AcceptedNotification;
#[cfg(mobile)]
pub use mobile::FocusNotificationCopy as NotificationCopy;
#[cfg(desktop)]
pub use presentation::DesktopNotificationCopy as NotificationCopy;
pub use subscriptions::{FocusNotice, NoticeSink};

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use crate::surroundings::{FocusNeighbors, FocusSurroundings};
use ganbaru_pomodoro::*;
use ganbaru_vault::access::VaultAccess;
#[cfg(desktop)]
use ganbaru_vault::preferences::Preferences;
use ganbaru_vault::runtime_lifecycle as lifecycle;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::AbortHandle;

const COMMAND_CAPACITY: usize = 32;
pub const HEARTBEAT_INTERVAL_MS: i64 = 15_000;
pub const ACTIVITY_RETRY_INTERVAL_MS: i64 = 15_000;
const ACTIVE_TICK_INTERVAL_MS: i64 = 1000;
const PAUSED_PRESENTATION_INTERVAL_MS: i64 = 180;
const ERROR_RETRY_INTERVAL_MS: i64 = 5000;
/// Outlasts the platform delivery's own limit, so its more specific error is the one reported.
const FREEZE_REQUEST_TIMEOUT: Duration =
    ganbaru_vault::quiescence::RUNTIME_PAUSE_LIMIT.saturating_add(Duration::from_secs(5));
/// How long an application that quits waits for the owner to release its run. A longer wait
/// would hold the exit, and a run that stays unreleased is closed at the next start.
#[cfg(desktop)]
const RELEASE_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusRequest {
    pub vault_id: String,
    pub vault_generation: u64,
    pub command: FocusCommand,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusProjection {
    pub vault_id: Option<String>,
    pub vault_generation: u64,
    pub snapshot: Option<FocusExecutionSnapshot>,
    pub error: Option<String>,
}

/// The immutable action result is distinct from the latest presentation state.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusCommandResult {
    pub projection: FocusProjection,
    pub receipt: FocusExecutionSnapshot,
}

struct Reply {
    projection: FocusProjection,
    receipt: Option<FocusExecutionSnapshot>,
}

impl From<FocusProjection> for Reply {
    fn from(projection: FocusProjection) -> Self {
        Self {
            projection,
            receipt: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ForegroundObservation {
    #[cfg(target_os = "android")]
    sequence: u64,
    foreground: bool,
    observed_at_ms: i64,
}

/// Everything the host supplies to run Focus.
pub struct FocusHost {
    pub vault: VaultAccess,
    /// The vault preferences that shape desktop alerts and break screens.
    #[cfg(desktop)]
    pub preferences: Preferences,
    pub surroundings: Arc<dyn FocusSurroundings>,
    pub neighbors: Arc<dyn FocusNeighbors>,
    pub clock: FocusClock,
}

struct ServiceState {
    sender: mpsc::Sender<Message>,
    invalidation: Arc<Notify>,
    calendar_dirty: Arc<AtomicBool>,
    lifecycle: lifecycle::LifecycleControl,
    foreground: watch::Sender<ForegroundObservation>,
    authority: watch::Sender<Option<authority::EffectAuthority>>,
    #[cfg(desktop)]
    controls: watch::Sender<Option<FocusNativeContext>>,
    vault: VaultAccess,
    #[cfg(desktop)]
    preferences: Preferences,
    surroundings: Arc<dyn FocusSurroundings>,
    neighbors: Arc<dyn FocusNeighbors>,
    /// Ends the running owner, once it started.
    owner_task: OnceLock<AbortHandle>,
    /// The request this device made of another device. The owner writes it; views read it.
    outgoing_control: std::sync::Mutex<OutgoingControl>,
    clock: FocusClock,
}

/// The handle to the serialized Focus owner of one process. Requests wait in a bounded queue
/// until [`FocusOwner::start`] runs the owner.
#[derive(Clone)]
pub struct FocusService {
    state: Arc<ServiceState>,
}

/// Native controls retain the accepted context that was displayed to the user.
#[derive(Clone, Debug)]
#[cfg(desktop)]
pub struct FocusNativeContext {
    vault_id: String,
    pub vault_generation: u64,
    pub revision: i64,
    pub mode: FocusMode,
    pub phase: Option<FocusPhase>,
    pub run_id: Option<String>,
    pub segment_id: Option<String>,
    pub idle_detected_at_ms: Option<i64>,
}

#[cfg(desktop)]
impl FocusNativeContext {
    /// Bind publication to the exact snapshot supplying the visible tray state.
    pub fn matches_snapshot(&self, generation: u64, snapshot: &FocusExecutionSnapshot) -> bool {
        self.revision == snapshot.revision && self.matches_phase(generation, snapshot)
    }

    /// Heartbeats can refresh revisions without changing the displayed action's target.
    fn matches_phase(&self, generation: u64, snapshot: &FocusExecutionSnapshot) -> bool {
        self.vault_generation == generation
            && self.mode == snapshot.mode.kind()
            && self.phase == snapshot.segment.as_ref().map(|segment| segment.phase)
            && self.run_id == snapshot.run.as_ref().map(|run| run.id.clone())
            && self.segment_id == snapshot.segment.as_ref().map(|segment| segment.id.clone())
            && self.idle_detected_at_ms == snapshot.mode.idle_detected_at_ms()
    }

    /// Whether `next` is the same phase of the same run in another mode, such as a break that
    /// ended and waits for the user. A window that shows this context can stay open for `next`.
    pub fn continues_into(&self, next: &Self) -> bool {
        self.vault_generation == next.vault_generation
            && self.run_id.is_some()
            && self.run_id == next.run_id
            && self.segment_id.is_some()
            && self.segment_id == next.segment_id
            && self.idle_detected_at_ms == next.idle_detected_at_ms
    }
}

#[cfg(all(test, desktop))]
mod tests;

/// The window that painted an idle warning.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleWarningWindow {
    /// The native overlay.
    Overlay,
    /// The main window, which shows the warning only when the overlay failed.
    MainFallback,
}

/// Paint acknowledgement is scoped to one native idle episode, without a caller clock.
#[cfg(desktop)]
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IdleOverlayScope {
    vault_generation: u64,
    run_id: String,
    segment_id: String,
    idle_detected_at_ms: i64,
}

enum Request {
    CalendarReview,
    CalendarDismissUndo {
        vault_id: String,
        generation: u64,
        delete_command_id: String,
    },
    CalendarEdit {
        request: Box<ganbaru_calendar::events::commit::CommitRequest>,
        response: oneshot::Sender<
            Result<
                ganbaru_calendar::events::commit::CommitReply,
                ganbaru_calendar::events::commit::CommitFailure,
            >,
        >,
    },
    #[cfg(not(target_os = "ios"))]
    NotificationCopy(NotificationCopy),
    Command(FocusRequest),
    /// The user asks another device to change its run.
    RemoteControl(RemoteControlRequest),
    #[cfg(desktop)]
    IdleOverlayVisible {
        scope: IdleOverlayScope,
        window: IdleWarningWindow,
    },
    #[cfg(desktop)]
    Native {
        intent: FocusIntent,
        context: FocusNativeContext,
    },
    /// Resume pressed on the Android ongoing notification for the run and phase it displayed.
    #[cfg(target_os = "android")]
    NotificationResume {
        run_id: String,
        segment_id: String,
    },
    /// Back to focus pressed on the Android alert of a finished break of the run it displayed.
    #[cfg(target_os = "android")]
    NotificationReturn {
        run_id: String,
    },
    Snapshot,
    Freeze {
        revision: u64,
    },
    Resume {
        revision: u64,
    },
    Subscribe {
        id: String,
        window_label: String,
        sink: NoticeSink,
    },
    Renew {
        id: String,
        window_label: String,
    },
    Unsubscribe {
        id: String,
        window_label: String,
    },
    /// A native window closed, so its presentation streams end.
    #[cfg(desktop)]
    ReleaseWindow {
        window_label: String,
    },
    /// The application quits, so no device executes its open run any more.
    #[cfg(desktop)]
    Release,
}
impl Request {
    fn is_presentation(&self) -> bool {
        match self {
            Self::CalendarReview
            | Self::CalendarDismissUndo { .. }
            | Self::Subscribe { .. }
            | Self::Renew { .. }
            | Self::Unsubscribe { .. } => true,
            #[cfg(desktop)]
            Self::ReleaseWindow { .. } => true,
            #[cfg(not(target_os = "ios"))]
            Self::NotificationCopy(_) => true,
            _ => false,
        }
    }
}

struct Message {
    request: Request,
    response: Option<oneshot::Sender<Result<Reply, FocusExecutionError>>>,
}

struct Owner {
    service: FocusService,
    pool: Option<SqlitePool>,
    projection: FocusProjection,
    /// The last logged reason a transition skipped adaptive evidence.
    adaptive_degraded: Option<String>,
    recovered_vault: Option<(String, u64)>,
    foreground: bool,
    /// Cached stable device id for the activity row.
    device_id: Option<String>,
    access: VaultAttachment,
    next_heartbeat_ms: i64,
    /// The device-local date a heartbeat without an open run last reconciled Calendar on.
    heartbeat_date: Option<chrono::NaiveDate>,
    next_activity_ms: i64,
    next_boundary_ms: Option<i64>,
    /// Whether the last canonical Calendar resolution left automatic admission open: a current
    /// commitment that is neither suppressed nor dismissed. Unknown starts as true so the first
    /// tick still probes activity.
    calendar_commitment: bool,
    next_retry_ms: Option<i64>,
    /// When requests between devices need a look without a wake from sync.
    next_control_ms: i64,
    /// The run of another device, as the last read found it.
    followed: Option<FollowedFocusRun>,
    /// The open runs of other devices, as the last read found them.
    peers: Vec<FocusPeerRun>,
    /// When the followed run needs another read without a wake from sync.
    next_follow_ms: i64,
    last_clock: Option<clock::ClockObservation>,
    calendar_undo: Option<calendar_edit::UndoSlot>,
    idle_grace: clock::IdleGraceClock,
    #[cfg(any(desktop, target_os = "android"))]
    native_command_sequence: u64,
    effects: delivery::DeliveryHandle,
    subscriptions: subscriptions::Subscriptions<NoticeSink>,
}

/// Whether the owner may touch the active vault. A freeze detaches it; a resume stays
/// `Resuming` until effects are quiescent and the lifecycle completes that revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VaultAttachment {
    Attached,
    Frozen,
    Resuming { revision: u64 },
}

impl VaultAttachment {
    fn is_frozen(self) -> bool {
        !matches!(self, Self::Attached)
    }

    fn resume_revision(self) -> Option<u64> {
        match self {
            Self::Resuming { revision } => Some(revision),
            Self::Attached | Self::Frozen => None,
        }
    }
}

fn error(code: FocusErrorCode, message: impl Into<String>) -> FocusExecutionError {
    FocusExecutionError {
        code,
        message: message.into(),
        current_revision: None,
    }
}

fn platform() -> FocusPlatform {
    if cfg!(mobile) {
        FocusPlatform::Android
    } else {
        FocusPlatform::Desktop
    }
}

/// The Focus owner before it runs. Dropping it refuses every later request.
pub struct FocusOwner {
    service: FocusService,
    receiver: mpsc::Receiver<Message>,
    foreground_receiver: watch::Receiver<ForegroundObservation>,
    lifecycle_receiver: watch::Receiver<lifecycle::LifecycleRequest>,
}

impl FocusService {
    /// Composes the service and its owner. Nothing runs before [`FocusOwner::start`].
    pub fn new(host: FocusHost) -> (Self, FocusOwner) {
        let (sender, receiver) = mpsc::channel::<Message>(COMMAND_CAPACITY);
        let (foreground, foreground_receiver) = watch::channel(ForegroundObservation {
            #[cfg(target_os = "android")]
            sequence: 0,
            foreground: platform() == FocusPlatform::Desktop,
            observed_at_ms: 0,
        });
        let lifecycle = lifecycle::LifecycleControl::new();
        let lifecycle_receiver = lifecycle.subscribe();
        let service = Self {
            state: Arc::new(ServiceState {
                sender,
                invalidation: Arc::new(Notify::new()),
                calendar_dirty: Arc::new(AtomicBool::new(true)),
                lifecycle,
                foreground,
                authority: watch::channel(None).0,
                #[cfg(desktop)]
                controls: watch::channel(None).0,
                vault: host.vault,
                #[cfg(desktop)]
                preferences: host.preferences,
                surroundings: host.surroundings,
                neighbors: host.neighbors,
                owner_task: OnceLock::new(),
                outgoing_control: std::sync::Mutex::default(),
                clock: host.clock,
            }),
        };
        let owner = FocusOwner {
            service: service.clone(),
            receiver,
            foreground_receiver,
            lifecycle_receiver,
        };
        (service, owner)
    }
}

impl FocusOwner {
    /// Runs the owner and its delivery worker on the host runtime, independently of any window.
    pub fn start(self) {
        let service = self.service.clone();
        let runtime = service.state.vault.runtime();
        let effects = delivery::DeliveryHandle::start(&service);
        let task = runtime.spawn(self.run(effects)).abort_handle();
        let _ = service.state.owner_task.set(task);
    }

    async fn run(self, effects: delivery::DeliveryHandle) {
        let Self {
            service,
            mut receiver,
            mut foreground_receiver,
            mut lifecycle_receiver,
        } = self;
        let invalidation = Arc::clone(&service.state.invalidation);
        let calendar_dirty = Arc::clone(&service.state.calendar_dirty);
        let mut owner = Owner {
            service,
            pool: None,
            projection: FocusProjection {
                vault_id: None,
                vault_generation: 0,
                snapshot: None,
                error: None,
            },
            adaptive_degraded: None,
            recovered_vault: None,
            foreground: platform() == FocusPlatform::Desktop,
            device_id: None,
            access: VaultAttachment::Attached,
            next_heartbeat_ms: 0,
            heartbeat_date: None,
            next_activity_ms: 0,
            next_boundary_ms: None,
            calendar_commitment: true,
            next_retry_ms: None,
            next_control_ms: 0,
            followed: None,
            peers: Vec::new(),
            next_follow_ms: 0,
            last_clock: None,
            calendar_undo: None,
            idle_grace: clock::IdleGraceClock::default(),
            #[cfg(any(desktop, target_os = "android"))]
            native_command_sequence: 0,
            effects,
            subscriptions: subscriptions::Subscriptions::default(),
        };
        if let Err(error) = owner.attach_platform_lifecycle().await {
            owner.record_failure(error);
        }
        let mut next_wake = tokio::time::Instant::now();
        let mut delivery_feedback_open = true;
        loop {
            owner.prune_calendar_undo();
            // Presentation traffic can introduce an earlier wake, but cannot
            // repeatedly reset a pending execution tick into the future.
            next_wake =
                clock::earlier_wake(next_wake.into_std(), Instant::now(), owner.next_delay())
                    .into();
            if let Some(undo) = &owner.calendar_undo {
                next_wake = next_wake.min(tokio::time::Instant::from_std(undo.deadline()));
            }
            tokio::select! {
                biased;
                _ = lifecycle_receiver.changed() => {
                    let lifecycle_request = *lifecycle_receiver.borrow_and_update();
                    if lifecycle_request.intent == lifecycle::LifecycleIntent::Resume
                        && let Err(error) = owner.handle(Request::Resume { revision: lifecycle_request.revision }).await
                    {
                        owner.record_failure(error);
                    }
                }
                _ = tokio::time::sleep_until(next_wake) => {
                    if let Err(error) = owner.tick(calendar_dirty.swap(false, Ordering::AcqRel)).await { owner.record_failure(error); }
                    next_wake = tokio::time::Instant::now() + owner.next_delay();
                }
                Some(message) = receiver.recv() => {
                    let presentation = message.request.is_presentation();
                    let result = owner.handle(message.request).await;
                    if !presentation && let Err(error) = &result
                        && matches!(error.code, FocusErrorCode::Persistence | FocusErrorCode::Unavailable | FocusErrorCode::ReadOnly) {
                        owner.record_failure(error.clone());
                    }
                    if let Some(response) = message.response { let _ = response.send(result); }
                }
                changed = owner.effects.feedback.changed(), if delivery_feedback_open => {
                    if changed.is_err() { delivery_feedback_open = false; }
                    owner.sync_delivery_feedback();
                    if owner.access.resume_revision().is_some() && owner.effects.is_quiescent() {
                        next_wake = tokio::time::Instant::now();
                    }
                }
                changed = foreground_receiver.changed() => {
                    if changed.is_err() { break; }
                    let observation = *foreground_receiver.borrow_and_update();
                    owner.foreground = observation.foreground;
                    // Returning to the application is presence on Android, so a due event starts at once.
                    if observation.foreground { owner.next_activity_ms = 0; }
                    if let Err(error) = owner.observe(FocusObservation::ForegroundChanged { foreground: observation.foreground }, observation.observed_at_ms).await { owner.record_failure(error); }
                }
                _ = invalidation.notified() => {
                    if !owner.frozen()
                        && !owner.freeze_requested()
                        && calendar_dirty.swap(false, Ordering::AcqRel)
                    {
                        owner.effects.invalidate_preferences();
                        let result = async { owner.ensure_context(true).await?; owner.observe(FocusObservation::CalendarChanged, owner.service.now_ms()?).await }.await;
                        owner.next_control_ms = 0;
                        owner.next_follow_ms = 0;
                        match result {
                            Ok(()) => owner.follow_control().await,
                            Err(error) => owner.record_failure(error),
                        }
                    }
                }
                else => break,
            }
        }
    }
}

impl FocusService {
    async fn request(&self, request: Request) -> Result<Reply, FocusExecutionError> {
        let (response, receiver) = oneshot::channel();
        self.state
            .sender
            .try_send(Message {
                request,
                response: Some(response),
            })
            .map_err(|_| {
                error(
                    FocusErrorCode::Busy,
                    "Native Focus command queue is full or closed",
                )
            })?;
        receiver.await.map_err(|_| {
            error(
                FocusErrorCode::Unavailable,
                "Native Focus owner stopped before returning its result",
            )
        })?
    }

    /// Executes one user command and returns its receipt with the latest projection.
    pub async fn command(
        &self,
        request: FocusRequest,
    ) -> Result<FocusCommandResult, FocusExecutionError> {
        if request.vault_id.is_empty()
            || request.vault_id.len() > 128
            || request.command.command_id.len() > 128
            || match &request.command.intent {
                FocusIntent::StartScheduled {
                    occurrence_id: Some(id),
                } => id.len() > 1024,
                FocusIntent::TakeOver { run_id, .. } => run_id.len() > FOCUS_MAX_RUN_ID_BYTES,
                _ => false,
            }
        {
            return Err(error(
                FocusErrorCode::InvalidIntent,
                "Focus command identity exceeds its limit",
            ));
        }
        let reply = self.request(Request::Command(request)).await?;
        let receipt = reply.receipt.ok_or_else(|| {
            error(
                FocusErrorCode::Unavailable,
                "Native Focus command returned no receipt",
            )
        })?;
        Ok(FocusCommandResult {
            projection: reply.projection,
            receipt,
        })
    }

    /// Reads the current projection.
    pub async fn snapshot(&self) -> Result<FocusProjection, FocusExecutionError> {
        self.request(Request::Snapshot)
            .await
            .map(|reply| reply.projection)
    }

    /// Records that `window` painted the idle warning of `scope`. A window that cannot show the
    /// warning arrives as `None` and is refused.
    #[cfg(desktop)]
    pub async fn idle_overlay_visible(
        &self,
        scope: IdleOverlayScope,
        window: Option<IdleWarningWindow>,
    ) -> Result<(), FocusExecutionError> {
        let window = window.filter(|_| {
            scope.vault_generation != 0
                && !scope.run_id.is_empty()
                && scope.run_id.len() <= 128
                && !scope.segment_id.is_empty()
                && scope.segment_id.len() <= 128
                && scope.idle_detected_at_ms >= 0
        });
        let Some(window) = window else {
            return Err(error(
                FocusErrorCode::InvalidIntent,
                "Idle visibility acknowledgement has no valid native overlay scope",
            ));
        };
        self.request(Request::IdleOverlayVisible { scope, window })
            .await
            .map(|_| ())
    }

    /// Takes the localized notification text. The owner supplies phase state.
    pub async fn configure_notification_copy(
        &self,
        copy: NotificationCopy,
    ) -> Result<(), FocusExecutionError> {
        copy.validate()?;
        #[cfg(not(target_os = "ios"))]
        {
            self.request(Request::NotificationCopy(copy))
                .await
                .map(|_| ())
        }
        #[cfg(target_os = "ios")]
        {
            Err(error(
                FocusErrorCode::Unavailable,
                "Native Focus notifications are not implemented on iOS",
            ))
        }
    }

    /// Opens the presentation stream of one window.
    pub async fn subscribe(
        &self,
        id: String,
        window_label: String,
        sink: NoticeSink,
    ) -> Result<(), FocusExecutionError> {
        self.request(Request::Subscribe {
            id,
            window_label,
            sink,
        })
        .await
        .map(|_| ())
    }

    /// Confirms one stream and reads the current projection.
    pub async fn renew_subscription(
        &self,
        id: String,
        window_label: String,
    ) -> Result<FocusProjection, FocusExecutionError> {
        self.request(Request::Renew { id, window_label })
            .await
            .map(|reply| reply.projection)
    }

    /// Ends one stream. A window can release only its own.
    pub async fn unsubscribe(
        &self,
        id: String,
        window_label: String,
    ) -> Result<(), FocusExecutionError> {
        self.request(Request::Unsubscribe { id, window_label })
            .await
            .map(|_| ())
    }

    /// End the presentation streams of a native window that closed.
    #[cfg(desktop)]
    pub fn release_window_subscriptions(&self, window_label: &str) {
        let message = Message {
            request: Request::ReleaseWindow {
                window_label: window_label.into(),
            },
            response: None,
        };
        if self.state.sender.try_send(message).is_err() {
            eprintln!("Release native Focus streams of a closed window: the owner queue is full");
        }
    }

    /// Capture the displayed native revision before creating a control or notification.
    #[cfg(desktop)]
    pub fn capture_native_context(&self) -> Result<FocusNativeContext, String> {
        if self.state.lifecycle.is_revoked() {
            return Err("Native Focus controls are revoked while the vault is changing".to_owned());
        }
        self.state
            .controls
            .borrow()
            .clone()
            .ok_or_else(|| "Native Focus has no accepted control context".into())
    }

    /// Stale native button actions use the same revision and generation gates as window commands.
    #[cfg(desktop)]
    pub fn native_control(
        &self,
        intent: FocusIntent,
        context: FocusNativeContext,
    ) -> Result<(), String> {
        self.state
            .sender
            .try_send(Message {
                request: Request::Native { intent, context },
                response: None,
            })
            .map_err(|error| format!("Enqueue native Focus control: {error}"))
    }

    /// Resume pressed on the Android ongoing notification for the run and phase it displayed.
    #[cfg(target_os = "android")]
    pub fn notification_resume(&self, run_id: String, segment_id: String) {
        if let Err(error) = self.state.sender.try_send(Message {
            request: Request::NotificationResume { run_id, segment_id },
            response: None,
        }) {
            eprintln!("Enqueue Android Focus notification Resume: {error}");
        }
    }

    /// Back to focus pressed on the Android alert of a finished break of the run it displayed.
    #[cfg(target_os = "android")]
    pub fn notification_return(&self, run_id: String) {
        if let Err(error) = self.state.sender.try_send(Message {
            request: Request::NotificationReturn { run_id },
            response: None,
        }) {
            eprintln!("Enqueue Android Focus notification return: {error}");
        }
    }

    /// Records whether the Android app is in the foreground. An older observation is ignored.
    #[cfg(target_os = "android")]
    pub fn foreground_changed(&self, sequence: u64, foreground: bool, observed_at_ms: i64) {
        let previous = *self.state.foreground.borrow();
        if sequence >= previous.sequence {
            self.state.foreground.send_replace(ForegroundObservation {
                sequence,
                foreground,
                observed_at_ms,
            });
        }
    }

    /// Releases the open run because the application quits, and returns whether a run was
    /// released. A paused run stays paused, and a running focus phase pauses, so another device
    /// offers to continue it. The wait is bounded, because the exit must not hang on the owner.
    #[cfg(desktop)]
    pub async fn release_for_exit(&self) -> bool {
        match tokio::time::timeout(RELEASE_REQUEST_TIMEOUT, self.request(Request::Release)).await {
            Ok(Ok(reply)) => reply
                .projection
                .snapshot
                .is_some_and(|snapshot| snapshot.released),
            Ok(Err(error)) => {
                eprintln!("Release the Focus run before exit: {error}");
                false
            }
            Err(_) => {
                eprintln!("Release the Focus run before exit: the owner did not answer in time");
                false
            }
        }
    }

    /// Calendar invalidations coalesce instead of accumulating work in the command queue.
    pub fn invalidate_calendar(&self) {
        self.state.calendar_dirty.store(true, Ordering::Release);
        self.state.invalidation.notify_one();
    }

    /// Drain accepted work and release the cached pool before vault quiescence.
    pub async fn stop_for_vault_replacement(&self) -> Result<(), String> {
        let revision = self
            .state
            .lifecycle
            .request(lifecycle::LifecycleIntent::Freeze)
            .map_err(|error| error.to_string())?;
        self.revoke_requested_authority();
        tokio::time::timeout(
            FREEZE_REQUEST_TIMEOUT,
            self.request(Request::Freeze { revision }),
        )
        .await
        .map_err(|_| "Native Focus owner did not acknowledge vault quiescence in time".to_owned())?
        .map(|_| ())
        .map_err(|error| error.to_string())
    }

    fn revoke_requested_authority(&self) {
        self.state.authority.send_replace(None);
        #[cfg(desktop)]
        self.state.controls.send_replace(None);
    }

    /// Reload only the current authorized vault after the connection/write gates open.
    pub fn resume_after_vault_replacement(&self) -> Result<(), String> {
        if self.state.sender.is_closed() {
            return Err("Resume native Focus owner: command owner stopped".to_owned());
        }
        self.state
            .lifecycle
            .request(lifecycle::LifecycleIntent::Resume)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Revokes what Focus shows, then ends the owner and its delivery worker for good.
    ///
    /// # Errors
    ///
    /// Fails when the owner did not drain in time. It ends then too.
    pub async fn stop(&self) -> Result<(), String> {
        let drained = match self.state.owner_task.get() {
            Some(_) => self.stop_for_vault_replacement().await,
            None => Ok(()),
        };
        if let Some(task) = self.state.owner_task.get() {
            task.abort();
        }
        drained
    }

    fn now_ms(&self) -> Result<i64, FocusExecutionError> {
        self.state.clock.now_ms()
    }
}

/// Lets other domains read this process's Focus owner.
impl FocusPhaseReader for FocusService {
    fn activity(
        &self,
    ) -> std::pin::Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>> {
        Box::pin(async {
            match self.snapshot().await {
                Ok(projection) => focus_phase_activity_of(projection.snapshot.as_ref()),
                Err(error) => {
                    eprintln!(
                        "Focus state is unavailable for quiet periods: {}",
                        error.message
                    );
                    None
                }
            }
        })
    }

    fn current_effect(&self, wall_ms: i64) -> Result<Option<CommittedFocusEffect>, String> {
        self.canonical_effect(wall_ms, true)
    }

    fn effect_is_current(
        &self,
        effect: &CommittedFocusEffect,
        wall_ms: i64,
    ) -> Result<bool, String> {
        self.committed_effect_is_current(effect, wall_ms)
    }

    fn presentation_is_current(&self, generation: u64, revision: i64) -> bool {
        self.accepts_presentation(generation, revision)
    }

    fn capture_music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)> {
        self.music_delivery()
    }

    fn music_delivery_is_current(
        &self,
        candidate: &CommittedFocusEffect,
        expires_at: Instant,
    ) -> bool {
        self.accepts_music_delivery(candidate, expires_at)
    }
}

impl Owner {
    fn frozen(&self) -> bool {
        self.access.is_frozen()
    }

    async fn handle(&mut self, request: Request) -> Result<Reply, FocusExecutionError> {
        let request = match request {
            Request::CalendarDismissUndo {
                vault_id,
                generation,
                delete_command_id,
            } => {
                self.dismiss_calendar_undo(&vault_id, generation, &delete_command_id);
                return Ok(self.projection.clone().into());
            }
            Request::CalendarReview => {
                if self.frozen() || self.freeze_requested() {
                    return Err(error(
                        FocusErrorCode::Unavailable,
                        "Calendar preview is suspended while the vault changes",
                    ));
                }
                // Preview authorizes its own read snapshot. This request only
                // captures cached state and must not run recovery or vault IO.
                return Ok(self.projection.clone().into());
            }
            Request::CalendarEdit { request, response } => {
                let result = self.calendar_edit(*request).await;
                let _ = response.send(result);
                return Ok(self.projection.clone().into());
            }
            request => request,
        };
        match request {
            #[cfg(not(target_os = "ios"))]
            Request::NotificationCopy(copy) => {
                self.effects.configure_copy(copy)?;
                // Reconcile canonical Calendar and execution before publishing
                // language changes, rather than renewing a cached phase here.
                self.service.invalidate_calendar();
                return Ok(self.projection.clone().into());
            }
            Request::Subscribe {
                id,
                window_label,
                sink,
            } => {
                self.subscriptions.subscribe(id, window_label, sink)?;
                self.subscriptions.publish(&self.projection);
                return Ok(self.projection.clone().into());
            }
            Request::Renew { id, window_label } => {
                self.subscriptions.renew(&id, &window_label)?;
                return Ok(self.projection.clone().into());
            }
            Request::Unsubscribe { id, window_label } => {
                self.subscriptions.unsubscribe(&id, &window_label);
                return Ok(self.projection.clone().into());
            }
            #[cfg(desktop)]
            Request::ReleaseWindow { window_label } => {
                self.subscriptions.release_window(&window_label);
                return Ok(self.projection.clone().into());
            }
            Request::Freeze { revision } => {
                if !self
                    .service
                    .state
                    .lifecycle
                    .matches(revision, lifecycle::LifecycleIntent::Freeze)
                {
                    return Err(error(
                        FocusErrorCode::Busy,
                        "Native Focus freeze request was superseded",
                    ));
                }
                self.access = VaultAttachment::Frozen;
                self.recovered_vault = None;
                self.clear_effect_authority();
                self.idle_grace = clock::IdleGraceClock::default();
                self.pool = None;
                self.projection.vault_generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
                self.projection.snapshot = None;
                #[cfg(desktop)]
                self.service.state.controls.send_replace(None);
                self.subscriptions.publish(&self.projection);
                self.effects.freeze().await?;
                if !self
                    .service
                    .state
                    .lifecycle
                    .matches(revision, lifecycle::LifecycleIntent::Freeze)
                {
                    return Err(error(
                        FocusErrorCode::Busy,
                        "Native Focus freeze acknowledgement was superseded",
                    ));
                }
                return Ok(self.projection.clone().into());
            }
            Request::Resume { revision } => {
                if !self
                    .service
                    .state
                    .lifecycle
                    .matches(revision, lifecycle::LifecycleIntent::Resume)
                {
                    return Ok(self.projection.clone().into());
                }
                if !self.frozen() {
                    self.clear_effect_authority();
                    self.recovered_vault = None;
                    self.idle_grace = clock::IdleGraceClock::default();
                    self.projection.vault_generation =
                        NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
                    self.projection.snapshot = None;
                    #[cfg(desktop)]
                    self.service.state.controls.send_replace(None);
                    self.subscriptions.publish(&self.projection);
                }
                self.effects.begin_freeze()?;
                self.access = VaultAttachment::Resuming { revision };
                self.pool = None;
                if !self.effects.is_quiescent()
                    || !self.service.state.lifecycle.complete_resume(revision)
                {
                    return Ok(self.projection.clone().into());
                }
                self.access = VaultAttachment::Attached;
            }
            _ if self.frozen() || self.freeze_requested() => {
                return Err(error(
                    FocusErrorCode::Unavailable,
                    "Focus is suspended while this vault is changing",
                ));
            }
            _ => {}
        }
        // Accepted retries must be checked before startup recovery resolves any
        // current Calendar or timezone input. New actions recover after preflight.
        self.ensure_context(!matches!(&request, Request::Command(_)))
            .await?;
        let observed_now = self.service.now_ms().map(|now| self.logical_now(now));
        self.refresh_foreground();
        match request {
            #[cfg(desktop)]
            Request::IdleOverlayVisible { scope, window } => {
                if scope.vault_generation != self.projection.vault_generation {
                    return Err(error(
                        FocusErrorCode::StaleGeneration,
                        "Idle overlay belongs to a previous vault generation",
                    ));
                }
                if window == IdleWarningWindow::MainFallback && self.projection.error.is_none() {
                    return Err(error(
                        FocusErrorCode::InvalidIntent,
                        "The main window has no active idle-overlay fallback",
                    ));
                }
                self.observe(
                    FocusObservation::IdleOverlayVisible {
                        run_id: scope.run_id,
                        segment_id: scope.segment_id,
                        detected_at_ms: scope.idle_detected_at_ms,
                    },
                    observed_now?,
                )
                .await?;
            }
            Request::Command(request) => {
                if self.projection.vault_id.as_deref() != Some(&request.vault_id) {
                    return Err(error(
                        FocusErrorCode::StaleGeneration,
                        "Focus action belongs to a previous vault generation",
                    ));
                }
                let receipt = self
                    .execute(
                        &request.command,
                        observed_now,
                        Some(request.vault_generation),
                    )
                    .await?;
                return Ok(Reply {
                    projection: self.projection.clone(),
                    receipt: Some(receipt),
                });
            }
            Request::RemoteControl(request) => self.send_control_request(request).await?,
            #[cfg(desktop)]
            Request::Native { intent, context } => {
                if self.projection.vault_id.as_ref() != Some(&context.vault_id) {
                    return Err(error(
                        FocusErrorCode::StaleGeneration,
                        "Native Focus control belongs to a previous vault",
                    ));
                }
                let snapshot = self.projection.snapshot.as_ref().ok_or_else(|| {
                    error(
                        FocusErrorCode::Unavailable,
                        "Native Focus control has no current execution",
                    )
                })?;
                if !context.matches_phase(self.projection.vault_generation, snapshot) {
                    return Err(error(
                        FocusErrorCode::StaleRevision,
                        "Native Focus control belongs to a superseded run, phase, or mode",
                    ));
                }
                let revision = snapshot.revision;
                self.native_command_sequence =
                    self.native_command_sequence.checked_add(1).ok_or_else(|| {
                        error(
                            FocusErrorCode::Unavailable,
                            "Native Focus command sequence is exhausted",
                        )
                    })?;
                let command = FocusCommand {
                    command_id: format!(
                        "native-focus-{}-{}-{}",
                        context.vault_generation, revision, self.native_command_sequence
                    ),
                    expected_revision: revision,
                    intent,
                };
                self.execute(&command, observed_now, Some(context.vault_generation))
                    .await?;
            }
            #[cfg(target_os = "android")]
            Request::NotificationResume { run_id, segment_id } => {
                self.follow_before_action().await?;
                let followed = self.followed_run().filter(|followed| {
                    followed.run_id == run_id
                        && followed.phase_id == segment_id
                        && followed.mode == FocusMode::ManualPause
                });
                if followed.is_some_and(|followed| followed.released) {
                    self.take_over_from_notification(
                        run_id,
                        FocusTakeoverStep::Resume,
                        observed_now,
                    )
                    .await?;
                    return Ok(self.projection.clone().into());
                }
                if let Some(followed) = followed {
                    let request = RemoteControlRequest {
                        target_device_id: followed.device_id.clone(),
                        run_id,
                        intent: FocusControlIntent::Resume,
                        seconds: None,
                        seen_updated_at_ms: followed.updated_at_ms,
                    };
                    self.send_control_request(request).await?;
                    return Ok(self.projection.clone().into());
                }
                let snapshot = self.projection.snapshot.as_ref().ok_or_else(|| {
                    error(
                        FocusErrorCode::Unavailable,
                        "Notification Resume has no current execution",
                    )
                })?;
                let displayed_phase = snapshot.mode == FocusMode::ManualPause
                    && snapshot.run.as_ref().is_some_and(|run| run.id == run_id)
                    && snapshot
                        .segment
                        .as_ref()
                        .is_some_and(|segment| segment.id == segment_id);
                if !displayed_phase {
                    return Err(error(
                        FocusErrorCode::StaleRevision,
                        "Notification Resume belongs to a superseded run, phase, or mode",
                    ));
                }
                let revision = snapshot.revision;
                self.execute_notification_action(FocusIntent::Resume, revision, observed_now)
                    .await?;
            }
            #[cfg(target_os = "android")]
            Request::NotificationReturn { run_id } => {
                self.follow_before_action().await?;
                let followed = self.followed_run().filter(|followed| {
                    followed.run_id == run_id
                        && (followed.mode == FocusMode::ReturnWait
                            || followed.phase != FocusPhase::Focus)
                });
                if followed.is_some_and(|followed| followed.released) {
                    self.take_over_from_notification(
                        run_id,
                        FocusTakeoverStep::SkipBreak,
                        observed_now,
                    )
                    .await?;
                    return Ok(self.projection.clone().into());
                }
                if let Some(followed) = followed {
                    let request = RemoteControlRequest {
                        target_device_id: followed.device_id.clone(),
                        run_id,
                        intent: FocusControlIntent::SkipBreak,
                        seconds: None,
                        seen_updated_at_ms: followed.updated_at_ms,
                    };
                    self.send_control_request(request).await?;
                    return Ok(self.projection.clone().into());
                }
                let now = observed_now?;
                // The break can end while the application is away, before its deadline is read.
                self.observe(FocusObservation::Deadline, now).await?;
                let snapshot = self.projection.snapshot.as_ref().ok_or_else(|| {
                    error(
                        FocusErrorCode::Unavailable,
                        "Notification return has no current execution",
                    )
                })?;
                let waits = snapshot.mode == FocusMode::ReturnWait
                    && snapshot.run.as_ref().is_some_and(|run| run.id == run_id);
                if !waits {
                    return Err(error(
                        FocusErrorCode::StaleRevision,
                        "Notification return belongs to a superseded run or to a phase that runs",
                    ));
                }
                let revision = snapshot.revision;
                self.execute_notification_action(FocusIntent::Advance, revision, Ok(now))
                    .await?;
            }
            #[cfg(desktop)]
            Request::Release => {
                self.observe(FocusObservation::Release, observed_now?)
                    .await?;
            }
            read @ (Request::Snapshot | Request::Resume { .. }) => {
                let now = observed_now?;
                // Calendar edits reconcile through the invalidation wake, so a presentation
                // read only reads; a resume reconciles because the vault may have changed.
                if matches!(read, Request::Resume { .. }) {
                    self.observe(FocusObservation::CalendarChanged, now).await?;
                }
                let pool = self.pool.as_ref().ok_or_else(|| {
                    error(FocusErrorCode::Unavailable, "Focus vault is unavailable")
                })?;
                self.projection.snapshot = Some(focus_read_execution_snapshot(pool, now).await?);
                self.verify_authority()?;
            }
            Request::Freeze { .. } => {}
            Request::CalendarEdit { .. }
            | Request::CalendarReview
            | Request::CalendarDismissUndo { .. } => {
                unreachable!("Calendar requests are dispatched before Focus execution")
            }
            Request::Subscribe { .. } | Request::Renew { .. } | Request::Unsubscribe { .. } => {
                unreachable!("presentation request handled before execution")
            }
            #[cfg(desktop)]
            Request::ReleaseWindow { .. } => {
                unreachable!("presentation request handled before execution")
            }
            #[cfg(not(target_os = "ios"))]
            Request::NotificationCopy(_) => {
                unreachable!("notification copy handled before execution")
            }
        }
        Ok(self.projection.clone().into())
    }

    /// Reads the runs of other devices when none is known. An action of a notification can
    /// arrive before the first tick of an application that just started.
    #[cfg(target_os = "android")]
    async fn follow_before_action(&mut self) -> Result<(), FocusExecutionError> {
        if self.followed.is_some() {
            return Ok(());
        }
        self.next_follow_ms = 0;
        let now = self.service.now_ms().map(|now| self.logical_now(now))?;
        for observation in self.follow_other_device().await {
            self.observe(observation, now).await?;
        }
        Ok(())
    }

    /// Continues here the run `run_id`, which the application of another device left open when
    /// it quit, for an action that the user pressed on an Android notification.
    #[cfg(target_os = "android")]
    async fn take_over_from_notification(
        &mut self,
        run_id: String,
        step: FocusTakeoverStep,
        observed_now: Result<i64, FocusExecutionError>,
    ) -> Result<(), FocusExecutionError> {
        let revision = self
            .projection
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.revision)
            .ok_or_else(|| {
                error(
                    FocusErrorCode::Unavailable,
                    "Notification action has no current execution",
                )
            })?;
        self.execute_notification_action(
            FocusIntent::TakeOver { run_id, step },
            revision,
            observed_now,
        )
        .await
    }

    /// Executes `intent` for an action that the user pressed on an Android notification, against
    /// the `revision` that the action was checked with.
    #[cfg(target_os = "android")]
    async fn execute_notification_action(
        &mut self,
        intent: FocusIntent,
        revision: i64,
        observed_now: Result<i64, FocusExecutionError>,
    ) -> Result<(), FocusExecutionError> {
        let generation = self.projection.vault_generation;
        self.native_command_sequence =
            self.native_command_sequence.checked_add(1).ok_or_else(|| {
                error(
                    FocusErrorCode::Unavailable,
                    "Native Focus command sequence is exhausted",
                )
            })?;
        let command = FocusCommand {
            command_id: format!(
                "android-notification-focus-{generation}-{revision}-{}",
                self.native_command_sequence
            ),
            expected_revision: revision,
            intent,
        };
        self.execute(&command, observed_now, Some(generation))
            .await
            .map(|_| ())
    }

    async fn ensure_context(&mut self, recover: bool) -> Result<(), FocusExecutionError> {
        if self.frozen() {
            return Err(error(FocusErrorCode::Unavailable, "Focus vault is frozen"));
        }
        let vault = self.service.state.vault.clone();
        let vault_id = self
            .service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || vault.vault_id())
            .await
            .map_err(|error| error.to_string())??;
        let attached =
            self.projection.vault_id.as_deref() == Some(&vault_id) && self.pool.is_some();
        if !attached {
            self.clear_effect_authority();
            self.recovered_vault = None;
            self.pool = None;
            self.idle_grace = clock::IdleGraceClock::default();
            self.detach_control();
            self.detach_follow();
            self.effects.freeze().await?;
            self.projection.vault_generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
            self.projection.vault_id = Some(vault_id.clone());
            self.projection.snapshot = None;
            #[cfg(desktop)]
            self.service.state.controls.send_replace(None);
            self.projection.error = None;
            self.subscriptions.publish(&self.projection);
            self.pool = Some(self.service.state.vault.connect().await?);
            self.verify_authority()?;
        }
        let generation = self.projection.vault_generation;
        if recover && self.recovered_vault.as_ref() != Some(&(vault_id.clone(), generation)) {
            let now = self.service.now_ms()?;
            let pool = self
                .pool
                .as_ref()
                .ok_or_else(|| error(FocusErrorCode::Unavailable, "Focus vault is unavailable"))?;
            self.projection.snapshot = Some(focus_read_execution_snapshot(pool, now).await?);
            self.observe(FocusObservation::Recover, now).await?;
            self.recovered_vault = Some((vault_id, generation));
        }
        if !attached {
            self.next_activity_ms = 0;
            self.next_heartbeat_ms = 0;
            self.heartbeat_date = None;
        }
        Ok(())
    }

    fn verify_authority(&self) -> Result<(), FocusExecutionError> {
        let vault_id = self.service.state.vault.vault_id()?;
        if self.projection.vault_id.as_deref() != Some(&vault_id) {
            return Err(error(
                FocusErrorCode::StaleGeneration,
                "Active vault changed during Focus execution",
            ));
        }
        Ok(())
    }

    /// The stable device id that keys this device's Focus activity row, read once per owner.
    fn device_id(&mut self) -> Result<String, String> {
        if let Some(device_id) = &self.device_id {
            return Ok(device_id.clone());
        }
        let device_id = self
            .service
            .state
            .vault
            .device_id()
            .map_err(|error| format!("Read the Focus device identity: {error}"))?;
        self.device_id = Some(device_id.clone());
        Ok(device_id)
    }

    fn logical_now(&self, observed_at_ms: i64) -> i64 {
        observed_at_ms.max(
            self.projection
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.observed_at_ms)
                .unwrap_or(0),
        )
    }

    fn refresh_foreground(&mut self) {
        self.foreground = self.service.state.foreground.borrow().foreground;
    }

    /// Record whether Calendar holds a current commitment. One that just became current
    /// is probed for automatic admission on the next tick instead of after the retry interval.
    fn note_calendar_commitment(&mut self, present: bool) {
        if present && !self.calendar_commitment {
            self.next_activity_ms = 0;
        }
        self.calendar_commitment = present;
    }

    fn freeze_requested(&self) -> bool {
        self.service.state.lifecycle.is_revoked()
    }

    fn next_delay(&self) -> Duration {
        self.execution_delay()
    }

    fn execution_delay(&self) -> Duration {
        let Ok(now) = self.service.now_ms() else {
            return Duration::from_millis(ERROR_RETRY_INTERVAL_MS as u64);
        };
        if self.frozen() || self.freeze_requested() {
            return if self.access.resume_revision().is_some() {
                Duration::from_millis(ERROR_RETRY_INTERVAL_MS as u64)
            } else {
                Duration::from_secs(60 * 60)
            };
        }
        if let Some(retry) = self.next_retry_ms.filter(|retry| *retry > now) {
            return Duration::from_millis(retry.saturating_sub(now) as u64);
        }
        if self.pool.is_none() {
            return Duration::from_millis(ERROR_RETRY_INTERVAL_MS as u64);
        }
        let running = self
            .projection
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mode == FocusMode::Running);
        let mut next = self.next_boundary_ms.unwrap_or(i64::MAX);
        next = next
            .min(self.next_heartbeat_ms)
            .min(self.next_activity_ms)
            .min(self.next_control_ms)
            .min(self.next_follow_ms);
        if let Some(snapshot) = &self.projection.snapshot {
            next = next.min(snapshot.phase_deadline_ms.unwrap_or(i64::MAX));
            if let Some(run) = snapshot
                .run
                .as_ref()
                .filter(|run| run.ended_at_ms.is_none())
            {
                next = next.min(run.planned_end_ms);
            }
        }
        if running {
            next = next.min(now + ACTIVE_TICK_INTERVAL_MS);
        } else if self
            .projection
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mode == FocusMode::ManualPause)
        {
            next = next.min(now.saturating_add(PAUSED_PRESENTATION_INTERVAL_MS));
        }
        let delay = Duration::from_millis(next.saturating_sub(now).clamp(1, 60_000) as u64);
        self.idle_grace
            .remaining(Instant::now())
            .map_or(delay, |grace| delay.min(grace))
    }

    async fn tick(&mut self, calendar_dirty: bool) -> Result<(), FocusExecutionError> {
        if self.frozen() {
            if let Some(revision) = self.access.resume_revision()
                && self.effects.is_quiescent()
                && self.service.state.lifecycle.complete_resume(revision)
            {
                self.access = VaultAttachment::Attached;
            } else {
                return Ok(());
            }
        }
        if self.freeze_requested() {
            return Ok(());
        }
        if calendar_dirty {
            self.effects.invalidate_preferences();
            self.next_control_ms = 0;
            self.next_follow_ms = 0;
        }
        self.ensure_context(true).await?;
        let wall_now = self.service.now_ms()?;
        let now = self.logical_now(wall_now);
        let current_clock = clock::ClockObservation {
            wall_ms: wall_now,
            monotonic: self.service.state.clock.monotonic(),
        };
        let discontinuity = self
            .last_clock
            .as_ref()
            .and_then(|previous| clock::discontinuity(previous, &current_clock));
        self.last_clock = Some(current_clock);
        if let Some((start, end)) = discontinuity.filter(|_| {
            platform() == FocusPlatform::Desktop
                && self
                    .projection
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.mode == FocusMode::Running)
        }) {
            self.observe(
                FocusObservation::Suspend {
                    started_at_ms: start,
                    returned_at_ms: end,
                },
                now.max(end),
            )
            .await?;
        }
        let today =
            ganbaru_civil_time::instant_to_local(now, &ganbaru_civil_time::system_zone()?)?.date();
        let mut heartbeat_due = now >= self.next_heartbeat_ms;
        if heartbeat_due
            && !clock::heartbeat_needs_write(
                self.projection.snapshot.as_ref(),
                self.heartbeat_date,
                today,
            )
        {
            heartbeat_due = false;
            self.next_heartbeat_ms = now + HEARTBEAT_INTERVAL_MS;
        }
        if calendar_dirty
            || self
                .next_boundary_ms
                .is_some_and(|boundary| now >= boundary)
        {
            // A heartbeat reconciles Calendar as well, so a due heartbeat replaces the
            // separate Calendar observation instead of opening a second transaction.
            if heartbeat_due {
                self.observe(FocusObservation::Heartbeat, now).await?;
                self.next_heartbeat_ms = now + HEARTBEAT_INTERVAL_MS;
                self.heartbeat_date = Some(today);
                heartbeat_due = false;
            } else {
                self.observe(FocusObservation::CalendarChanged, now).await?;
            }
        }
        let due = self.projection.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .run
                .as_ref()
                .is_some_and(|run| run.ended_at_ms.is_none() && now >= run.planned_end_ms)
                || snapshot
                    .phase_deadline_ms
                    .is_some_and(|deadline| now >= deadline)
        });
        if due {
            self.observe(FocusObservation::Deadline, now).await?;
        }
        // A due phase change comes first, because a request must match the state it leaves.
        self.follow_control().await;
        for observation in self.follow_other_device().await {
            self.observe(observation, now).await?;
        }
        if let Some(observation) = self.projection.snapshot.as_ref().and_then(|snapshot| {
            self.idle_grace.elapsed_observation(
                self.projection.vault_generation,
                snapshot,
                Instant::now(),
            )
        }) {
            self.observe(observation, self.service.now_ms()?).await?;
        }
        if heartbeat_due {
            self.observe(FocusObservation::Heartbeat, now).await?;
            self.next_heartbeat_ms = now + HEARTBEAT_INTERVAL_MS;
            self.heartbeat_date = Some(today);
        }
        if now >= self.next_activity_ms {
            let active = self.projection.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot
                    .run
                    .as_ref()
                    .is_some_and(|run| run.ended_at_ms.is_none())
            });
            // Automatic admission ignores activity without a current commitment, unless
            // another device runs a session that presence here takes over. Calendar state
            // reconciles through its own wakes and the date heartbeat.
            if !active && !self.calendar_commitment && !self.has_peer_runs() {
                self.next_activity_ms = now + ACTIVITY_RETRY_INTERVAL_MS;
                self.deliver_effects(now);
                return Ok(());
            }
            let activity = self.read_activity().await?;
            self.observe(
                if active {
                    FocusObservation::Activity(activity)
                } else {
                    FocusObservation::AutomaticAdmission(activity)
                },
                self.service.now_ms()?,
            )
            .await?;
            self.next_activity_ms = now + ACTIVITY_RETRY_INTERVAL_MS;
        }
        self.deliver_effects(now);
        Ok(())
    }

    #[cfg(desktop)]
    async fn read_activity(&self) -> Result<FocusActivityObservation, FocusExecutionError> {
        let service = self.service.clone();
        self.service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || {
                let observed_at_ms = service.now_ms()?;
                let status = service.state.surroundings.read_presence();
                Ok(FocusActivityObservation {
                    observed_at_ms,
                    idle_ms: status.idle_ms.and_then(|value| i64::try_from(value).ok()),
                    webcam_in_use: status.webcam_in_use,
                })
            })
            .await
            .map_err(|error| error.to_string())?
    }

    #[cfg(mobile)]
    async fn read_activity(&self) -> Result<FocusActivityObservation, FocusExecutionError> {
        Ok(FocusActivityObservation {
            observed_at_ms: self.service.now_ms()?,
            idle_ms: None,
            webcam_in_use: false,
        })
    }

    #[cfg(target_os = "android")]
    async fn attach_platform_lifecycle(&self) -> Result<(), FocusExecutionError> {
        let service = self.service.clone();
        self.service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || service.state.surroundings.attach_lifecycle(&service))
            .await
            .map_err(|error| error.to_string())??;
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    async fn attach_platform_lifecycle(&self) -> Result<(), FocusExecutionError> {
        Ok(())
    }
}
