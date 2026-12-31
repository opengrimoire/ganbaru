//! Which desktop notification takes the place of an earlier one.

/// One notification shown in place of the previous one from the same source while that is still
/// on screen, as Linux notification servers allow, so a burst of Chat messages stays one
/// notification. Only the latest shown notification acts on its buttons.
pub struct ReplacingNotification {
    state: std::sync::Mutex<ReplacingState>,
}

struct ReplacingState {
    /// The server id of the latest shown notification.
    shown_id: Option<u32>,
    /// Counts notifications begun, so a late show or action of an older one is ignored.
    turn: u64,
}

impl Default for ReplacingNotification {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplacingNotification {
    /// A source that has shown no notification.
    pub const fn new() -> Self {
        Self {
            state: std::sync::Mutex::new(ReplacingState {
                shown_id: None,
                turn: 0,
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ReplacingState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Begins the next notification: returns its turn and the server id it replaces, if any.
    pub fn begin(&self) -> (u64, Option<u32>) {
        let mut state = self.state();
        state.turn += 1;
        (state.turn, state.shown_id)
    }

    /// Records the server id of the notification of `turn`, unless a newer one has begun.
    pub fn shown(&self, turn: u64, id: u32) {
        let mut state = self.state();
        if state.turn == turn {
            state.shown_id = Some(id);
        }
    }

    /// Whether the notification of `turn` is still the latest, so its actions apply.
    pub fn is_current(&self, turn: u64) -> bool {
        self.state().turn == turn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_notification_replaces_the_latest_shown_one_and_only_the_latest_acts() {
        let replacing = ReplacingNotification::new();
        let (first_turn, replaced) = replacing.begin();
        assert_eq!(
            replaced, None,
            "nothing is shown yet, so nothing is replaced"
        );
        replacing.shown(first_turn, 41);

        let (second_turn, replaced) = replacing.begin();
        assert_eq!(replaced, Some(41));
        assert!(!replacing.is_current(first_turn));
        assert!(replacing.is_current(second_turn));

        let (third_turn, _) = replacing.begin();
        replacing.shown(second_turn, 52);
        let (_, replaced) = replacing.begin();
        assert_eq!(
            replaced,
            Some(41),
            "a show that finished after a newer one began does not take its place"
        );
        assert!(!replacing.is_current(third_turn));
    }
}
