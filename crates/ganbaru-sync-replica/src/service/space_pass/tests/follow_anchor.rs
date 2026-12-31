//! Which shared spaces follow the personal anchor: only the ones the personal log's person
//! owns, so a space transferred to another person stays with its new owner.

use super::super::follow_anchor::follows_personal_anchor;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{AuthorizationView, EnrolledDevice};
use ganbaru_sync_contracts::{AdminPublicKey, DeviceKind, DevicePublicKey, DeviceRole};
use std::collections::BTreeSet;

fn desktop(index: u8) -> EnrolledDevice {
    EnrolledDevice {
        device_id: format!("device-{index}"),
        device_key: DevicePublicKey::from_bytes([index; 32]),
        tls_fingerprint: [index; 32],
        label: None,
        kind: DeviceKind::Desktop,
        role: DeviceRole::Member,
        enrolled_revision: u64::from(index),
        removed_revision: None,
        may_return: false,
        held: false,
        encryption_key: None,
    }
}

/// A log anchored on `device-{anchor}` with the desktops `devices`, owned by person `owner`.
fn view(anchor: u8, devices: &[u8], owner: u8) -> AuthorizationView {
    AuthorizationView {
        epoch: 1,
        revision: 4,
        entry_hash: [7; 32],
        anchor_device_id: format!("device-{anchor}"),
        frozen_at: None,
        catch_up: None,
        charter: [8; 32],
        recovery_admin_key: AdminPublicKey::from_bytes([9; 32]),
        kit_admin_key: AdminPublicKey::from_bytes([9; 32]),
        retired_admin_keys: BTreeSet::new(),
        offered_admin_keys: BTreeSet::new(),
        devices: devices.iter().copied().map(desktop).collect(),
        discovery_key: [5; 32],
        previous_discovery_key: None,
        key_epoch: 0,
        recovery_encryption_key: None,
        pending_removal: None,
        server: None,
        closed_revision: None,
        owner: PersonPublicKey::from_bytes([owner; 32]),
    }
}

#[test]
fn a_shared_space_follows_the_personal_anchor_only_while_its_owner_is_the_logs_person() {
    // Person 1's desktops 1 and 2; the personal space moved to desktop 2.
    let personal = view(2, &[1, 2], 1);
    // A space person 1 owns, still anchored on the old personal anchor, follows.
    assert!(follows_personal_anchor(&personal, &view(1, &[1, 2, 3], 1)));
    // After a transfer to person 3, the space keeps its new owner's anchor.
    assert!(!follows_personal_anchor(&personal, &view(3, &[1, 2, 3], 3)));
    // A space the personal anchor already anchors has nothing to follow.
    assert!(!follows_personal_anchor(&personal, &view(2, &[1, 2, 3], 1)));
}
