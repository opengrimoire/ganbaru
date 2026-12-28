//! A Focus owner for tests: surroundings that record what they receive, and an event to focus on.

use crate::{
    CompletionSound, Delivery, FocusClock, FocusCommandResult, FocusHost, FocusNativeContext,
    FocusNeighbors, FocusRequest, FocusService, FocusSound, FocusSurface, FocusSurroundings,
    NativeFocusAlert, Presence, SoundEnd,
};
use chrono::{DateTime, NaiveDate, SecondsFormat};
use ganbaru_calendar::events::scope::DeviceDate;
use ganbaru_pomodoro::{
    CommittedFocusEffect, FocusCommand, FocusExecutionError, FocusExecutionSnapshot, FocusIntent,
    FocusMode, FocusPhase, FollowedFocusRun,
};
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::preferences::{Preferences, PreferencesState};
use sqlx::SqlitePool;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// The longest step of [`pass`]. A running phase takes a gap of 15 seconds as a suspended device,
/// so the owner may miss a step on a busy machine.
const CLOCK_STEP: Duration = Duration::from_secs(5);
/// A little more than the interval at which a running owner looks at its clock.
const CLOCK_WAIT: Duration = Duration::from_millis(1_100);

/// Everything a recording host received from the owner, in order.
#[derive(Clone, Default)]
pub struct Received {
    /// The effects that Music follows.
    pub music: Vec<CommittedFocusEffect>,
    /// Each run of another device that Music follows, where `None` ends it.
    pub followed_music: Vec<Option<FollowedFocusRun>>,
    /// The effects that the blocking rules follow.
    pub rules: Vec<CommittedFocusEffect>,
    /// The mode and phase of each shown status.
    pub status: Vec<(FocusMode, Option<FocusPhase>)>,
    /// Each change of what covers the screens, where `None` uncovers them.
    pub surfaces: Vec<Option<FocusSurface>>,
    pub sounds: Vec<FocusSound>,
    pub alerts: usize,
}

/// Surroundings without windows, sound, or idle detection, and neighbors that only record. The
/// user counts as present.
#[derive(Clone, Default)]
pub struct RecordingSurroundings(Arc<Mutex<Received>>);

impl RecordingSurroundings {
    /// What the owner delivered until now.
    pub fn received(&self) -> Received {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Received> {
        self.0.lock().expect("recorded Focus deliveries")
    }
}

struct UtcDate;

impl DeviceDate for UtcDate {
    fn local_date(&self, epoch_ms: i64) -> Result<NaiveDate, String> {
        DateTime::from_timestamp_millis(epoch_ms)
            .map(|instant| instant.date_naive())
            .ok_or_else(|| "The instant is outside the calendar".to_owned())
    }
}

impl FocusSurroundings for RecordingSurroundings {
    fn device_date(&self) -> Arc<dyn DeviceDate> {
        Arc::new(UtcDate)
    }

    fn read_presence(&self) -> Presence {
        Presence {
            idle_ms: Some(0),
            webcam_in_use: false,
        }
    }

    fn show_surface(
        &self,
        surface: FocusSurface,
        _scope: (u64, i64),
        _block_system_shortcuts: bool,
    ) -> Result<(), String> {
        self.lock().surfaces.push(Some(surface));
        Ok(())
    }

    fn close_surface(&self) {
        self.lock().surfaces.push(None);
    }

    fn play_sound(&self, sound: FocusSound) {
        self.lock().sounds.push(sound);
    }

    fn show_status<'a>(
        &'a self,
        _generation: u64,
        snapshot: &'a FocusExecutionSnapshot,
        _now_ms: i64,
    ) -> Delivery<'a> {
        self.lock().status.push((
            snapshot.mode.kind(),
            snapshot.segment.as_ref().map(|segment| segment.phase),
        ));
        Box::pin(std::future::ready(Ok(())))
    }

    fn show_alert(
        &self,
        _context: FocusNativeContext,
        _alert: NativeFocusAlert,
    ) -> Result<(), String> {
        self.lock().alerts += 1;
        Ok(())
    }

    fn play_completion_sound(
        &self,
        sound: FocusSound,
        _scope: (u64, i64),
        _expires_at: Instant,
    ) -> Result<SoundEnd, String> {
        self.lock().sounds.push(sound);
        let (ended, end) = oneshot::channel();
        let _ = ended.send(Ok(()));
        Ok(end)
    }
}

