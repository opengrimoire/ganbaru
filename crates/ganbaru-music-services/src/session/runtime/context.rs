//! Soundtrack activation uses canonical Calendar geometry or a committed Focus effect.

use super::*;
use ganbaru_music::assignments::{MusicActivityPhase, MusicAssignmentBehavior};
use ganbaru_pomodoro::CommittedFocusEffect;
use sqlx::{Sqlite, Transaction};

const MAX_CONTEXT_REFERENCE_BYTES: i64 = 200;

#[derive(Debug, sqlx::FromRow)]
struct AssignmentRow {
    source: String,
    behavior: String,
    playlist_id: Option<String>,
    soundscape_behavior: String,
    soundscape_preset_id: Option<String>,
}

/// Resolves music and soundscape independently: each takes the most specific layer
/// (event override, work environment, then project snapshot) that does not inherit it. The
/// source names the layer that chose the music, or the sound when no layer chose music.
async fn resolve_assignment(
    connection: &mut sqlx::SqliteConnection,
    event_id: &str,
    phase: MusicActivityPhase,
) -> MusicLibraryResult<Option<AssignmentRow>> {
    let oversized: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM music_context_assignments
         WHERE phase = ? AND (
           (owner_id = ? AND owner_kind IN ('event-override', 'event-snapshot'))
           OR (owner_kind = 'work-environment' AND owner_id =
             (SELECT environment_id FROM calendar_events WHERE id = ?)))
         AND (length(CAST(playlist_id AS BLOB)) > ?
           OR length(CAST(soundscape_preset_id AS BLOB)) > ?))",
    )
    .bind(phase.as_ref())
    .bind(event_id)
    .bind(event_id)
    .bind(MAX_CONTEXT_REFERENCE_BYTES)
    .bind(MAX_CONTEXT_REFERENCE_BYTES)
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| MusicLibraryError::database("admit soundtrack references", error))?;
    if oversized {
        return Err(MusicLibraryError::validation(
            "assignment",
            "a soundtrack reference exceeds its size limit",
        ));
    }
    let layers: Vec<AssignmentRow> = sqlx::query_as(
        "SELECT owner_kind AS source, behavior, playlist_id, soundscape_behavior, soundscape_preset_id
         FROM music_context_assignments
         WHERE phase = ? AND (behavior != 'inherit' OR soundscape_behavior != 'inherit') AND (
           (owner_id = ? AND owner_kind IN ('event-override', 'event-snapshot'))
           OR (owner_kind = 'work-environment' AND owner_id =
             (SELECT environment_id FROM calendar_events WHERE id = ?)))
         ORDER BY CASE owner_kind WHEN 'event-override' THEN 0
           WHEN 'work-environment' THEN 1 ELSE 2 END",
    )
    .bind(phase.as_ref())
    .bind(event_id)
    .bind(event_id)
    .fetch_all(connection)
    .await
    .map_err(|error| MusicLibraryError::database("resolve accepted soundtrack", error))?;
    let inherit = MusicAssignmentBehavior::Inherit.as_ref();
    let music = layers.iter().find(|layer| layer.behavior != inherit);
    let sound = layers
        .iter()
        .find(|layer| layer.soundscape_behavior != inherit);
    let Some(source) = music.or(sound) else {
        return Ok(None);
    };
    Ok(Some(AssignmentRow {
        source: source.source.clone(),
        behavior: music.map_or_else(|| inherit.into(), |layer| layer.behavior.clone()),
        playlist_id: music.and_then(|layer| layer.playlist_id.clone()),
        soundscape_behavior: sound
            .map_or_else(|| inherit.into(), |layer| layer.soundscape_behavior.clone()),
        soundscape_preset_id: sound.and_then(|layer| layer.soundscape_preset_id.clone()),
    }))
}

#[cfg(test)]
pub(super) async fn test_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

#[derive(Clone)]
pub(super) enum AssignmentAuthority {
    Focus(Box<CommittedFocusEffect>),
    /// A Focus phase that another device runs. It applies while no run is open on this device.
    Followed,
    #[cfg(desktop)]
    Calendar {
        start_ms: i64,
        end_ms: i64,
    },
}

#[derive(Clone)]
pub(super) struct ContextActivation {
    pub event_id: String,
    pub event_title: String,
    pub key: String,
    pub phase: MusicActivityPhase,
    pub authority: AssignmentAuthority,
}

impl ContextActivation {
    pub(super) fn owner(&self) -> SessionOwner {
        match self.authority {
            AssignmentAuthority::Focus(_) => SessionOwner::Pomodoro,
            AssignmentAuthority::Followed => SessionOwner::CalendarEvent,
            #[cfg(desktop)]
            AssignmentAuthority::Calendar { .. } => SessionOwner::CalendarEvent,
        }
    }

