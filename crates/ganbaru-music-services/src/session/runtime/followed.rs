//! Soundtrack of a Focus phase that another device runs.

use super::context::{AssignmentAuthority, ContextActivation};
use super::*;
use ganbaru_music::assignments::MusicActivityPhase;

/// The Focus phase of another device that this session follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowedFocusPhase {
    /// The canonical Calendar event of the run, not an occurrence id.
    pub event_id: String,
    pub phase: MusicActivityPhase,
}

impl FollowedFocusPhase {
    fn activation_key(&self) -> String {
        format!("followed:{}:{}", self.phase.as_ref(), self.event_id)
    }
}

impl Owner {
    /// Applies the soundtrack of a followed phase once, or ends the followed run with `None`.
    pub(super) async fn follow_focus(
        &mut self,
        followed: Option<FollowedFocusPhase>,
    ) -> MusicLibraryResult<()> {
        if self.followed == followed {
            return Ok(());
        }
        let Some(followed) = followed else {
            self.followed = None;
            #[cfg(desktop)]
            self.calendar.retry();
            #[cfg(not(target_os = "ios"))]
            self.release_run_soundscape().await?;
            return Ok(());
        };
        if self.apply_followed_assignment(&followed, None).await? {
            self.followed = Some(followed);
        }
        Ok(())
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
