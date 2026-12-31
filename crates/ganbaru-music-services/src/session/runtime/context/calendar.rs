//! Desktop Calendar soundtrack boundaries run independently of mounted views.
//!
//! The Calendar check sleeps between known boundaries. With no Calendar soundtrack assignment in
//! the vault it reads once, releases whatever an event still owns, and then sleeps until a wake:
//! a Calendar or assignment change, a Focus lease starting or ending, or the wall clock jumping.
//! With assignments it wakes at the next occurrence boundary, at the latest at local midnight.

use super::*;
use ganbaru_calendar::reads::native_window::{self, NativeCalendarWindow, WindowPurpose};
use ganbaru_calendar::recurrence::canonical::Window;
use ganbaru_civil_time as civil_time;
use std::time::Instant;

const CALENDAR_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const CALENDAR_EXPANSION_TIMEOUT: Duration = Duration::from_secs(10);
static CALENDAR_WORKER_GATE: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Semaphore::new(1)));

/// Whether the vault holds a Calendar soundtrack assignment, known only after one read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssignmentPresence {
    Unknown,
    Absent,
    Present,
}

/// When the next Calendar soundtrack check runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalendarWake {
    /// At the monotonic deadline or the wall-clock instant, whichever comes first, so a
    /// suspend that stalls the monotonic clock still wakes at the boundary.
    At { instant: Instant, wall_ms: i64 },
    /// Only on an explicit wake: nothing in the vault can start or end a Calendar soundtrack.
    Settled,
}

pub(in super::super) struct CalendarActivationState {
    key: Option<String>,
    wake: CalendarWake,
    /// The wall clock at the last check, so a jump backwards wakes the check too.
    observed_wall_ms: i64,
    presence: AssignmentPresence,
    /// Whether a Focus lease existed at the last check; its start or end wakes the check.
    focus_leased: bool,
}

impl Default for CalendarActivationState {
    fn default() -> Self {
        Self {
            key: None,
            wake: CalendarWake::At {
                instant: Instant::now(),
                wall_ms: i64::MIN,
            },
            observed_wall_ms: i64::MIN,
            presence: AssignmentPresence::Unknown,
            focus_leased: false,
        }
    }
}

impl CalendarActivationState {
    pub(in super::super) fn admit_context_load(&mut self) -> bool {
        if !self.due(now_ms()) {
            return false;
        }
        self.schedule(CALENDAR_REFRESH_INTERVAL, now_ms());
        true
    }

    /// Wakes the next check while keeping the current activation, so an unchanged event never
    /// restarts. The assignment presence is read again, since the change may have added one.
    pub(in super::super) fn poll_now(&mut self) {
        self.wake = CalendarWake::At {
            instant: Instant::now(),
            wall_ms: i64::MIN,
        };
        self.presence = AssignmentPresence::Unknown;
    }

    pub(in super::super) fn retry(&mut self) {
        self.key = None;
        self.poll_now();
    }

    /// Whether the check is due at wall-clock `now`, recording `now` for jump detection.
    fn due(&mut self, now: i64) -> bool {
        let jumped_back = now < self.observed_wall_ms;
        self.observed_wall_ms = now;
        jumped_back
            || match self.wake {
                CalendarWake::At { instant, wall_ms } => {
                    Instant::now() >= instant || now >= wall_ms
                }
                CalendarWake::Settled => false,
            }
    }

    fn schedule(&mut self, delay: Duration, now: i64) {
        let millis = i64::try_from(delay.as_millis()).unwrap_or(i64::MAX);
        self.wake = CalendarWake::At {
            instant: Instant::now() + delay,
            wall_ms: now.saturating_add(millis),
        };
    }

    /// Records whether a Focus lease exists and wakes the check when that changed.
    fn observe_focus(&mut self, leased: bool) {
        if leased != self.focus_leased {
            self.focus_leased = leased;
            self.poll_now();
        }
    }
}