impl FocusNeighbors for RecordingSurroundings {
    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String> {
        self.lock().music.push(effect);
        Ok(())
    }

    fn follow_music(&self, followed: Option<&FollowedFocusRun>) -> Result<(), String> {
        self.lock().followed_music.push(followed.cloned());
        Ok(())
    }

    fn publish_rules(&self, effect: CommittedFocusEffect, _now_ms: i64) -> Delivery<'_> {
        self.lock().rules.push(effect);
        Box::pin(std::future::ready(Ok(())))
    }

    fn follow_phase(&self, _snapshot: &FocusExecutionSnapshot) {}

    fn play_completion(&self, scope: (u64, i64), sound: CompletionSound) -> Delivery<'_> {
        Box::pin(std::future::ready(sound(scope, Instant::now()).map(drop)))
    }
}

/// Starts a Focus owner on `vault`. `surroundings` receives its deliveries, and `clock` dates
/// them.
pub fn start(
    vault: VaultAccess,
    surroundings: &RecordingSurroundings,
    clock: FocusClock,
) -> FocusService {
    let preferences = Preferences::new(vault.clone(), Arc::new(PreferencesState::default()));
    let (service, owner) = FocusService::new(FocusHost {
        vault,
        preferences,
        surroundings: Arc::new(surroundings.clone()),
        neighbors: Arc::new(surroundings.clone()),
        clock,
    });
    owner.start();
    service
}

/// Adds an event that began a minute before `now_ms` and lasts one hour, with one minute of
/// focus and one minute of break in turn.
pub async fn seed_short_rhythm_event(
    pool: &SqlitePool,
    event_id: &str,
    now_ms: i64,
) -> Result<(), sqlx::Error> {
    const MINUTE_MS: i64 = 60_000;
    let instant = |epoch_ms: i64| {
        DateTime::from_timestamp_millis(epoch_ms)
            .expect("an instant inside the calendar")
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    };
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO calendar_events (id, title, start_time, end_time) VALUES (?, 'Focus', ?, ?)",
    )
    .bind(event_id)
    .bind(instant(now_ms - MINUTE_MS))
    .bind(instant(now_ms + 59 * MINUTE_MS))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_configs
            (event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
         VALUES (?, 'count', 'custom', NULL, NULL)",
    )
    .bind(event_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_config_count_rhythms
            (event_id, focus_duration_minutes, short_break_minutes, long_break_minutes,
             long_break_after_focus_count)
         VALUES (?, 1, 1, 1, 4)",
    )
    .bind(event_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Runs one user command against the state that the owner shows now.
pub async fn command(
    service: &FocusService,
    command_id: &str,
    intent: FocusIntent,
) -> Result<FocusCommandResult, FocusExecutionError> {
    let projection = service.snapshot().await?;
    service
        .command(FocusRequest {
            vault_id: projection.vault_id.unwrap_or_default(),
            vault_generation: projection.vault_generation,
            command: FocusCommand {
                command_id: command_id.to_owned(),
                expected_revision: projection.snapshot.map_or(0, |snapshot| snapshot.revision),
                intent,
            },
        })
        .await
}

/// Lets `duration` pass on `clock` in steps that a running owner follows.
pub async fn pass(clock: &FocusClock, duration: Duration) {
    let mut left = duration;
    while !left.is_zero() {
        let step = left.min(CLOCK_STEP);
        clock.advance(step);
        left -= step;
        tokio::time::sleep(CLOCK_WAIT).await;
    }
}

#[cfg(test)]
mod tests;
