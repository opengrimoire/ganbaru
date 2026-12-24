//! The enrollment role of this device and its one transition owner.
//!
//! A device is unenrolled, a coordinator with enrolled devices of its own, a member that follows one
//! coordinator, or a member its coordinator revoked. Each role carries only the progress it can
//! hold, so a revoked device has no coordinator pin and a member never serves its own copy.

use super::{
    CoordinatorPin, PendingAcknowledgement, PendingActivation, RemovalReason,
    StoredOutgoingTransfer,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum EnrollmentRole {
    /// Enrolled nowhere. `reason` records why it last left sync, until the next enrollment.
    Unenrolled { reason: Option<RemovalReason> },
    /// Enrolls at least one device of its own and serves one vault copy at a time.
    Coordinator {
        outgoing: Option<StoredOutgoingTransfer>,
        /// The last copy a receiver activated, kept so a repeated acknowledgement is answered.
        completed: Option<PendingAcknowledgement>,
    },
    /// Follows one pinned coordinator.
    Member {
        coordinator: CoordinatorPin,
        copy: MemberCopy,
    },
    /// Its coordinator revoked this device, which must enroll again.
    Revoked,
}

/// Whether a member holds its own copy of the synced vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MemberCopy {
    /// The synced vault has not been activated here yet.
    Required,
    /// A received copy is being activated. `was_ready` is the readiness an abandoned activation
    /// returns to: whether a copy was active here before it.
    Activating {
        activation: PendingActivation,
        was_ready: bool,
    },
    /// A copy is active here. `pending_acknowledgement` names the coordinator copy whose
    /// activation the coordinator has not acknowledged yet.
    Ready {
        pending_acknowledgement: Option<PendingAcknowledgement>,
    },
}

/// A requested change of the enrollment role.
#[derive(Clone, Debug)]
pub(super) enum EnrollmentEvent {
    /// A device of its own was enrolled. Only desktop enrolls devices.
    #[cfg_attr(not(desktop), allow(dead_code))]
    PeerEnrolled,
    /// The last device of its own was removed.
    PeersEmptied,
    /// Every enrollment ends because this device left sync.
    LeaveAll { reason: Option<RemovalReason> },
    /// The device removed its coordinator.
    CoordinatorRemoved { device_id: String },
    /// The pinned coordinator answered that it revoked this device.
    CoordinatorRevoked,
    /// A coordinator enrolled this device and presented `pin`.
    CoordinatorPinned { pin: CoordinatorPin },
    /// A received copy is about to be activated here.
    ActivationStarted { activation: PendingActivation },
    /// The copy being activated is in use here. A coordinator copy then awaits its
    /// acknowledgement.
    CopyActivated { transfer_id: String },
    /// The copy being activated never replaced the vault, so the member keeps its readiness.
    ActivationAbandoned { transfer_id: String },
    /// The coordinator acknowledged the activation of `transfer_id`.
    CopyAcknowledged { transfer_id: String },
    /// The coordinator prepared a copy for one of its devices. Only desktop serves copies.
    #[cfg_attr(not(desktop), allow(dead_code))]
    OutgoingPrepared { transfer: StoredOutgoingTransfer },
    /// The coordinator released the copy `transfer_id` without an activation.
    OutgoingReleased { transfer_id: String },
    /// The receiver of the outgoing copy reported its activation.
    OutgoingActivated { completed: PendingAcknowledgement },
}

pub(super) const ACTIVE_TRANSFER_ERROR: &str =
    "finish or retry the active snapshot transfer before removing a device";

impl EnrollmentRole {
    pub(super) fn coordinator(&self) -> Option<&CoordinatorPin> {
        match self {
            Self::Member { coordinator, .. } => Some(coordinator),
            _ => None,
        }
    }

    pub(super) fn coordinator_mut(&mut self) -> Option<&mut CoordinatorPin> {
        match self {
            Self::Member { coordinator, .. } => Some(coordinator),
            _ => None,
        }
    }

    pub(super) fn copy_ready(&self) -> bool {
        matches!(
            self,
            Self::Member {
                copy: MemberCopy::Ready { .. },
                ..
            }
        )
    }

