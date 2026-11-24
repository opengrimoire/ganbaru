//! Member listener admission per space: a request is answered only in a space whose selected
//! log enrolled the certificate's device.

use std::collections::BTreeSet;

use ganbaru_handoff::protocol::{ControlMessage, PROTOCOL_VERSION, SyncSpaceHead};
use ganbaru_sync_contracts::SpaceId;

use super::{VAULT, device, view};
use crate::peers::admission::{MemberAdmission, MemberRefusal, fingerprint_hex};

fn shared(name: &str) -> SpaceId {
    SpaceId::personal(name)
}

fn hello(space: &SpaceId, device_id: &str) -> ControlMessage {
    ControlMessage::SyncHello {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        manifest_version: 1,
        stored: Vec::new(),
        probe: None,
        listening: Vec::new(),
    }
}

fn record_get(space: &SpaceId, device_id: &str) -> ControlMessage {
    ControlMessage::SyncRecordGet {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        hashes: Vec::new(),
        writers: Vec::new(),
    }
}

fn spaces(device_id: &str, named: &[SpaceId]) -> ControlMessage {
    ControlMessage::SyncSpaces {
        protocol_version: PROTOCOL_VERSION,
        device_id: device_id.to_string(),
        spaces: named
            .iter()
            .map(|space| SyncSpaceHead {
                space_id: space.to_hex(),
                digest: None,
            })
            .collect(),
    }
}

/// Device 1 anchors the personal space with device 2. The open space enrolls devices 1 and 3
/// and removed device 4. The closed space enrolls devices 1 and 5.
fn admission(quarantined: &BTreeSet<String>) -> (MemberAdmission, SpaceId, SpaceId) {
    let open = shared("space-open");
    let closed = shared("space-closed");
    let admission = MemberAdmission::new(
        VAULT,
        &view(vec![device(1, false), device(2, false)]),
        quarantined,
    )
    .with_space(
        open,
        &view(vec![device(1, false), device(3, false), device(4, true)]),
    )
    .with_space(closed, &view(vec![device(1, false), device(5, false)]));
    (admission, open, closed)
}

#[test]
fn a_shared_space_answers_only_the_devices_its_log_enrolled() {
    let (admission, open, closed) = admission(&BTreeSet::new());
    let personal = SpaceId::personal(VAULT);
    let third = fingerprint_hex(&[3; 32]);

    assert_eq!(admission.request(&third, &hello(&open, "device-3")), Ok(()));
    for space in [closed, personal, shared("space-absent")] {
        for request in [hello(&space, "device-3"), record_get(&space, "device-3")] {
            assert_eq!(
                admission.request(&third, &request),
                Err(MemberRefusal::Unknown),
                "{request:?}"
            );
        }
    }
    assert_eq!(
        admission.request(&third, &hello(&open, "device-5")),
        Err(MemberRefusal::DeviceMismatch)
    );
    // A device of the personal space is not thereby a device of a shared space.
    assert_eq!(
        admission.request(&fingerprint_hex(&[2; 32]), &hello(&open, "device-2")),
        Err(MemberRefusal::Unknown)
    );
    assert_eq!(
        admission.certificate(&third),
        Err(MemberRefusal::Unknown),
        "the personal space does not know a device only a shared space enrolled"
    );
    assert_eq!(
        admission.bootstrap(&third, VAULT, "device-3"),
        Err(MemberRefusal::Unknown)
    );
}

#[test]
fn a_device_a_shared_space_removed_keeps_record_exchange_in_that_space_only() {
    let (admission, open, closed) = admission(&BTreeSet::new());
    let removed = fingerprint_hex(&[4; 32]);

    assert_eq!(
        admission.request(&removed, &hello(&open, "device-4")),
        Err(MemberRefusal::Removed)
    );
    assert_eq!(
        admission.request(&removed, &record_get(&open, "device-4")),
        Ok(())
    );
    assert_eq!(
        admission.request(&removed, &record_get(&closed, "device-4")),
        Err(MemberRefusal::Unknown)
    );
}

fn propose(space: &SpaceId, device_id: &str) -> ControlMessage {
    ControlMessage::SyncPropose {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        proposal: "proposal".to_string(),
    }
}

#[test]
fn a_departing_device_keeps_only_record_exchange_in_its_space() {
    let (admission, open, closed) = admission(&BTreeSet::new());
    let admission = admission
        .served_by("device-1")
        .with_departing(open, &["device-3".to_string()]);
    let third = fingerprint_hex(&[3; 32]);
    for request in [hello(&open, "device-3"), propose(&open, "device-3")] {
        assert_eq!(
            admission.request(&third, &request),
            Err(MemberRefusal::Removed),
            "{request:?}"
        );
    }
    assert_eq!(
        admission.request(&third, &record_get(&open, "device-3")),
        Ok(())
    );
    assert_eq!(
        admission.request(&fingerprint_hex(&[5; 32]), &hello(&closed, "device-5")),
        Ok(()),
        "a removal pending in one space leaves the others"
    );
}

#[test]
fn a_shared_space_takes_proposals_only_at_its_anchor_and_no_forwards() {
    let third = fingerprint_hex(&[3; 32]);
    let (unnamed, open, _) = admission(&BTreeSet::new());
    assert_eq!(
        unnamed.request(&third, &propose(&open, "device-3")),
        Err(MemberRefusal::Proposal),
        "a listener that names no device anchors nothing"
    );
    let (elsewhere, _, _) = admission(&BTreeSet::new());
    assert_eq!(
        elsewhere
            .served_by("device-3")
            .request(&third, &propose(&open, "device-3")),
        Err(MemberRefusal::Proposal)
    );
    let (admission, _, _) = admission(&BTreeSet::new());
    let admission = admission.served_by("device-1").answering_forwards();
    assert_eq!(
        admission.request(&third, &propose(&open, "device-3")),
        Ok(())
    );
    assert_eq!(
        admission.request(
            &third,
            &ControlMessage::SyncForward {
                protocol_version: PROTOCOL_VERSION,
                space_id: open.to_hex(),
                device_id: "device-3".to_string(),
                settled: Vec::new(),
            }
        ),
        Err(MemberRefusal::Forward)
    );
}

#[test]
fn the_space_handshake_is_answered_for_a_device_any_space_enrolled() {
    let quarantined = BTreeSet::from(["device-5".to_string()]);
    let (admission, open, closed) = admission(&quarantined);
    let named = [open, closed];

    for index in [2, 3, 4] {
        assert_eq!(
            admission.request(
                &fingerprint_hex(&[index; 32]),
                &spaces(&format!("device-{index}"), &named)
            ),
            Ok(()),
            "device-{index}"
        );
    }
    assert_eq!(
        admission.request(&fingerprint_hex(&[3; 32]), &spaces("device-2", &named)),
        Err(MemberRefusal::DeviceMismatch)
    );
    assert_eq!(
        admission.request(&fingerprint_hex(&[6; 32]), &spaces("device-6", &named)),
        Err(MemberRefusal::Unknown)
    );
    assert_eq!(
        admission.request(&fingerprint_hex(&[5; 32]), &spaces("device-5", &named)),
        Err(MemberRefusal::Quarantined)
    );
}

#[test]
fn the_tls_handshake_admits_the_devices_of_every_space_but_the_quarantined() {
    let quarantined = BTreeSet::from(["device-5".to_string()]);
    let (admission, _, _) = admission(&quarantined);
    let expected: BTreeSet<String> = [1, 2, 3, 4]
        .into_iter()
        .map(|index: u8| fingerprint_hex(&[index; 32]))
        .collect();
    assert_eq!(admission.admitted_fingerprints(), expected);
}
