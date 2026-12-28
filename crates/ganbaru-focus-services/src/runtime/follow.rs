//! The run of another device that this device follows while it executes none itself. Following
//! never writes history, and it ends by the end that the published facts carry.

use super::*;

impl Owner {
    /// Forgets the followed run of a vault that is not attached any more.
    pub(super) fn detach_follow(&mut self) {
        self.followed = None;
        self.next_follow_ms = 0;
    }

    /// Reads which run to follow when new facts arrived or the followed ones ended. A failure is
    /// no failure of the local run: the followed run keeps its own end and the read repeats later.
    pub(super) async fn follow_other_device(&mut self) {
        let Ok(now) = self.service.now_ms() else {
            return;
        };
        if now < self.next_follow_ms {
            return;
        }
        self.next_follow_ms = match self.read_followed_run(now).await {
            Ok(followed) => {
                self.followed = followed;
                self.followed
                    .as_ref()
                    .map_or(i64::MAX, |followed| followed.valid_until_ms)
            }
            Err(error) => {
                eprintln!("Follow the Focus run of another device: {error}");
                now.saturating_add(ERROR_RETRY_INTERVAL_MS)
            }
        };
    }

    async fn read_followed_run(
        &mut self,
        now: i64,
    ) -> Result<Option<FollowedFocusRun>, FocusExecutionError> {
        self.verify_authority()?;
        let device_id = self.device_id()?;
        let pool = self
            .pool
            .as_ref()
            .ok_or_else(|| error(FocusErrorCode::Unavailable, "Focus vault is unavailable"))?;
        let mut connection = pool.acquire().await.map_err(|error| error.to_string())?;
        let mut activities =
            focus_read_other_device_activity(&mut connection, &device_id, now).await?;
        let control = self.service.outgoing_control();
        activities.retain(|activity| !stops(control.status_for(activity, now)));
        Ok(focus_followed_run(&activities, now))
    }

    /// The followed run, unless a run is open here.
    pub(super) fn followed_run(&self) -> Option<&FollowedFocusRun> {
        let has_open_run = self.projection.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .run
                .as_ref()
                .is_some_and(|run| run.ended_at_ms.is_none())
        });
        self.followed.as_ref().filter(|_| !has_open_run)
    }
}

/// Whether the user stopped the run from here. It ends here at once, also when the other device
/// cannot be reached. A refused request shows that the run goes on.
fn stops(status: Option<FocusControlStatus>) -> bool {
    matches!(
        status,
        Some(
            FocusControlStatus::Pending {
                intent: FocusControlIntent::Stop,
                ..
            } | FocusControlStatus::TimedOut {
                intent: FocusControlIntent::Stop
            }
        )
    )
}
