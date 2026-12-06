//! Whether the user's other enrolled devices answer this one, for the device list and the sync
//! status of the top bar.
//!
//! A device this one dials is judged by its last dial: it is unreachable while that dial failed.
//! A device that only dials this one, such as a phone reaching the coordinator, is judged by its
//! hub contacts: hellos and long polls arrive every few seconds while it syncs, so one silent for
//! [`HUB_CONTACT_WINDOW_MS`] is unreachable. A recent hub contact outweighs a failed dial, since
//! the device still syncs through this device's hub. The book lives for one app run; a device
//! nothing was heard from yet is neither reachable nor unreachable.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// How long a device that only reaches this one through its hub may stay silent before it counts
/// as unreachable, several long polls past the hub's wait timeout.
pub const HUB_CONTACT_WINDOW_MS: u64 = 2 * 60 * 1000;

/// When enrolled devices of the own vault last contacted this device's hubs, since the last pass
/// took the notes.
#[derive(Clone, Debug, Default)]
pub struct HubContactNotes(Arc<Mutex<BTreeMap<String, u64>>>);

impl HubContactNotes {
    /// Records that `device_id` contacted a hub at `now_ms`.
    pub fn note(&self, device_id: &str, now_ms: u64) {
        let mut notes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = notes.entry(device_id.to_string()).or_insert(now_ms);
        *at = (*at).max(now_ms);
    }

    /// The noted contacts, which the notes no longer hold afterwards.
    pub fn take(&self) -> BTreeMap<String, u64> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What this device last learned about reaching one other device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reach {
    /// Whether the last dial of the device answered, and when.
    dial: Option<(bool, u64)>,
    /// When the device last contacted this device's hubs.
    hub_ms: Option<u64>,
}

/// Reachability of the other enrolled devices during this app run, by device id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReachBook {
    devices: BTreeMap<String, Reach>,
}

impl ReachBook {
    /// Records whether a dial of `device_id` at `now_ms` answered.
    pub fn dialed(&mut self, device_id: &str, answered: bool, now_ms: u64) {
        self.devices.entry(device_id.to_string()).or_default().dial = Some((answered, now_ms));
    }

    /// Records that `device_id` contacted this device's hubs at `at_ms`.
    pub fn contacted(&mut self, device_id: &str, at_ms: u64) {
        let reach = self.devices.entry(device_id.to_string()).or_default();
        reach.hub_ms = Some(reach.hub_ms.map_or(at_ms, |known| known.max(at_ms)));
    }

    /// Whether `device_id` answers at `now_ms`, or None when nothing was heard from it yet.
    pub fn reachable(&self, device_id: &str, now_ms: u64) -> Option<bool> {
        let reach = self.devices.get(device_id)?;
        let hub_recent = reach
            .hub_ms
            .map(|at| now_ms.saturating_sub(at) <= HUB_CONTACT_WINDOW_MS);
        match (reach.dial, hub_recent) {
            (_, Some(true)) => Some(true),
            (Some((answered, _)), _) => Some(answered),
            (None, recent) => recent,
        }
    }

    /// When `device_id` was last heard from during this app run, through a dial or a hub contact.
    pub fn last_heard_ms(&self, device_id: &str) -> Option<u64> {
        let reach = self.devices.get(device_id)?;
        let dialed = reach.dial.and_then(|(answered, at)| answered.then_some(at));
        dialed.max(reach.hub_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_nothing_was_heard_from_is_neither_reachable_nor_unreachable() {
        assert_eq!(ReachBook::default().reachable("phone", 1_000), None);
        assert_eq!(ReachBook::default().last_heard_ms("phone"), None);
    }

    #[test]
    fn a_dialed_device_follows_its_last_dial() {
        let mut book = ReachBook::default();
        book.dialed("laptop", true, 1_000);
        assert_eq!(
            book.reachable("laptop", 10 * HUB_CONTACT_WINDOW_MS),
            Some(true)
        );
        book.dialed("laptop", false, 2_000);
        assert_eq!(book.reachable("laptop", 2_000), Some(false));
        assert_eq!(book.last_heard_ms("laptop"), None);
        book.dialed("laptop", true, 3_000);
        assert_eq!(book.reachable("laptop", 3_000), Some(true));
        assert_eq!(book.last_heard_ms("laptop"), Some(3_000));
    }

    #[test]
    fn a_device_that_only_contacts_the_hub_goes_unreachable_once_silent() {
        let mut book = ReachBook::default();
        book.contacted("phone", 1_000);
        assert_eq!(
            book.reachable("phone", 1_000 + HUB_CONTACT_WINDOW_MS),
            Some(true)
        );
        assert_eq!(
            book.reachable("phone", 1_001 + HUB_CONTACT_WINDOW_MS),
            Some(false)
        );
        book.contacted("phone", 500);
        assert_eq!(book.last_heard_ms("phone"), Some(1_000));
    }

    #[test]
    fn a_recent_hub_contact_outweighs_a_failed_dial() {
        let mut book = ReachBook::default();
        book.dialed("desktop", false, 2_000);
        book.contacted("desktop", 1_500);
        assert_eq!(book.reachable("desktop", 2_000), Some(true));
        assert_eq!(
            book.reachable("desktop", 1_501 + HUB_CONTACT_WINDOW_MS),
            Some(false)
        );
    }

    #[test]
    fn hub_contacts_keep_the_latest_time_until_taken() {
        let notes = HubContactNotes::default();
        notes.note("phone", 2_000);
        notes.note("phone", 1_000);
        assert_eq!(notes.take().get("phone"), Some(&2_000));
        assert!(notes.take().is_empty());
    }
}