impl Owner {
    pub(in super::super) async fn reconcile_calendar_assignment(
        &mut self,
        action: Option<(&str, &str)>,
    ) -> MusicLibraryResult<()> {
        self.calendar.observe_focus(self.focus.is_some());
        let captured_now = now_ms();
        if self.followed.is_some()
            || !self.calendar.due(captured_now)
            || self.state.owner == SessionOwner::Review
        {
            return Ok(());
        }
        // A failed check retries on the short interval; a settled one schedules its own wake.
        self.calendar
            .schedule(CALENDAR_REFRESH_INTERVAL, captured_now);
        // Resolve the local day before taking the shared write connection.
        let window = tokio::task::spawn_blocking(move || {
            let zone = civil_time::system_zone()?;
            let date = civil_time::instant_to_local(captured_now, &zone)?
                .date()
                .to_string();
            Window::new(&date, &date, &zone)
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("capture soundtrack day", error))?
        .map_err(|error| MusicLibraryError::runtime("resolve soundtrack timezone", error))?;
        // Most polls change nothing. Decide that from a released read snapshot so the
        // periodic check neither takes the vault write permit nor holds SQLite's write lock.
        if action.is_none() && !self.calendar_change_pending(&window, captured_now).await? {
            return Ok(());
        }
        let permit = self.write_permit().await?;
        let pool = self.pool.as_ref().expect("initialized music pool").clone();
        let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await.map_err(|error| {
            MusicLibraryError::database("begin Calendar soundtrack decision", error)
        })?;
        let open_focus: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pomodoro_runs WHERE ended_at IS NULL)")
                .fetch_one(&mut *transaction)
                .await
                .map_err(|error| {
                    MusicLibraryError::database("read soundtrack Focus priority", error)
                })?;
        if open_focus {
            self.calendar.key = None;
            if action.is_some() {
                return Err(MusicLibraryError::conflict(
                    "Focus superseded the Calendar soundtrack retry",
                ));
            }
            return Ok(());
        }
        let source = native_window::read(&mut transaction, &window, WindowPurpose::Music, false)
            .await
            .map_err(|error| {
                MusicLibraryError::runtime("read Calendar soundtrack window", error)
            })?;
        let projected = expand(source, window).await?;
        let (activation, boundary) = select(&projected, captured_now)?;
        self.accept_calendar_poll(boundary)?;
        let Some(activation) = activation else {
            self.calendar.key = None;
            // With no Focus run or Calendar event active, Music stays with the listener and a
            // soundscape that a phase or event started ends.
            let released_soundscape =
                super::super::context_soundscape::release_automatic(&mut transaction).await?;
            let released_music = (self.state.owner == SessionOwner::CalendarEvent
                && self.state.context.is_some())
            .then(|| {
                let mut next = self.state.clone();
                next.context = None;
                next.owner = SessionOwner::Manual;
                let transition = next.apply(SessionIntent::Refresh, now_ms());
                (next, transition)
            });
            if released_soundscape.is_none() && released_music.is_none() {
                return Ok(());
            }
            if let Some((next, transition)) = &released_music {
                persistence::commit_in_transaction(
                    &mut transaction,
                    &self.device_id,
                    next,
                    transition,
                    action,
                    now_ms(),
                )
                .await?;
            }
            transaction.commit().await.map_err(|error| {
                MusicLibraryError::database("release ended Calendar soundtrack", error)
            })?;
            if let Some((next, transition)) = released_music {
                self.install(next, transition).await?;
            }
            if let Some(version) = released_soundscape {
                self.silence_released_soundscape(version).await?;
            }
            return Ok(());
        };
        if self.calendar.key.as_deref() == Some(&activation.key) {
            return Ok(());
        }
        let key = activation.key.clone();
        if !self
            .apply_context_assignment(activation, transaction, permit, action)
            .await?
        {
            return Ok(());
        }
        // Mark only successful acceptance; explicit failures retry on the bounded poll.
        self.calendar.key = Some(key);
        Ok(())
    }

    /// Report whether the locked decision could change the session.
    ///
    /// The snapshot is advisory: a pending change is decided again under the write
    /// permit and an immediate transaction, so a concurrent edit is never committed
    /// from this read.
    async fn calendar_change_pending(
        &mut self,
        window: &Window,
        now: i64,
    ) -> MusicLibraryResult<bool> {
        let pool = self.pool.as_ref().expect("initialized music pool").clone();
        if self.calendar.presence == AssignmentPresence::Unknown {
            self.calendar.presence = if assignment_exists(&pool).await? {
                AssignmentPresence::Present
            } else {
                AssignmentPresence::Absent
            };
        }
        // An open Focus run owns Music; the check keeps the short interval to notice its end.
        let Some((source, automatic_soundscape)) = read_snapshot(&pool, window).await? else {
            self.calendar.key = None;
            return Ok(false);
        };
        let projected = expand(source, window.clone()).await?;
        let (activation, boundary) = select(&projected, now)?;
        let pending = match &activation {
            Some(activation) => self.calendar.key.as_deref() != Some(&activation.key),
            None => {
                automatic_soundscape
                    || (self.state.owner == SessionOwner::CalendarEvent
                        && self.state.context.is_some())
            }
        };
        if !pending {
            if activation.is_none() {
                self.calendar.key = None;
            }
            self.accept_calendar_poll(boundary)?;
            self.calendar.wake = settled_wake(
                self.calendar.presence,
                boundary,
                window.end_exclusive_ms,
                now_ms(),
            );
        }
        Ok(pending)
    }

