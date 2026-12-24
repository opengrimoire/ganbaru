//! Who moves the pointer a parent space keeps to the anchor of a member child space.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::SpaceId;

use super::{AuthState, DeviceState};

impl AuthState {
    /// The person whose device the log names as the anchor of the member child space `space`,
    /// with the revision that named it: the last child anchor entry, or the bind for the
    /// founder. `None` when the log binds no such child.
    pub(super) fn child_holder(&self, space: &SpaceId) -> Option<(PersonPublicKey, u64)> {
        let (revision, bind) = self
            .binds
            .iter()
            .find(|(_, bind)| bind.space == *space && bind.founder.is_some())?;
        match &bind.anchor {
            Some(pointer) => {
                let device = self.devices.get(&pointer.device_id)?;
                Some((device.person, pointer.recorded))
            }
            None => Some((bind.founder.as_ref()?.person, *revision)),
        }
    }

    /// The device `device_id` while it and its person are live.
    pub(super) fn member_device(&self, device_id: &str) -> Option<&DeviceState> {
        self.devices
            .get(device_id)
            .filter(|device| device.removed.is_none() && self.person_live(&device.person))
    }

    /// Whether the live device `signer` may point the member child space `space` at the device
    /// `target`. The person the log names as the child's holder moves the pointer from any of
    /// their devices. Once that person left the space, a later return included, the target
    /// points the child at itself.
    pub(super) fn may_point_child(&self, space: &SpaceId, signer: &str, target: &str) -> bool {
        let Some((holder, recorded)) = self.child_holder(space) else {
            return false;
        };
        let Some(device) = self.member_device(signer) else {
            return false;
        };
        device.person == holder || (signer == target && !self.member_since(&holder, recorded))
    }

