//! Version gaps this device's listeners met, shared with the sync pass so its status names the
//! enrolled device that needs an update, or says this device does.

use ganbaru_sync_contracts::OlderSide;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// How long a gap a listener met stays in the status. A device of another version dials again
/// on every pass, which renews the gap; one that updated stops renewing it.
pub const SERVED_GAP_TTL_MS: u64 = 15 * 60 * 1000;

/// Enrolled devices whose first control frame named a protocol version this build does not read,
/// with the older side and when the listener last saw it.
#[derive(Clone, Debug, Default)]
pub struct ServedVersionGaps(Arc<Mutex<BTreeMap<String, (OlderSide, u64)>>>);

impl ServedVersionGaps {
    /// Records that `device_id` dialed with a version gap at `now_ms`, where `side` is the
    /// older side from this device's view.
    pub fn note(&self, device_id: &str, side: OlderSide, now_ms: u64) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(device_id.to_string(), (side, now_ms));
    }

    /// The gaps seen within [`SERVED_GAP_TTL_MS`] of `now_ms`, in device id order. Older ones
    /// are dropped.
    pub fn recent(&self, now_ms: u64) -> Vec<(String, OlderSide)> {
        let mut gaps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        gaps.retain(|_, (_, seen_ms)| now_ms.saturating_sub(*seen_ms) < SERVED_GAP_TTL_MS);
        gaps.iter()
            .map(|(device_id, (side, _))| (device_id.clone(), *side))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_stays_while_the_device_keeps_dialing_and_lapses_after_it_stops() {
        let gaps = ServedVersionGaps::default();
        gaps.note("laptop", OlderSide::Remote, 1_000);
        gaps.note("phone", OlderSide::Local, 2_000);
        assert_eq!(
            gaps.recent(2_000),
            vec![
                ("laptop".to_string(), OlderSide::Remote),
                ("phone".to_string(), OlderSide::Local)
            ]
        );
        gaps.note("phone", OlderSide::Local, SERVED_GAP_TTL_MS + 1_500);
        assert_eq!(
            gaps.recent(SERVED_GAP_TTL_MS + 1_500),
            vec![("phone".to_string(), OlderSide::Local)]
        );
        assert!(gaps.recent(3 * SERVED_GAP_TTL_MS).is_empty());
    }
}
