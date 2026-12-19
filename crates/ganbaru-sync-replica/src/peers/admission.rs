//! Admission to a member's sync listener, decided from the local selected authorization log.
//!
//! A listener accepts the TLS certificates of devices the selected log enrolled and this
//! installation did not quarantine. A device the log removed is served record exchange only.
//! A non-anchor listener serves only sync requests, so pairing, snapshot, and contact
//! requests are refused there.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{SpaceId, device_id_matches};
use ganbaru_sync_network::protocol::ControlMessage;

use crate::wire::DEVICE_HELD;

/// Why a member listener turned a connection or request away. Each code names the reason
/// without echoing keys or certificates, so it can be logged and sent as is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRefusal {
    /// The certificate belongs to no device the selected log enrolled.
    Unknown,
    /// The selected log removed the device.
    Removed,
    /// A frozen anchor handover contest holds the device: a branch that is not effective
    /// removes it, so it keeps record exchange and gets no vault data until the contest
    /// resolves.
    Held,
    /// This installation quarantined the device.
    Quarantined,
    /// The request names a different device than the certificate's enrollment.
    DeviceMismatch,
    /// The request names a vault this listener does not serve.
    VaultMismatch,
    /// The request is not a sync request, which is all a non-anchor listener serves.
    NotSync,
    /// The request proposes an authorization change to a listener that is not the anchor, so
    /// only the anchor's signed answer can be final.
    Proposal,
    /// The request asks for proposals held for the anchor, which only the coordinator holds.
    Forward,
    /// The listener cannot read the selected log or quarantine now, so it admits no one until
    /// it can.
    Unavailable,
}

impl MemberRefusal {
    /// The stable error code a refused request is answered with.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "member_unknown",
            Self::Removed => "member_removed",
            Self::Held => DEVICE_HELD,
            Self::Quarantined => "member_quarantined",
            Self::DeviceMismatch => "member_device_mismatch",
            Self::VaultMismatch => "vault_mismatch",
            Self::NotSync => "sync_only",
            Self::Proposal => "proposals_to_anchor",
            Self::Forward => "forwards_to_coordinator",
            Self::Unavailable => "admission_unavailable",
        }
    }

    /// A short description for logs and error replies.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Unknown => "the certificate belongs to no enrolled device",
            Self::Removed => "the device was removed from the vault",
            Self::Held => {
                "an anchor handover contest holds this device's data until it is resolved"
            }
            Self::Quarantined => "this device quarantined the peer",
            Self::DeviceMismatch => "the request names another device than its certificate",
            Self::VaultMismatch => "this listener serves a different vault",
            Self::NotSync => "this listener serves only sync requests",
            Self::Proposal => "authorization proposals go to the anchor",
            Self::Forward => "held proposals are collected from the coordinator",
            Self::Unavailable => "this listener cannot read its admission now",
        }
    }

    /// Whether the refused peer may ask again later and be answered.
    /// That holds for a hold, which ends with its contest, and for an unreadable admission;
    /// every other refusal stands until the log or the request changes.
    pub fn retryable(self) -> bool {
        matches!(self, Self::Held | Self::Unavailable)
    }
}

/// A device the selected log enrolled, by certificate fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Enrolled {
    device_id: String,
    removed: bool,
    held: bool,
}

/// The devices `view` enrolled, removed ones included, by certificate fingerprint. A device
/// whose id does not derive from its certificate is left out, so it is never admitted.
fn enrollments(view: &AuthorizationView) -> BTreeMap<String, Enrolled> {
    view.devices
        .iter()
        .filter(|device| device_id_matches(&device.device_id, &device.tls_fingerprint))
        .map(|device| {
            (
                fingerprint_hex(&device.tls_fingerprint),
                Enrolled {
                    device_id: device.device_id.clone(),
                    removed: device.removed_revision.is_some(),
                    held: device.held,
                },
            )
        })
        .collect()
}

/// The admission decisions of one listener for one vault, built from the selected log of each
/// space the vault holds and the device-local quarantine. Rebuild it whenever either changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAdmission {
    vault_id: String,
    /// The personal space of the vault.
    space: SpaceId,
    /// The devices the personal space enrolled.
    by_fingerprint: BTreeMap<String, Enrolled>,
    /// The devices each shared space enrolled.
    shared: BTreeMap<SpaceId, BTreeMap<String, Enrolled>>,
    /// The anchor device each shared space's selected log names.
    shared_anchors: BTreeMap<SpaceId, String>,
    /// The shared spaces whose log binds a member child space this listener's device anchors.
    child_parents: BTreeSet<SpaceId>,
    quarantined: BTreeSet<String>,
    anchor_device_id: String,
    /// The device whose listener this admission serves, once [`Self::served_by`] names it.
    own_device_id: Option<String>,
    takes_proposals: bool,
    answers_forwards: bool,
}

