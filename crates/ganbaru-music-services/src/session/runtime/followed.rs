//! Soundtrack of a Focus phase that another device runs.

use super::context::{AssignmentAuthority, ContextActivation};
use super::*;
use ganbaru_music::assignments::MusicActivityPhase;

/// How a followed phase stands on the device that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowedFocusState {
    Running,
    Paused,
    /// The break is over and the run waits for the user.
    Waiting,
}

/// The Focus phase of another device that this session follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowedFocusPhase {
    /// The canonical Calendar event of the run, not an occurrence id.
    pub event_id: String,
    pub phase: MusicActivityPhase,
    pub state: FollowedFocusState,
}

impl FollowedFocusPhase {
    fn activation_key(&self) -> String {
        format!("followed:{}:{}", self.phase.as_ref(), self.event_id)
    }

    fn same_phase(&self, other: &Self) -> bool {
        self.event_id == other.event_id && self.phase == other.phase
    }
}

/// What this session did for the followed phase, so a listener's own command stays above it.
#[derive(Clone, Debug)]
pub(super) struct FollowedLease {
    pub phase: FollowedFocusPhase,
    manual_revision: u64,
    applied: bool,
    paused_by_focus: bool,
}

impl Owner {
    /// Applies the soundtrack of a followed phase once, pauses and resumes it with the run, or
    /// ends the followed run with `None`.
    pub(super) async fn follow_focus(
        &mut self,
        followed: Option<FollowedFocusPhase>,
    ) -> MusicLibraryResult<()> {
        let Some(phase) = followed else {
            return self.end_followed().await;
        };
        let mut lease = self
            .followed
            .clone()
            .filter(|lease| lease.phase.same_phase(&phase))
            .unwrap_or_else(|| FollowedLease {
                phase: phase.clone(),
                manual_revision: self.state.manual_revision,
                applied: false,
                paused_by_focus: false,
            });
        if lease.applied && lease.phase == phase {
            return Ok(());
        }
        lease.phase = phase;
        let untouched = lease.manual_revision == self.state.manual_revision;
        let pauses = match lease.phase.state {
            FollowedFocusState::Running => false,
            FollowedFocusState::Paused => {
                lease.phase.phase == MusicActivityPhase::Focus && self.pause_with_focus().await?
            }
            FollowedFocusState::Waiting => true,
        };
        if lease.phase.state != FollowedFocusState::Running {
            if pauses && lease.applied && untouched && self.sounds() {
                self.focus_pause(false).await?;
                lease.paused_by_focus = true;
            }
        } else if !lease.applied {
            if !self.apply_followed_assignment(&lease.phase, None).await? {
                return Ok(());
            }
            lease.applied = true;
            lease.manual_revision = self.state.manual_revision;
        } else if std::mem::take(&mut lease.paused_by_focus)
            && untouched
            && self.pause_with_focus().await?
        {
            self.focus_play().await?;
        }
        self.followed = Some(lease);
        Ok(())
    }

    /// Music that the followed run started ends with it, like the music of a run of this device.
    async fn end_followed(&mut self) -> MusicLibraryResult<()> {
        let Some(lease) = self.followed.take() else {
            return Ok(());
        };
        if lease.applied
            && lease.manual_revision == self.state.manual_revision
            && self.state.owner == SessionOwner::CalendarEvent
            && self.sounds()
        {
            self.focus_pause(false).await?;
        }
        #[cfg(desktop)]
        self.calendar.retry();
        #[cfg(not(target_os = "ios"))]
        self.release_run_soundscape().await?;
        Ok(())
    }

    fn sounds(&self) -> bool {
        matches!(
            self.state.status,
            SessionStatus::Playing | SessionStatus::Loading
        )
    }

    /// Resolves the followed phase in one accepted transaction. Returns whether it was accepted.
    pub(super) async fn apply_followed_assignment(
        &mut self,
        followed: &FollowedFocusPhase,
        action: Option<(&str, &str)>,
    ) -> MusicLibraryResult<bool> {
        let permit = self.write_permit().await?;
        let mut transaction = self
            .pool
            .as_ref()
            .expect("initialized music pool")
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| {
                MusicLibraryError::database("begin followed Focus soundtrack", error)
            })?;
        let event_title: Option<String> =
            sqlx::query_scalar("SELECT title FROM calendar_events WHERE id = ?")
                .bind(&followed.event_id)
                .fetch_optional(&mut *transaction)
                .await
                .map_err(|error| MusicLibraryError::database("read followed Focus event", error))?;
        let Some(event_title) = event_title else {
            return Err(MusicLibraryError::not_found(
                "calendar event",
                &followed.event_id,
            ));
        };
        let activation = ContextActivation {
            event_id: followed.event_id.clone(),
            event_title,
            key: followed.activation_key(),
            phase: followed.phase,
            authority: AssignmentAuthority::Followed,
        };
        self.apply_context_assignment(activation, transaction, permit, action)
            .await
    }
}

#[cfg(test)]
mod tests;
