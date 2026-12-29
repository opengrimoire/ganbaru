//! The runs of other devices: the run that this device follows while it executes none itself, and
//! the open runs that keep one run per occurrence. Following never writes history, and it ends by
//! the end that the published facts carry.

use super::*;

impl Owner {
    /// Forgets the runs of other devices of a vault that is not attached any more.
    pub(super) fn detach_follow(&mut self) {
        self.followed = None;
        self.peers.clear();
        self.next_follow_ms = 0;
    }

    /// Reads the runs of other devices when new facts arrived or the followed ones ended, and
    /// returns what execution has to observe about them. A failure is no failure of the local run:
    /// the followed run keeps its own end and the read repeats later.
    pub(super) async fn follow_other_device(&mut self) -> Vec<FocusObservation> {
        let Ok(now) = self.service.now_ms() else {
            return Vec::new();
        };
        if now < self.next_follow_ms {
            return Vec::new();
        }
        let activities = match self.read_other_devices(now).await {
            Ok(activities) => activities,
            Err(error) => {
                eprintln!("Follow the Focus run of another device: {error}");
                self.next_follow_ms = now.saturating_add(ERROR_RETRY_INTERVAL_MS);
                return Vec::new();
            }
        };
        self.followed = focus_followed_run(&activities, now);
        self.next_follow_ms = self
            .followed
            .as_ref()
            .map_or(i64::MAX, |followed| followed.valid_until_ms);
        let peers = focus_peer_runs(&activities);
        let observations = self.peer_observations(&peers, now);
        if self.peers != peers && !peers.is_empty() && !self.has_open_run() {
            // Presence here may take one of these runs over, so its probe does not wait for the
            // retry interval.
            self.next_activity_ms = 0;
        }
        self.peers = peers;
        observations
    }

    /// What a change from the known runs of other devices to `peers` asks of execution. An open
    /// run here may have to yield, and a run that ended elsewhere ends the occurrence here too.
    fn peer_observations(&self, peers: &[FocusPeerRun], now: i64) -> Vec<FocusObservation> {
        if self.peers == peers {
            return Vec::new();
        }
        let has_open_run = self.has_open_run();
        if has_open_run {
            return vec![FocusObservation::PeerRunsChanged];
        }
        if !self.calendar_commitment {
            return Vec::new();
        }
        focus_ended_peer_occurrences(&self.peers, peers, now)
            .into_iter()
            .map(|occurrence_id| FocusObservation::PeerRunEnded { occurrence_id })
            .collect()
    }

    /// The fresh activity of other devices, without the runs that the user stopped from here.
    async fn read_other_devices(
        &mut self,
        now: i64,
    ) -> Result<Vec<FocusDeviceActivity>, FocusExecutionError> {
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
        Ok(activities)
    }

    fn has_open_run(&self) -> bool {
        self.projection.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .run
                .as_ref()
                .is_some_and(|run| run.ended_at_ms.is_none())
        })
    }

    /// The followed run, unless a run is open here.
    pub(super) fn followed_run(&self) -> Option<&FollowedFocusRun> {
        let has_open_run = self.has_open_run();
        self.followed.as_ref().filter(|_| !has_open_run)
    }

    /// Whether another device runs a Focus session, so presence here can take that run over.
    pub(super) fn has_peer_runs(&self) -> bool {
        !self.peers.is_empty()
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