    /// Clear a recovered Calendar failure and schedule the next poll before a known boundary.
    fn accept_calendar_poll(&mut self, boundary: Option<i64>) -> MusicLibraryResult<()> {
        if matches!(
            self.state.context_error,
            Some(super::super::super::policy::ContextFailure::Calendar(_))
        ) {
            self.state.context_error = None;
            self.publish(false)?;
        }
        if let Some(boundary) = boundary {
            let remaining = boundary.saturating_sub(now_ms()).max(1) as u64;
            self.calendar.schedule(
                CALENDAR_REFRESH_INTERVAL.min(Duration::from_millis(remaining)),
                now_ms(),
            );
        }
        Ok(())
    }
}

/// The wake after a check that found nothing to change: none without an assignment, since only
/// an explicit wake can make a Calendar soundtrack start, and otherwise the next occurrence
/// boundary, at the latest the local midnight that ends the checked day.
fn settled_wake(
    presence: AssignmentPresence,
    boundary: Option<i64>,
    midnight_ms: i64,
    now: i64,
) -> CalendarWake {
    let Some(wall_ms) = settled_wall_wake(presence, boundary, midnight_ms) else {
        return CalendarWake::Settled;
    };
    let remaining = u64::try_from(wall_ms.saturating_sub(now).max(1)).unwrap_or(1);
    CalendarWake::At {
        instant: Instant::now() + Duration::from_millis(remaining),
        wall_ms,
    }
}

/// The wall-clock instant of the check after one that found nothing to change, or `None` when only
/// an explicit wake runs it again.
fn settled_wall_wake(
    presence: AssignmentPresence,
    boundary: Option<i64>,
    midnight_ms: i64,
) -> Option<i64> {
    (presence != AssignmentPresence::Absent)
        .then(|| boundary.map_or(midnight_ms, |boundary| boundary.min(midnight_ms)))
}

/// What one periodic Calendar soundtrack check that changes nothing did and when the next runs.
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub struct QuietCheck {
    /// Whether the vault holds a Calendar soundtrack assignment.
    pub assignments: bool,
    /// The wall-clock instant of the next check, or `None` when it waits for an explicit wake.
    pub next_wall_ms: Option<i64>,
}

/// The vault reads of one periodic check of [`Owner::reconcile_calendar_assignment`] at `now`, in
/// the order it makes them, for a check that finds nothing to change. `assignments` is the
/// presence an earlier check read, which the check reads again when it is `None`. Fails when the
/// check would change the session, which takes the owner's write path instead.
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub async fn quiet_check_vault_work(
    pool: &SqlitePool,
    window: &Window,
    assignments: Option<bool>,
    now: i64,
) -> MusicLibraryResult<QuietCheck> {
    let assignments = match assignments {
        Some(known) => known,
        None => assignment_exists(pool).await?,
    };
    let presence = if assignments {
        AssignmentPresence::Present
    } else {
        AssignmentPresence::Absent
    };
    let refresh_ms = i64::try_from(CALENDAR_REFRESH_INTERVAL.as_millis()).unwrap_or(i64::MAX);
    let Some((source, automatic_soundscape)) = read_snapshot(pool, window).await? else {
        return Ok(QuietCheck {
            assignments,
            next_wall_ms: Some(now.saturating_add(refresh_ms)),
        });
    };
    let projected = expand(source, window.clone()).await?;
    let (activation, boundary) = select(&projected, now)?;
    if activation.is_some() || automatic_soundscape {
        return Err(MusicLibraryError::conflict(
            "the Calendar soundtrack check has a change to make",
        ));
    }
    Ok(QuietCheck {
        assignments,
        next_wall_ms: settled_wall_wake(presence, boundary, window.end_exclusive_ms),
    })
}

/// Whether any Calendar event or work environment carries a soundtrack that chooses something,
/// the rows [`super::resolve_assignment`] can resolve for a Calendar activation.
async fn assignment_exists(pool: &SqlitePool) -> MusicLibraryResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM music_context_assignments
         WHERE owner_kind IN ('event-override', 'event-snapshot', 'work-environment')
           AND (behavior != 'inherit' OR soundscape_behavior != 'inherit'))",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| MusicLibraryError::database("read Calendar soundtrack presence", error))
}