    /// Whether `person` is a member and has been one at every revision after `revision`.
    fn member_since(&self, person: &PersonPublicKey, revision: u64) -> bool {
        self.person_live(person)
            && self.people.get(person).is_none_or(|held| {
                !held
                    .history
                    .iter()
                    .any(|(changed, _, member)| *changed > revision && !member)
            })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use ganbaru_contacts::PersonKeyPair;
    use ganbaru_sync_contracts::{
        AdminKeyPair, Capabilities, Charter, DeviceKeyPair, DeviceKind, DeviceRole, RowKey,
        ScopeKind, ScopeRoot, SpaceKind, SpaceMembership, sign_charter,
    };

    use super::super::{BindFounder, BindState, ChildAnchorPointer, Grant, PersonState};
    use super::*;

    const CHILD: SpaceId = SpaceId::from_bytes([7; 16]);
    /// The revision that binds the child.
    const BOUND: u64 = 5;
    const BOB_DESKTOP: &str = "bob-desktop";
    const BOB_LAPTOP: &str = "bob-laptop";
    const CAROL_DESKTOP: &str = "carol-desktop";
    const DAVE_DESKTOP: &str = "dave-desktop";

    fn key(seed: u8) -> PersonPublicKey {
        PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
    }

    fn device_key(seed: u8) -> DeviceKeyPair {
        DeviceKeyPair::from_seed(&[seed; 32]).unwrap()
    }

    fn member() -> PersonState {
        PersonState {
            direct: Some(Grant {
                capabilities: Capabilities::COMMENT,
                expires_at_ms: None,
            }),
            history: vec![(1, Capabilities::COMMENT, true)],
            ..PersonState::default()
        }
    }

    /// A parent space Alice owns, with Bob, who founded the child on his desktop, Carol, and
    /// Dave as members.
    fn parent() -> AuthState {
        let alice = PersonKeyPair::from_seed(&[1; 32]).unwrap();
        let admin = AdminKeyPair::from_seed(&[2; 32]).unwrap().public_key();
        let charter = sign_charter(
            &Charter {
                space: SpaceId::from_bytes([6; 16]),
                founder: alice.public_key(),
                kind: SpaceKind::Personal,
                anchor_device_id: "alice-desktop".to_owned(),
                anchor_device_key: device_key(1).public_key(),
                anchor_tls_fingerprint: [0; 32],
                anchor_admin_key: admin,
                recovery_admin_key: admin,
                discovery_key: [4; 32],
                created_at_ms: 1,
            },
            &alice,
        )
        .unwrap();
        let mut state = AuthState::from_charter(&charter, Arc::default());
        for (label, person, seed) in [
            (BOB_DESKTOP, 11, 21),
            (BOB_LAPTOP, 11, 22),
            (CAROL_DESKTOP, 12, 23),
            (DAVE_DESKTOP, 13, 24),
        ] {
            Arc::make_mut(&mut state.people).insert(key(person), member());
            state.devices.insert(
                label.to_owned(),
                DeviceState::enrolled(
                    device_key(seed).public_key(),
                    [0; 32],
                    None,
                    DeviceKind::Desktop,
                    DeviceRole::Member,
                    2,
                    key(person),
                    &alice.public_key(),
                ),
            );
        }
        Arc::make_mut(&mut state.binds).insert(
            BOUND,
            BindState {
                space: CHILD,
                root: ScopeRoot {
                    kind: ScopeKind::ChatChannel,
                    key: RowKey::new("channel").unwrap(),
                },
                membership: Some(SpaceMembership::Explicit),
                charter_digest: Some([9; 32]),
                cutoffs: BTreeMap::new(),
                created_at_ms: 1,
                founder: Some(BindFounder {
                    person: key(11),
                    device_id: BOB_DESKTOP.to_owned(),
                }),
                anchor: None,
            },
        );
        state
    }

    /// Ends `person`'s grant at `left` and admits them again at `returned` when it is given.
    fn leaves(state: &mut AuthState, person: u8, left: u64, returned: Option<u64>) {
        let people = Arc::make_mut(&mut state.people);
        let held = people.get_mut(&key(person)).unwrap();
        held.history.push((left, Capabilities::NONE, false));
        match returned {
            Some(revision) => held.history.push((revision, Capabilities::COMMENT, true)),
            None => held.direct = None,
        }
    }

    fn point_at(state: &mut AuthState, device_id: &str, recorded: u64) {
        Arc::make_mut(&mut state.binds)
            .get_mut(&BOUND)
            .unwrap()
            .anchor = Some(ChildAnchorPointer {
            device_id: device_id.to_owned(),
            epoch: 1,
            recorded,
        });
    }

    #[test]
    fn every_device_of_the_holder_moves_the_pointer() {
        let mut state = parent();
        for signer in [BOB_DESKTOP, BOB_LAPTOP] {
            assert!(state.may_point_child(&CHILD, signer, CAROL_DESKTOP));
            assert!(state.may_point_child(&CHILD, signer, BOB_LAPTOP));
        }
        assert!(!state.may_point_child(&CHILD, CAROL_DESKTOP, CAROL_DESKTOP));

        point_at(&mut state, CAROL_DESKTOP, 8);
        assert!(state.may_point_child(&CHILD, CAROL_DESKTOP, DAVE_DESKTOP));
        for signer in [BOB_DESKTOP, DAVE_DESKTOP] {
            assert!(!state.may_point_child(&CHILD, signer, signer));
        }
    }

    #[test]
    fn the_new_anchor_points_the_child_at_itself_once_the_holder_left() {
        let mut state = parent();
        leaves(&mut state, 11, 8, None);
        assert!(state.may_point_child(&CHILD, CAROL_DESKTOP, CAROL_DESKTOP));
        assert!(!state.may_point_child(&CHILD, CAROL_DESKTOP, DAVE_DESKTOP));
        assert!(!state.may_point_child(&CHILD, BOB_DESKTOP, BOB_DESKTOP));
    }

    #[test]
    fn a_return_of_the_holder_does_not_hold_the_pointer_back() {
        let mut state = parent();
        leaves(&mut state, 11, 8, Some(9));
        assert!(state.may_point_child(&CHILD, CAROL_DESKTOP, CAROL_DESKTOP));

        // A departure older than the pointer says nothing about the person it names now.
        point_at(&mut state, BOB_LAPTOP, 10);
        assert!(!state.may_point_child(&CHILD, CAROL_DESKTOP, CAROL_DESKTOP));
    }

    #[test]
    fn a_removed_device_moves_no_pointer() {
        let mut state = parent();
        state.devices.get_mut(BOB_LAPTOP).unwrap().removed = Some(8);
        assert!(!state.may_point_child(&CHILD, BOB_LAPTOP, BOB_DESKTOP));
        assert!(state.may_point_child(&CHILD, BOB_DESKTOP, CAROL_DESKTOP));
    }

    #[test]
    fn a_space_the_log_does_not_bind_has_no_pointer_to_move() {
        let other = SpaceId::from_bytes([8; 16]);
        assert!(!parent().may_point_child(&other, BOB_DESKTOP, BOB_DESKTOP));
    }
}