    /// Check cached committed authority without querying or locking a writer.
    pub(super) fn current(&self, phases: &SharedFocusPhases) -> MusicLibraryResult<bool> {
        match &self.authority {
            AssignmentAuthority::Focus(effect) => {
                if effect.effective_valid_until_ms() <= now_ms() {
                    return Ok(false);
                }
                phases.effect_is_current(effect, now_ms()).map_err(|error| {
                    MusicLibraryError::runtime("check soundtrack Focus authority", error)
                })
            }
            AssignmentAuthority::Followed => no_open_focus(phases),
            #[cfg(desktop)]
            AssignmentAuthority::Calendar { start_ms, end_ms } => {
                let now = now_ms();
                Ok(now >= *start_ms && now < *end_ms && no_open_focus(phases)?)
            }
        }
    }
}

/// Whether no Focus run of this device holds priority over another soundtrack.
fn no_open_focus(phases: &SharedFocusPhases) -> MusicLibraryResult<bool> {
    let focus = phases
        .current_effect(now_ms())
        .map_err(|error| MusicLibraryError::runtime("check soundtrack Focus priority", error))?;
    Ok(focus.is_none_or(|effect| {
        effect.run_id.is_none()
            || matches!(
                effect.mode,
                ganbaru_pomodoro::FocusMode::Stopped | ganbaru_pomodoro::FocusMode::Expired
            )
    }))
}

impl Owner {
    pub(super) async fn retry_context(
        &mut self,
        action: Option<(&str, &str)>,
    ) -> MusicLibraryResult<()> {
        let context = self
            .state
            .context
            .as_ref()
            .filter(|context| context.state == "unavailable")
            .ok_or_else(|| MusicLibraryError::conflict("The soundtrack no longer needs a retry"))?;
        match self.state.owner {
            SessionOwner::Pomodoro => {
                let phases = self.host.phases.clone();
                let effect = tokio::task::spawn_blocking(move || phases.current_effect(now_ms()))
                    .await
                    .map_err(|error| {
                        MusicLibraryError::runtime("read soundtrack retry authority", error)
                    })?
                    .map_err(|error| {
                        MusicLibraryError::runtime("resolve soundtrack retry authority", error)
                    })?
                    .filter(|effect| effect.mode == ganbaru_pomodoro::FocusMode::Running)
                    .ok_or_else(|| MusicLibraryError::conflict("Focus is no longer running"))?;
                let key = super::focus::activation_key(&effect);
                if key != context.activation_key {
                    return Err(MusicLibraryError::conflict(
                        "The soundtrack phase changed before retry",
                    ));
                }
                self.apply_focus_assignment(&effect, &key, action).await?;
            }
            SessionOwner::CalendarEvent if self.followed.is_some() => {
                if let Some(followed) = self.followed.clone() {
                    self.apply_followed_assignment(&followed.phase, action)
                        .await?;
                }
            }
            #[cfg(desktop)]
            SessionOwner::CalendarEvent => {
                self.calendar.retry();
                self.reconcile_calendar_assignment(action).await?;
            }
            _ => {
                return Err(MusicLibraryError::conflict(
                    "The soundtrack was superseded by another playback owner",
                ));
            }
        }
        Ok(())
    }

