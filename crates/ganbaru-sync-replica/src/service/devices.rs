//! Device names for versions and recovery offers, from the enrolled devices this device knows.

use ganbaru_sync::DeviceNames;
use ganbaru_sync_network::pairing::PairingManager;
use std::collections::HashMap;

/// The names of device `own` and of the enrolled peers and pinned coordinator `pairing` knows.
pub fn read_with(own: String, pairing: &PairingManager) -> DeviceNames {
    DeviceNames::new(own, pairing_labels(pairing))
}

/// The labels of the enrolled peers and pinned coordinator `pairing` knows, by device id.
fn pairing_labels(pairing: &PairingManager) -> HashMap<String, String> {
    let mut labels: HashMap<String, String> = pairing
        .enrolled_peers()
        .unwrap_or_default()
        .into_iter()
        .map(|peer| (peer.device_id, peer.device_label))
        .collect();
    if let Ok(Some(pin)) = pairing.coordinator_pin() {
        if let Some(label) = pin.device_label {
            labels.insert(pin.device_id, label);
        }
    }
    labels
}

/// The names [`read_with`] gives, with the `enrolled` labels of the selected log for devices
/// this device has no pairing label for.
pub fn read_with_enrolled(
    own: String,
    pairing: &PairingManager,
    enrolled: impl IntoIterator<Item = (String, String)>,
) -> DeviceNames {
    let mut labels: HashMap<String, String> = enrolled.into_iter().collect();
    labels.extend(pairing_labels(pairing));
    DeviceNames::new(own, labels)
}