    pub(super) fn pending_acknowledgement(&self) -> Option<&PendingAcknowledgement> {
        match self {
            Self::Member {
                copy:
                    MemberCopy::Ready {
                        pending_acknowledgement,
                    },
                ..
            } => pending_acknowledgement.as_ref(),
            _ => None,
        }
    }

    pub(super) fn outgoing(&self) -> Option<&StoredOutgoingTransfer> {
        match self {
            Self::Coordinator { outgoing, .. } => outgoing.as_ref(),
            _ => None,
        }
    }

    pub(super) fn activation(&self) -> Option<(&PendingActivation, bool)> {
        match self {
            Self::Member {
                copy:
                    MemberCopy::Activating {
                        activation,
                        was_ready,
                    },
                ..
            } => Some((activation, *was_ready)),
            _ => None,
        }
    }

    pub(super) fn completed(&self) -> Option<&PendingAcknowledgement> {
        match self {
            Self::Coordinator { completed, .. } => completed.as_ref(),
            _ => None,
        }
    }

    /// Whether a snapshot transfer in flight must finish before any enrollment can end.
    pub(super) fn has_active_transfer(&self) -> bool {
        self.pending_acknowledgement().is_some() || self.outgoing().is_some()
    }
}

/// Returns the role `event` leads to from `role`, or why the move is refused.
pub(super) fn transition(
    role: &EnrollmentRole,
    event: EnrollmentEvent,
) -> Result<EnrollmentRole, String> {
    use EnrollmentEvent as Event;
    use EnrollmentRole as Role;
    match (role, event) {
        (Role::Member { .. }, Event::PeerEnrolled) => {
            Err("a device enrolled with a coordinator cannot enroll devices of its own".to_string())
        }
        (Role::Coordinator { .. }, Event::PeerEnrolled) => Ok(role.clone()),
        (Role::Unenrolled { .. } | Role::Revoked, Event::PeerEnrolled) => Ok(Role::Coordinator {
            outgoing: None,
            completed: None,
        }),
        (Role::Coordinator { outgoing: Some(_), .. }, Event::PeersEmptied) => {
            Err(ACTIVE_TRANSFER_ERROR.to_string())
        }
        (Role::Coordinator { .. }, Event::PeersEmptied) => Ok(Role::Unenrolled { reason: None }),
        (_, Event::PeersEmptied) => Err("this device enrolls no devices of its own".to_string()),
        (_, Event::LeaveAll { .. }) if role.has_active_transfer() => {
            Err(ACTIVE_TRANSFER_ERROR.to_string())
        }
        (_, Event::LeaveAll { reason }) => Ok(Role::Unenrolled { reason }),
        (_, Event::CoordinatorRemoved { .. }) if role.has_active_transfer() => {
            Err(ACTIVE_TRANSFER_ERROR.to_string())
        }
        (Role::Member { coordinator, .. }, Event::CoordinatorRemoved { device_id })
            if coordinator.device_id == device_id =>
        {
            Ok(Role::Unenrolled { reason: None })
        }
        (_, Event::CoordinatorRemoved { .. }) => {
            Err("enrolled device was not found".to_string())
        }
        (Role::Member { .. }, Event::CoordinatorRevoked) => Ok(Role::Revoked),
        (_, Event::CoordinatorRevoked) => {
            Err("coordinator changed before revocation could be applied".to_string())
        }
        (Role::Unenrolled { .. } | Role::Revoked, Event::CoordinatorPinned { pin }) => {
            Ok(Role::Member {
                coordinator: pin,
                copy: MemberCopy::Required,
            })
        }
        (Role::Member { coordinator, copy }, Event::CoordinatorPinned { mut pin })
            if coordinator.device_id == pin.device_id
                && coordinator.vault_id == pin.vault_id
                && coordinator.certificate_fingerprint == pin.certificate_fingerprint =>
        {
            // Re-enrolling with the same coordinator and vault keeps its copy and what its exchanges
            // reported.
            pin.reported_endpoints = coordinator.reported_endpoints.clone();
            Ok(Role::Member {
                coordinator: pin,
                copy: copy.clone(),
            })
        }
        (Role::Member { .. }, Event::CoordinatorPinned { .. }) => Err(
            "this device is already enrolled with another coordinator; remove it from sync before enrolling with a different coordinator"
                .to_string(),
        ),
        (Role::Coordinator { .. }, Event::CoordinatorPinned { .. }) => Err(
            "remove coordinated devices before enrolling this device with another coordinator"
                .to_string(),
        ),
        (Role::Member { coordinator, copy }, Event::ActivationStarted { activation }) => {
            let was_ready = match copy {
                MemberCopy::Required => false,
                MemberCopy::Ready {
                    pending_acknowledgement: None,
                } => true,
                MemberCopy::Ready {
                    pending_acknowledgement: Some(_),
                } => {
                    return Err(
                        "acknowledge the previous vault copy before activating another".to_string(),
                    );
                }
                MemberCopy::Activating { .. } => {
                    return Err("another vault copy is being activated".to_string());
                }
            };
            Ok(Role::Member {
                coordinator: coordinator.clone(),
                copy: MemberCopy::Activating {
                    activation,
                    was_ready,
                },
            })
        }
        (_, Event::ActivationStarted { .. }) => {
            Err("this device is not enrolled with a coordinator".to_string())
        }
        (
            Role::Member {
                coordinator,
                copy: MemberCopy::Activating { activation, .. },
            },
            Event::CopyActivated { transfer_id },
        ) if activation.acknowledgement.transfer_id == transfer_id => Ok(Role::Member {
            coordinator: coordinator.clone(),
            copy: MemberCopy::Ready {
                pending_acknowledgement: activation
                    .from_coordinator
                    .then(|| activation.acknowledgement.clone()),
            },
        }),
        (_, Event::CopyActivated { .. }) => {
            Err("no vault copy with this transfer is being activated".to_string())
        }
        (
            Role::Member {
                coordinator,
                copy:
                    MemberCopy::Activating {
                        activation,
                        was_ready,
                    },
            },
            Event::ActivationAbandoned { transfer_id },
        ) => {
            if activation.acknowledgement.transfer_id != transfer_id {
                return Err("abandoned activation does not match".to_string());
            }
            Ok(Role::Member {
                coordinator: coordinator.clone(),
                copy: if *was_ready {
                    MemberCopy::Ready {
                        pending_acknowledgement: None,
                    }
                } else {
                    MemberCopy::Required
                },
            })
        }
        (_, Event::ActivationAbandoned { .. }) => Ok(role.clone()),
        (
            Role::Member {
                coordinator,
                copy:
                    MemberCopy::Ready {
                        pending_acknowledgement: Some(pending),
                    },
            },
            Event::CopyAcknowledged { transfer_id },
        ) => {
            if pending.transfer_id != transfer_id {
                return Err("pending activation acknowledgement does not match".to_string());
            }
            Ok(Role::Member {
                coordinator: coordinator.clone(),
                copy: MemberCopy::Ready {
                    pending_acknowledgement: None,
                },
            })
        }
        (_, Event::CopyAcknowledged { .. }) => Ok(role.clone()),
        (
            Role::Coordinator {
                outgoing: None,
                completed,
            },
            Event::OutgoingPrepared { transfer },
        ) => Ok(Role::Coordinator {
            outgoing: Some(transfer),
            completed: completed.clone(),
        }),
        (Role::Coordinator { .. }, Event::OutgoingPrepared { .. }) => {
            Err("the coordinator is already serving a vault copy".to_string())
        }
        (_, Event::OutgoingPrepared { .. }) => {
            Err("only a coordinator with enrolled devices serves a vault copy".to_string())
        }
        (
            Role::Coordinator {
                outgoing: Some(transfer),
                completed,
            },
            Event::OutgoingReleased { transfer_id },
        ) => {
            if transfer.metadata.transfer_id != transfer_id {
                return Err("outgoing transfer identity does not match".to_string());
            }
            Ok(Role::Coordinator {
                outgoing: None,
                completed: completed.clone(),
            })
        }
        (_, Event::OutgoingReleased { .. }) => Ok(role.clone()),
        (Role::Coordinator { outgoing, .. }, Event::OutgoingActivated { completed }) => {
            if outgoing
                .as_ref()
                .is_some_and(|transfer| transfer.metadata.transfer_id != completed.transfer_id)
            {
                return Err("completed activation does not match outgoing transfer".to_string());
            }
            Ok(Role::Coordinator {
                outgoing: None,
                completed: Some(completed),
            })
        }
        (_, Event::OutgoingActivated { .. }) => {
            Err("only a coordinator with enrolled devices completes a vault copy".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{BundleMetadata, PROTOCOL_VERSION};
    use std::path::PathBuf;

    fn pin(device_id: &str) -> CoordinatorPin {
        CoordinatorPin {
            device_id: device_id.to_string(),
            device_label: None,
            endpoint: "192.168.1.20:43821".to_string(),
            vault_id: "vault-1".to_string(),
            certificate_fingerprint: "f".repeat(64),
            last_endpoint: None,
            reported_endpoints: Vec::new(),
            charter: None,
        }
    }

    fn acknowledgement(transfer_id: &str) -> PendingAcknowledgement {
        PendingAcknowledgement {
            vault_id: "vault-1".to_string(),
            device_id: "device-phone".to_string(),
            transfer_id: transfer_id.to_string(),
        }
    }

    fn transfer(transfer_id: &str) -> StoredOutgoingTransfer {
        StoredOutgoingTransfer {
            metadata: BundleMetadata {
                protocol_version: PROTOCOL_VERSION,
                compatibility: crate::protocol::test_compatibility(),
                vault_id: "vault-1".to_string(),
                device_id: "device-phone".to_string(),
                transfer_id: transfer_id.to_string(),
                archive_bytes: 42,
                archive_sha256: "a".repeat(64),
                derived_state_stale: false,
            },
            expires_at_ms: 1_000,
        }
    }

    fn member(copy: MemberCopy) -> EnrollmentRole {
        EnrollmentRole::Member {
            coordinator: pin("device-desktop"),
            copy,
        }
    }

    fn coordinator(outgoing: Option<&str>, completed: Option<&str>) -> EnrollmentRole {
        EnrollmentRole::Coordinator {
            outgoing: outgoing.map(transfer),
            completed: completed.map(acknowledgement),
        }
    }

    fn activation(transfer_id: &str, from_coordinator: bool) -> PendingActivation {
        PendingActivation {
            acknowledgement: acknowledgement(transfer_id),
            target: PathBuf::from("/vaults/Ganbaru"),
            staging: PathBuf::from("/vaults/.ganbaru.snapshot-staging"),
            from_coordinator,
        }
    }

    fn activating(transfer_id: &str, from_coordinator: bool, was_ready: bool) -> MemberCopy {
        MemberCopy::Activating {
            activation: activation(transfer_id, from_coordinator),
            was_ready,
        }
    }

    fn ready(pending: Option<&str>) -> MemberCopy {
        MemberCopy::Ready {
            pending_acknowledgement: pending.map(acknowledgement),
        }
    }

    /// One value of every role and progress combination the type can hold.
    fn every_role() -> Vec<EnrollmentRole> {
        vec![
            EnrollmentRole::Unenrolled { reason: None },
            EnrollmentRole::Unenrolled {
                reason: Some(RemovalReason::KeyProtectionLost),
            },
            coordinator(None, None),
            coordinator(Some("transfer-1"), None),
            coordinator(None, Some("transfer-0")),
            coordinator(Some("transfer-1"), Some("transfer-0")),
            member(MemberCopy::Required),
            member(ready(None)),
            member(ready(Some("transfer-1"))),
            member(activating("transfer-2", true, false)),
            member(activating("transfer-2", false, true)),
            member(activating("transfer-3", true, true)),
            EnrollmentRole::Revoked,
        ]
    }

    fn every_event() -> Vec<EnrollmentEvent> {
        vec![
            EnrollmentEvent::PeerEnrolled,
            EnrollmentEvent::PeersEmptied,
            EnrollmentEvent::LeaveAll { reason: None },
            EnrollmentEvent::LeaveAll {
                reason: Some(RemovalReason::KeyProtectionLost),
            },
            EnrollmentEvent::CoordinatorRemoved {
                device_id: "device-desktop".to_string(),
            },
            EnrollmentEvent::CoordinatorRemoved {
                device_id: "device-other".to_string(),
            },
            EnrollmentEvent::CoordinatorRevoked,
            EnrollmentEvent::CoordinatorPinned {
                pin: pin("device-desktop"),
            },
            EnrollmentEvent::CoordinatorPinned {
                pin: pin("device-other"),
            },
            EnrollmentEvent::ActivationStarted {
                activation: activation("transfer-2", true),
            },
            EnrollmentEvent::ActivationStarted {
                activation: activation("transfer-2", false),
            },
            EnrollmentEvent::CopyActivated {
                transfer_id: "transfer-2".to_string(),
            },
            EnrollmentEvent::ActivationAbandoned {
                transfer_id: "transfer-2".to_string(),
            },
            EnrollmentEvent::CopyAcknowledged {
                transfer_id: "transfer-1".to_string(),
            },
            EnrollmentEvent::CopyAcknowledged {
                transfer_id: "transfer-9".to_string(),
            },
            EnrollmentEvent::OutgoingPrepared {
                transfer: transfer("transfer-2"),
            },
            EnrollmentEvent::OutgoingReleased {
                transfer_id: "transfer-1".to_string(),
            },
            EnrollmentEvent::OutgoingReleased {
                transfer_id: "transfer-9".to_string(),
            },
            EnrollmentEvent::OutgoingActivated {
                completed: acknowledgement("transfer-1"),
            },
            EnrollmentEvent::OutgoingActivated {
                completed: acknowledgement("transfer-9"),
            },
        ]
    }

    /// Whether `role` may follow `event`, stated from the rules instead of the implementation.
    fn expected(role: &EnrollmentRole, event: &EnrollmentEvent) -> Option<EnrollmentRole> {
        use EnrollmentEvent as Event;
        use EnrollmentRole as Role;
        let active = role.has_active_transfer();
        match event {
            Event::PeerEnrolled => match role {
                Role::Member { .. } => None,
                Role::Coordinator { .. } => Some(role.clone()),
                _ => Some(coordinator(None, None)),
            },
            Event::PeersEmptied => match role {
                Role::Coordinator { outgoing: None, .. } => Some(Role::Unenrolled { reason: None }),
                _ => None,
            },
            Event::LeaveAll { reason } => (!active).then_some(Role::Unenrolled { reason: *reason }),
            Event::CoordinatorRemoved { device_id } => match role {
                Role::Member { coordinator, .. }
                    if !active && &coordinator.device_id == device_id =>
                {
                    Some(Role::Unenrolled { reason: None })
                }
                _ => None,
            },
            Event::CoordinatorRevoked => {
                matches!(role, Role::Member { .. }).then_some(Role::Revoked)
            }
            Event::CoordinatorPinned { pin: next } => match role {
                Role::Unenrolled { .. } | Role::Revoked => Some(Role::Member {
                    coordinator: next.clone(),
                    copy: MemberCopy::Required,
                }),
                Role::Member { coordinator, copy } if coordinator.device_id == next.device_id => {
                    Some(Role::Member {
                        coordinator: next.clone(),
                        copy: copy.clone(),
                    })
                }
                _ => None,
            },
            Event::ActivationStarted { activation: next } => match role {
                Role::Member {
                    coordinator,
                    copy:
                        MemberCopy::Required
                        | MemberCopy::Ready {
                            pending_acknowledgement: None,
                        },
                } => Some(Role::Member {
                    coordinator: coordinator.clone(),
                    copy: MemberCopy::Activating {
                        activation: next.clone(),
                        was_ready: role.copy_ready(),
                    },
                }),
                _ => None,
            },
            Event::CopyActivated { transfer_id } => match role.activation() {
                Some((current, _)) if &current.acknowledgement.transfer_id == transfer_id => {
                    // Only a coordinator copy has its acknowledgement retried.
                    Some(member(ready(
                        current.from_coordinator.then_some(transfer_id.as_str()),
                    )))
                }
                _ => None,
            },
            Event::ActivationAbandoned { transfer_id } => match role.activation() {
                Some((current, was_ready))
                    if &current.acknowledgement.transfer_id == transfer_id =>
                {
                    Some(member(if was_ready {
                        ready(None)
                    } else {
                        MemberCopy::Required
                    }))
                }
                Some(_) => None,
                None => Some(role.clone()),
            },
            Event::CopyAcknowledged { transfer_id } => match role.pending_acknowledgement() {
                Some(pending) if &pending.transfer_id == transfer_id => Some(member(ready(None))),
                Some(_) => None,
                None => Some(role.clone()),
            },
            Event::OutgoingPrepared { transfer: next } => match role {
                Role::Coordinator {
                    outgoing: None,
                    completed,
                } => Some(Role::Coordinator {
                    outgoing: Some(next.clone()),
                    completed: completed.clone(),
                }),
                _ => None,
            },
            Event::OutgoingReleased { transfer_id } => match role {
                Role::Coordinator {
                    outgoing: Some(current),
                    completed,
                } => (&current.metadata.transfer_id == transfer_id).then(|| Role::Coordinator {
                    outgoing: None,
                    completed: completed.clone(),
                }),
                _ => Some(role.clone()),
            },
            Event::OutgoingActivated { completed } => match role {
                Role::Coordinator { outgoing, .. }
                    if outgoing.as_ref().is_none_or(|current| {
                        current.metadata.transfer_id == completed.transfer_id
                    }) =>
                {
                    Some(Role::Coordinator {
                        outgoing: None,
                        completed: Some(completed.clone()),
                    })
                }
                _ => None,
            },
        }
    }

    #[test]
    fn every_role_and_event_pair_follows_the_link_rules() {
        for role in every_role() {
            for event in every_event() {
                let outcome = transition(&role, event.clone()).ok();
                assert_eq!(outcome, expected(&role, &event), "{role:?} after {event:?}");
            }
        }
    }

    #[test]
    fn no_enrollment_ends_while_a_snapshot_transfer_is_in_flight() {
        for role in [
            coordinator(Some("transfer-1"), None),
            member(ready(Some("transfer-1"))),
        ] {
            for event in [
                EnrollmentEvent::LeaveAll { reason: None },
                EnrollmentEvent::CoordinatorRemoved {
                    device_id: "device-desktop".to_string(),
                },
                EnrollmentEvent::PeersEmptied,
            ] {
                assert!(transition(&role, event).is_err(), "{role:?}");
            }
        }
    }

    #[test]
    fn re_enrolling_with_the_same_coordinator_keeps_the_copy_and_reported_contact() {
        let mut reported = pin("device-desktop");
        reported.reported_endpoints = vec!["192.168.1.21:43821".to_string()];
        let role = EnrollmentRole::Member {
            coordinator: reported,
            copy: ready(None),
        };
        let re_enrolled = transition(
            &role,
            EnrollmentEvent::CoordinatorPinned {
                pin: pin("device-desktop"),
            },
        )
        .expect("relink");
        assert!(re_enrolled.copy_ready());
        assert_eq!(
            re_enrolled.coordinator().expect("pin").reported_endpoints,
            vec!["192.168.1.21:43821".to_string()]
        );
    }

    #[test]
    fn a_revoked_member_must_take_a_new_copy() {
        let revoked = transition(
            &member(ready(Some("transfer-1"))),
            EnrollmentEvent::CoordinatorRevoked,
        )
        .expect("revoke");
        assert_eq!(revoked, EnrollmentRole::Revoked);
        let re_enrolled = transition(
            &revoked,
            EnrollmentEvent::CoordinatorPinned {
                pin: pin("device-other"),
            },
        )
        .expect("enroll again");
        assert!(!re_enrolled.copy_ready());
    }

    #[test]
    fn an_activation_ends_ready_or_back_where_it_started() {
        for start in [MemberCopy::Required, ready(None)] {
            for from_coordinator in [false, true] {
                let activating = transition(
                    &member(start.clone()),
                    EnrollmentEvent::ActivationStarted {
                        activation: activation("transfer-2", from_coordinator),
                    },
                )
                .expect("start");
                assert!(!activating.copy_ready());
                assert!(!activating.has_active_transfer());
                let abandoned = transition(
                    &activating,
                    EnrollmentEvent::ActivationAbandoned {
                        transfer_id: "transfer-2".to_string(),
                    },
                )
                .expect("abandon");
                assert_eq!(abandoned, member(start.clone()));
                let activated = transition(
                    &activating,
                    EnrollmentEvent::CopyActivated {
                        transfer_id: "transfer-2".to_string(),
                    },
                )
                .expect("activate");
                assert!(activated.copy_ready());
                assert_eq!(
                    activated.pending_acknowledgement().is_some(),
                    from_coordinator
                );
            }
        }
    }
}