impl MemberAdmission {
    /// Admission for `vault_id` from the selected authorization state of its personal space
    /// and the devices this installation quarantined. It takes no proposals until
    /// [`Self::served_by`] names the anchor.
    pub fn new(vault_id: &str, view: &AuthorizationView, quarantined: &BTreeSet<String>) -> Self {
        Self {
            vault_id: vault_id.to_string(),
            space: SpaceId::personal(vault_id),
            by_fingerprint: enrollments(view),
            shared: BTreeMap::new(),
            shared_anchors: BTreeMap::new(),
            child_parents: BTreeSet::new(),
            quarantined: quarantined.clone(),
            anchor_device_id: view.anchor_device_id.clone(),
            own_device_id: None,
            takes_proposals: false,
            answers_forwards: false,
        }
    }

    /// Adds the shared space `space` with its selected authorization state, so requests that
    /// name it are answered for the devices that state enrolled. A space that is not added is
    /// answered like one that enrolls no one.
    #[must_use]
    pub fn with_space(mut self, space: SpaceId, view: &AuthorizationView) -> Self {
        if space != self.space {
            self.shared.insert(space, enrollments(view));
            self.shared_anchors
                .insert(space, view.anchor_device_id.clone());
        }
        self
    }

    /// Marks `departing` as removed in the shared space `space`: the devices a pending removal
    /// at its selected head names, every device of a removed person among them. They keep
    /// record exchange, which is how they learn the removal, and get nothing else, although the
    /// removal completes only once the anchor's key epoch follows it.
    #[must_use]
    pub fn with_departing(mut self, space: SpaceId, departing: &[String]) -> Self {
        if let Some(devices) = self.shared.get_mut(&space) {
            for enrolled in devices.values_mut() {
                if departing.contains(&enrolled.device_id) {
                    enrolled.removed = true;
                }
            }
        }
        self
    }

    /// Marks `parent` as the parent of a member child space this listener's device founded and
    /// anchors, so the parent's members ask it, over the parent's channel, to enroll them in
    /// that child.
    #[must_use]
    pub fn anchoring_child_of(mut self, parent: SpaceId) -> Self {
        self.child_parents.insert(parent);
        self
    }

    /// The admission of the listener of `own_device_id`, which takes authorization proposals
    /// for each space whose selected log names it as the anchor.
    #[must_use]
    pub fn served_by(mut self, own_device_id: &str) -> Self {
        self.takes_proposals = self.anchor_device_id == own_device_id;
        self.own_device_id = Some(own_device_id.to_string());
        self
    }

    /// Whether the listener answers proposals for `space`, because it anchors that space's log.
    fn anchors(&self, space: &SpaceId) -> bool {
        if *space == self.space {
            return self.takes_proposals;
        }
        self.own_device_id
            .as_ref()
            .is_some_and(|own| self.shared_anchors.get(space) == Some(own))
    }

    /// The admission of a server listener, which hands the proposals it holds to the anchor
    /// because the anchor cannot reach them anywhere else: a server dials no one.
    #[must_use]
    pub fn answering_forwards(mut self) -> Self {
        self.answers_forwards = true;
        self
    }

    /// Whether the listener answers authorization proposals, because it anchors the log.
    pub fn takes_proposals(&self) -> bool {
        self.takes_proposals
    }

    /// The certificate fingerprints a TLS handshake may complete with, in the lowercase hex
    /// form of [`ganbaru_sync_network::pairing::certificate_fingerprint`]: the devices of every
    /// space. A removed device still completes it, for record exchange only.
    pub fn admitted_fingerprints(&self) -> BTreeSet<String> {
        std::iter::once(&self.by_fingerprint)
            .chain(self.shared.values())
            .flatten()
            .filter(|(_, enrolled)| !self.quarantined.contains(&enrolled.device_id))
            .map(|(fingerprint, _)| fingerprint.clone())
            .collect()
    }

    /// The certificate fingerprints of the devices the shared spaces enrolled and this
    /// installation did not quarantine: other people's devices, which a coordinator listener
    /// admits for those spaces alone.
    pub fn shared_fingerprints(&self) -> BTreeSet<String> {
        self.shared
            .values()
            .flatten()
            .filter(|(_, enrolled)| !self.quarantined.contains(&enrolled.device_id))
            .map(|(fingerprint, _)| fingerprint.clone())
            .collect()
    }

    /// Whether a connection whose certificate pairing does not link may have `request`
    /// answered: [`Self::request`] for a request that names a shared space, or the space
    /// handshake, which the hub answers with the spaces that name the device. A request for
    /// the personal space needs an enrolled device.
    pub fn person_request(
        &self,
        fingerprint: &str,
        request: &ControlMessage,
    ) -> Result<(), MemberRefusal> {
        if let Some((space_id, _)) = request.sync_peer()
            && SpaceId::from_hex(space_id).is_none_or(|space| space == self.space)
        {
            return Err(MemberRefusal::Unknown);
        }
        self.request(fingerprint, request)
    }

    /// The device of the personal space a certificate with `fingerprint` belongs to, if it may
    /// connect.
    pub fn certificate(&self, fingerprint: &str) -> Result<&str, MemberRefusal> {
        self.enrolled_in(&self.by_fingerprint, fingerprint, false)
    }

