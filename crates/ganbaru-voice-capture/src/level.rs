//! How often a running capture reports its loudness.

use std::time::{Duration, Instant};

use crate::LEVEL_INTERVAL_MS;

/// The loudest audio since the last level event.
#[derive(Debug, Default)]
pub(crate) struct LevelWindow {
    peak: f32,
    last_sent: Option<Instant>,
}

impl LevelWindow {
    /// Takes the loudness of the next audio, and returns the level to report when the last report
    /// is old enough.
    pub(crate) fn record(&mut self, level: f32, now: Instant) -> Option<f32> {
        self.peak = self.peak.max(level);
        let due = self
            .last_sent
            .is_none_or(|sent| now - sent >= Duration::from_millis(LEVEL_INTERVAL_MS));
        due.then(|| {
            self.last_sent = Some(now);
            std::mem::take(&mut self.peak)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_audio_between_two_reports_is_reported() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut window = LevelWindow::default();
        assert_eq!(window.record(0.2, start), Some(0.2));
        assert_eq!(window.record(0.9, after(10)), None);
        assert_eq!(window.record(0.1, after(40)), None);
        assert_eq!(window.record(0.3, after(50)), Some(0.9));
        assert_eq!(window.record(0.1, after(100)), Some(0.1));
    }
}