    pub(super) async fn apply_context_assignment(
        &mut self,
        activation: ContextActivation,
        mut transaction: Transaction<'_, Sqlite>,
        permit: ganbaru_vault::write_fence::ManagedVaultWritePermit,
        action: Option<(&str, &str)>,
    ) -> MusicLibraryResult<bool> {
        if self.state.owner == SessionOwner::Review {
            return Ok(false);
        }
        let resolved =
            resolve_assignment(&mut transaction, &activation.event_id, activation.phase).await?;
        let admitted = match resolved {
            Some(assignment) => {
                output_device::admit_assignment(
                    &mut transaction,
                    &activation.event_id,
                    assignment,
                    output_device::local_output_device(),
                    output_device::session_plays(&self.state),
                )
                .await?
            }
            None => None,
        };
        let Some(assignment) = admitted else {
            let phases = self.host.phases.clone();
            let check = activation.clone();
            if !tokio::task::spawn_blocking(move || check.current(&phases))
                .await
                .map_err(|error| {
                    MusicLibraryError::runtime("check absent soundtrack authority", error)
                })??
                || self.lifecycle.is_revoked()
            {
                return Ok(false);
            }
            let clear_context = self.state.context.is_some()
                && matches!(
                    self.state.owner,
                    SessionOwner::CalendarEvent | SessionOwner::Pomodoro
                );
            #[cfg(not(target_os = "ios"))]
            let soundscape = super::context_soundscape::prepare(
                &mut transaction,
                &BTreeMap::new(),
                ganbaru_music::assignments::MusicSoundscapeBehavior::Inherit.as_ref(),
                None,
            )
            .await?;
            #[cfg(not(target_os = "ios"))]
            let soundscape_acts = soundscape.acts();
            #[cfg(target_os = "ios")]
            let soundscape_acts = false;
            if action.is_some() || clear_context || soundscape_acts {
                let mut next = self.state.clone();
                let transition = if clear_context {
                    next.context = None;
                    if activation.owner() == SessionOwner::CalendarEvent
                        || self.state.owner == SessionOwner::CalendarEvent
                    {
                        next.owner = SessionOwner::Manual;
                    } else {
                        next.context = Some(SessionContext {
                            activation_key: activation.key.clone(),
                            event_id: activation.event_id.clone(),
                            event_title: activation.event_title.clone(),
                            phase: activation.phase,
                            behavior: MusicAssignmentBehavior::Inherit,
                            assignment_source: "none".into(),
                            playlist_id: next.playlist_id.clone(),
                            state: "kept".into(),
                            issue: None,
                        });
                    }
                    next.apply(SessionIntent::Refresh, now_ms())
                } else {
                    Transition::default()
                };
                persistence::commit_in_transaction(
                    &mut transaction,
                    &self.device_id,
                    &next,
                    &transition,
                    action,
                    now_ms(),
                )
                .await?;
                transaction.commit().await.map_err(|error| {
                    MusicLibraryError::database("accept absent soundtrack retry", error)
                })?;
                self.install(next, transition).await?;
            }
            #[cfg(not(target_os = "ios"))]
            if soundscape_acts {
                self.finish_context_soundscape(soundscape, activation, permit)
                    .await?;
            }
            return Ok(true);
        };
        let AssignmentRow {
            source,
            behavior,
            playlist_id,
            soundscape_behavior,
            soundscape_preset_id,
        } = assignment;
        let behavior = MusicAssignmentBehavior::try_from(behavior.as_str())
            .map_err(|error| MusicLibraryError::validation("assignment.behavior", error))?;
        let mut next = self.state.clone();
        #[cfg(not(target_os = "ios"))]
        {
            next.context_error = None;
        }
        next.owner = activation.owner();
        next.suspended = None;
        next.review_checkpoint_id = None;
        next.context = Some(SessionContext {
            activation_key: activation.key.clone(),
            event_id: activation.event_id.clone(),
            event_title: activation.event_title.clone(),
            phase: activation.phase,
            behavior,
            assignment_source: if source == "event-snapshot" {
                "project-snapshot".into()
            } else {
                source
            },
            playlist_id: playlist_id.clone(),
            state: "prepared".into(),
            issue: None,
        });
        let replaces_queue = matches!(
            behavior,
            MusicAssignmentBehavior::PlayAutomatically | MusicAssignmentBehavior::PrepareSilently
        );
        let mut queue_replaced = false;
        let mut transition = if replaces_queue {
            let loaded = if let Some(playlist_id) = playlist_id {
                let definition = SessionQueueIntent::SavedPlaylist {
                    playlist_id,
                    explicit_item_id: None,
                    avoid_item_id: self
                        .state
                        .current_entry()
                        .and_then(|entry| entry.item_id.clone()),
                };
                queue::load_queue(
                    &mut transaction,
                    &self.files,
                    &definition,
                    &mut next,
                    now_ms(),
                )
                .await
            } else {
                Err(MusicLibraryError::not_found("playlist", "unassigned"))
            };
            match loaded {
                Ok(_) => {
                    queue_replaced = true;
                    next.current = None;
                    next.history.clear();
                    next.failed.clear();
                    next.shuffle.clear();
                    let avoid = self
                        .state
                        .current_entry()
                        .and_then(|entry| entry.item_id.as_deref());
                    let autoplay = behavior == MusicAssignmentBehavior::PlayAutomatically;
                    if let Some(context) = &mut next.context {
                        context.state = if autoplay { "playing" } else { "prepared" }.into();
                    }
                    let transition = next.initial(None, avoid, autoplay, now_ms());
                    if next.current.is_none()
                        && let Some(context) = &mut next.context
                    {
                        context.state = "unavailable".into();
                        context.issue = Some("no-eligible-items".into());
                    }
                    transition
                }
                Err(error)
                    if matches!(
                        error.code,
                        ganbaru_music::error::MusicLibraryErrorCode::NotFound
                            | ganbaru_music::error::MusicLibraryErrorCode::Validation
                    ) =>
                {
                    // Queue reads can fail after changing the draft. Retain the actual prior queue.
                    let context = next.context.take();
                    next = self.state.clone();
                    next.owner = activation.owner();
                    next.context = context;
                    next.issue = Some(SessionIssue::NoEligibleItems);
                    if let Some(context) = &mut next.context {
                        context.state = "unavailable".into();
                        context.issue = Some("missing-playlist".into());
                    }
                    next.apply(SessionIntent::Pause, now_ms())
                }
                Err(error) => return Err(error),
            }
        } else {
            if let Some(context) = &mut next.context {
                context.state = if behavior == MusicAssignmentBehavior::PauseMusic {
                    "paused"
                } else {
                    "kept"
                }
                .into();
            }
            next.apply(
                if behavior == MusicAssignmentBehavior::PauseMusic {
                    SessionIntent::Pause
                } else {
                    SessionIntent::Refresh
                },
                now_ms(),
            )
        };
        if behavior == MusicAssignmentBehavior::Inherit {
            // Background-only assignments do not take ownership of the main music stream.
            next.owner = self.state.owner;
            next.context = self.state.context.clone();
            next.suspended = self.state.suspended.clone();
            next.review_checkpoint_id = self.state.review_checkpoint_id.clone();
        }
        if queue_replaced {
            let mut prior = self.state.clone();
            transition
                .listening
                .extend(prior.apply(SessionIntent::Stop, now_ms()).listening);
        }
        #[cfg(not(target_os = "ios"))]
        let soundscape_paths = {
            let vault = self.host.vault.clone();
            let vault_id = self.vault_id.clone().unwrap_or_default();
            tokio::task::spawn_blocking(move || crate::soundscape_paths::paths(&vault, &vault_id))
                .await
                .map_err(|error| MusicLibraryError::runtime("read soundscape paths", error))?
                .map_err(|error| MusicLibraryError::runtime("read soundscape paths", error))?
        };
        #[cfg(not(target_os = "ios"))]
        let soundscape = super::context_soundscape::prepare(
            &mut transaction,
            &soundscape_paths,
            &soundscape_behavior,
            soundscape_preset_id.as_deref(),
        )
        .await?;
        #[cfg(target_os = "ios")]
        let _ = (soundscape_behavior, soundscape_preset_id);
        #[cfg(not(target_os = "ios"))]
        if soundscape.missing
            && let Some(context) = &mut next.context
            && context.issue.is_none()
        {
            context.issue = Some("deleted-soundscape".into());
        }
        let phases = self.host.phases.clone();
        let check = activation.clone();
        let current = tokio::task::spawn_blocking(move || check.current(&phases))
            .await
            .map_err(|error| MusicLibraryError::runtime("check accepted soundtrack", error))??;
        if !current || self.lifecycle.is_revoked() {
            return Ok(false);
        }
        persistence::commit_in_transaction(
            &mut transaction,
            &self.device_id,
            &next,
            &transition,
            action,
            now_ms(),
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(|error| MusicLibraryError::database("commit accepted soundtrack", error))?;
        self.install(next, transition).await?;
        #[cfg(not(target_os = "ios"))]
        self.finish_context_soundscape(soundscape, activation, permit)
            .await?;
        #[cfg(target_os = "ios")]
        drop(permit);
        Ok(true)
    }

    /// Deliver a committed soundscape effect, then project the accepted soundscape version.
    #[cfg(not(target_os = "ios"))]
    async fn finish_context_soundscape(
        &mut self,
        soundscape: super::context_soundscape::PreparedSoundscape,
        activation: ContextActivation,
        permit: ganbaru_vault::write_fence::ManagedVaultWritePermit,
    ) -> MusicLibraryResult<()> {
        if let Err(error) = self
            .deliver_context_soundscape(soundscape, activation, permit)
            .await
        {
            self.state.context_error = Some(super::super::policy::ContextFailure::Soundscape(
                error.to_string(),
            ));
            self.publish(false)?;
        }
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM music_soundscape_state WHERE singleton = 1")
                .fetch_one(self.pool.as_ref().expect("initialized music pool"))
                .await
                .map_err(|error| {
                    MusicLibraryError::database("project accepted soundscape", error)
                })?;
        self.state.soundscape_version = Some(version);
        self.publish(false)
    }
}

mod output_device;

#[cfg(desktop)]
mod calendar;
#[cfg(desktop)]
pub(super) use calendar::CalendarActivationState;
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub use calendar::{quiet_check_vault_work, read_snapshot};

#[cfg(test)]
mod tests;