    /// The device among `devices` a certificate with `fingerprint` belongs to, if its request
    /// may be answered: a removed device only for record exchange, a quarantined one never.
    fn enrolled_in<'a>(
        &self,
        devices: &'a BTreeMap<String, Enrolled>,
        fingerprint: &str,
        record_exchange: bool,
    ) -> Result<&'a str, MemberRefusal> {
        let enrolled = devices.get(fingerprint).ok_or(MemberRefusal::Unknown)?;
        if enrolled.removed && !record_exchange {
            return Err(MemberRefusal::Removed);
        }
        if self.quarantined.contains(&enrolled.device_id) {
            return Err(MemberRefusal::Quarantined);
        }
        Ok(&enrolled.device_id)
    }

    /// Whether the selected log of the personal space holds the device a certificate with
    /// `fingerprint` belongs to, because a frozen anchor handover contest removes it on a
    /// branch that is not effective.
    pub fn is_held(&self, fingerprint: &str) -> bool {
        self.by_fingerprint
            .get(fingerprint)
            .is_some_and(|enrolled| enrolled.held)
    }

    /// Whether a connection whose certificate has `fingerprint` may receive a snapshot copy of
    /// `vault_id` for `device_id`: only a device the selected log of the personal space
    /// enrolled, did not remove, and does not hold, that this installation did not quarantine,
    /// asking for itself in this vault. A removed or held device gets no copy, unlike record
    /// exchange, and neither does a device only a shared space enrolled.
    pub fn bootstrap(
        &self,
        fingerprint: &str,
        vault_id: &str,
        device_id: &str,
    ) -> Result<(), MemberRefusal> {
        let enrolled = self.certificate(fingerprint)?;
        if vault_id != self.vault_id {
            return Err(MemberRefusal::VaultMismatch);
        }
        if device_id != enrolled {
            return Err(MemberRefusal::DeviceMismatch);
        }
        if self.is_held(fingerprint) {
            return Err(MemberRefusal::Held);
        }
        Ok(())
    }

    /// Whether a connection whose certificate has `fingerprint` may have `request` answered:
    /// a sync request that names a space this listener holds and the device the certificate
    /// enrolled in that space, and only record exchange when the space's selected log removed
    /// that device. A space the listener does not hold is answered like one that never
    /// enrolled the device. The space handshake names no space and is answered for a device
    /// any space enrolled. A proposal or adopted list is answered only by the listener of the
    /// anchor of the space it names, a child enrollment also by the listener of a device that
    /// anchors a member child space of it, and a forward request never, since the coordinator
    /// holds proposals for an anchor that is not reachable directly. A phone runs a member
    /// listener only while the app is in the foreground.
    pub fn request(
        &self,
        fingerprint: &str,
        request: &ControlMessage,
    ) -> Result<(), MemberRefusal> {
        if let ControlMessage::SyncSpaces { device_id, .. } = request {
            return self.handshake(fingerprint, device_id);
        }
        let (space_id, device_id) = request.sync_peer().ok_or(MemberRefusal::NotSync)?;
        let space = SpaceId::from_hex(space_id).ok_or(MemberRefusal::Unknown)?;
        let personal = space == self.space;
        let devices = if personal {
            &self.by_fingerprint
        } else {
            self.shared.get(&space).ok_or(MemberRefusal::Unknown)?
        };
        let enrolled = self.enrolled_in(devices, fingerprint, request.is_record_exchange())?;
        match request {
            ControlMessage::SyncChildEnroll { .. }
                if !self.anchors(&space) && !self.child_parents.contains(&space) =>
            {
                return Err(MemberRefusal::Proposal);
            }
            ControlMessage::SyncPropose { .. } | ControlMessage::SyncAdoptedChildren { .. }
                if !self.anchors(&space) =>
            {
                return Err(MemberRefusal::Proposal);
            }
            ControlMessage::SyncForward { .. } if !(personal && self.answers_forwards) => {
                return Err(MemberRefusal::Forward);
            }
            _ => {}
        }
        if device_id != enrolled {
            return Err(MemberRefusal::DeviceMismatch);
        }
        Ok(())
    }

    /// Whether a connection whose certificate has `fingerprint` may have its space handshake
    /// as `device_id` answered: some space enrolled that device with this certificate, and
    /// this installation did not quarantine it. The hub then answers only the spaces that
    /// name the device.
    fn handshake(&self, fingerprint: &str, device_id: &str) -> Result<(), MemberRefusal> {
        let mut refusal = MemberRefusal::Unknown;
        for enrolled in std::iter::once(&self.by_fingerprint)
            .chain(self.shared.values())
            .filter_map(|devices| devices.get(fingerprint))
        {
            if enrolled.device_id == device_id {
                return if self.quarantined.contains(device_id) {
                    Err(MemberRefusal::Quarantined)
                } else {
                    Ok(())
                };
            }
            refusal = MemberRefusal::DeviceMismatch;
        }
        Err(refusal)
    }
}

/// The lowercase hex form of a SHA-256 certificate fingerprint, as pairing pins it.
pub fn fingerprint_hex(fingerprint: &[u8; 32]) -> String {
    fingerprint
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