/// The released read snapshot of one periodic Calendar soundtrack poll: the day's Calendar
/// source and whether an automatic soundscape plays, or `None` while a Focus run is open,
/// which owns Music instead. The connection is released before the caller expands the source.
pub async fn read_snapshot(
    pool: &SqlitePool,
    window: &Window,
) -> MusicLibraryResult<Option<(native_window::WindowSource, bool)>> {
    let mut transaction = pool.begin().await.map_err(|error| {
        MusicLibraryError::database("begin Calendar soundtrack snapshot", error)
    })?;
    let open_focus: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pomodoro_runs WHERE ended_at IS NULL)")
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| {
                MusicLibraryError::database("read soundtrack Focus priority", error)
            })?;
    if open_focus {
        return Ok(None);
    }
    let source = native_window::read(&mut transaction, window, WindowPurpose::Music, false)
        .await
        .map_err(|error| MusicLibraryError::runtime("read Calendar soundtrack window", error))?;
    let automatic_soundscape =
        super::super::context_soundscape::automatic_playing(&mut transaction).await?;
    Ok(Some((source, automatic_soundscape)))
}

/// Expand one Calendar source on a bounded worker that must drain before the next expansion.
async fn expand(
    source: native_window::WindowSource,
    window: Window,
) -> MusicLibraryResult<NativeCalendarWindow> {
    let worker_permit = CALENDAR_WORKER_GATE
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            MusicLibraryError::conflict(
                "An earlier Calendar soundtrack expansion is still draining",
            )
        })?;
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = worker_permit;
        source.expand(&window)
    });
    tokio::time::timeout(CALENDAR_EXPANSION_TIMEOUT, worker)
        .await
        .map_err(|_| {
            MusicLibraryError::runtime(
                "Calendar soundtrack expansion",
                "native worker timed out; it must drain before another expansion",
            )
        })?
        .map_err(|error| MusicLibraryError::runtime("expand Calendar soundtrack window", error))?
        .map_err(|error| {
            MusicLibraryError::runtime("resolve Calendar soundtrack occurrences", error)
        })
}

/// Choose a deterministic timed winner and the next known boundary in canonical instants.
fn select(
    window: &NativeCalendarWindow,
    now: i64,
) -> MusicLibraryResult<(Option<ContextActivation>, Option<i64>)> {
    let mut winner: Option<(
        &ganbaru_calendar::reads::DbCalendarEventRow,
        &native_window::NativeOccurrence,
        i64,
        i64,
    )> = None;
    let mut boundary: Option<i64> = None;
    let events: BTreeMap<_, _> = window
        .events
        .iter()
        .map(|event| (event.id.as_str(), event))
        .collect();
    for occurrence in &window.occurrences {
        let Some(event) = events.get(occurrence.template_id.as_str()).copied() else {
            return Err(MusicLibraryError::conflict(
                "Calendar soundtrack occurrence has no canonical source",
            ));
        };
        if event.all_day != 0 || event.rhythm_kind.is_some() || event.status == "cancelled" {
            continue;
        }
        let instant = |label: &str| {
            chrono::DateTime::parse_from_rfc3339(label)
                .map(|value| value.timestamp_millis())
                .map_err(|error| {
                    MusicLibraryError::runtime("parse canonical soundtrack instant", error)
                })
        };
        let start = instant(&occurrence.start_time)?;
        let end = instant(&occurrence.end_time)?;
        for value in [start, end] {
            if value > now {
                boundary = Some(boundary.map_or(value, |prior| prior.min(value)));
            }
        }
        if now < start || now >= end {
            continue;
        }
        let replaces = winner
            .as_ref()
            .is_none_or(|(prior, prior_occurrence, _, prior_end)| {
                (end, &event.created_at, &occurrence.id)
                    < (*prior_end, &prior.created_at, &prior_occurrence.id)
            });
        if replaces {
            winner = Some((event, occurrence, start, end));
        }
    }
    Ok((
        winner.map(|(event, occurrence, start_ms, end_ms)| ContextActivation {
            event_id: event.id.clone(),
            event_title: occurrence
                .override_id
                .as_ref()
                .and_then(|id| window.overrides.iter().find(|row| &row.id == id))
                .and_then(|row| row.title.clone())
                .unwrap_or_else(|| event.title.clone()),
            key: format!("calendar:{}:{}", occurrence.id, occurrence.start_time),
            phase: MusicActivityPhase::Focus,
            authority: AssignmentAuthority::Calendar { start_ms, end_ms },
        }),
        boundary,
    ))
}

#[cfg(test)]
mod tests;
