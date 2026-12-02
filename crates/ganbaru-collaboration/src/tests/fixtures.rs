//! People, devices, a shared space, and an inviting ledger for the tests.

use crate::acceptance::{AcceptingDevice, SignedAcceptance, accept_invitation};
use crate::invitation::AnchorAddress;
use crate::ledger::{
    InvitationDraft, InvitationLedger, InviteeStanding, InviterDevice, InviterStanding, Issued,
};
use crate::scopes::ShareableScopes;
use ganbaru_contacts::{
    CardMailbox, ContactCard, PersonKeyPair, PersonPublicKey, RelayAddress, SignedCard, sign_card,
};
use ganbaru_sync_contracts::{
    AdminKeyPair, Capabilities, Charter, DeviceCertificate, DeviceKeyPair, DeviceKind,
    EncryptionKeyPair, RowKey, ScopeKind, ScopeRoot, SignedCharter, SignedDeviceCertificate,
    SpaceId, SpaceKind, device_id_for_fingerprint, sign_charter, sign_device_certificate,
    tls_fingerprint,
};

/// The tests' clock.
pub(super) const NOW: i64 = 1_790_000_000_000;
/// One day in milliseconds.
pub(super) const DAY: i64 = 86_400_000;

std::thread_local! {
    /// Seeds handed out so far on this test's thread.
    static SEEDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A key seed distinct from every earlier one of the same test, and the same on every run, so
/// a failing test replays with the same keys. Each test runs on its own thread.
fn next_seed() -> [u8; 32] {
    let count = SEEDS.with(|seeds| {
        let count = seeds.get() + 1;
        seeds.set(count);
        count
    });
    let mut seed = [0x5e; 32];
    seed[..8].copy_from_slice(&count.to_be_bytes());
    seed
}

/// A person key distinct from the test's other keys.
pub(super) fn person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&next_seed()).unwrap()
}

/// A device with its certificate and TLS identity.
pub(super) struct Device {
    pub(super) key: DeviceKeyPair,
    pub(super) certificate: SignedDeviceCertificate,
    pub(super) tls_certificate: Vec<u8>,
    pub(super) tls_key: Vec<u8>,
}

impl Device {
    /// A desktop device of `owner` with a fresh TLS identity.
    pub(super) fn of(owner: &PersonKeyPair) -> Self {
        let key = DeviceKeyPair::from_seed(&next_seed()).unwrap();
        let (tls_certificate, tls_key) = tls_identity();
        let fingerprint = tls_fingerprint(&tls_certificate);
        let certificate = sign_device_certificate(
            &DeviceCertificate {
                person_key: owner.public_key(),
                device_id: device_id_for_fingerprint(&fingerprint).unwrap(),
                device_key: key.public_key(),
                tls_fingerprint: fingerprint,
                encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
                device_kind: DeviceKind::Desktop,
                issued_at_ms: NOW - DAY,
            },
            owner,
        )
        .unwrap();
        Self {
            key,
            certificate,
            tls_certificate,
            tls_key,
        }
    }

    /// The device as an inviter.
    pub(super) fn inviter(&self) -> InviterDevice<'_> {
        InviterDevice {
            device: &self.key,
            certificate: self.certificate.clone(),
        }
    }

    /// The device as the accepting device of an invitation.
    pub(super) fn accepting(&self) -> AcceptingDevice<'_> {
        AcceptingDevice {
            device: &self.key,
            certificate: self.certificate.clone(),
            tls_certificate: self.tls_certificate.clone(),
            tls_private_key_pkcs8: &self.tls_key,
        }
    }
}

/// A fresh ECDSA P-256 TLS identity: the DER certificate and its PKCS #8 key.
fn tls_identity() -> (Vec<u8>, Vec<u8>) {
    let key = rcgen::KeyPair::generate().unwrap();
    let params = rcgen::CertificateParams::new(vec!["ganbaru-device.local".to_string()]).unwrap();
    let certificate = params.self_signed(&key).unwrap().der().to_vec();
    (certificate, key.serialize_der())
}

/// A shared space of `founder` rooted at a scope of `kind`, anchored on `anchor`.
pub(super) fn shared_charter(
    founder: &PersonKeyPair,
    anchor: &Device,
    kind: ScopeKind,
    root_key: &str,
) -> SignedCharter {
    let parent = SpaceId::personal("vault-founder");
    let mut charter = Charter {
        space: parent,
        founder: founder.public_key(),
        kind: SpaceKind::Shared {
            parent,
            root: ScopeRoot {
                kind,
                key: RowKey::new(root_key).unwrap(),
            },
        },
        anchor_device_id: anchor.certificate.certificate.device_id.clone(),
        anchor_device_key: anchor.key.public_key(),
        anchor_tls_fingerprint: anchor.certificate.certificate.tls_fingerprint,
        anchor_admin_key: AdminKeyPair::from_seed(&next_seed()).unwrap().public_key(),
        recovery_admin_key: AdminKeyPair::from_seed(&next_seed()).unwrap().public_key(),
        discovery_key: [0xd1; 32],
        created_at_ms: NOW - 2 * DAY,
    };
    charter.space = charter.shared_space_id().unwrap();
    sign_charter(&charter, founder).unwrap()
}

/// The personal space charter of `founder`, which cannot be shared.
pub(super) fn personal_charter(founder: &PersonKeyPair, anchor: &Device) -> SignedCharter {
    let shared = shared_charter(founder, anchor, ScopeKind::NotesPage, "page");
    let mut charter = shared.charter;
    charter.kind = SpaceKind::Personal;
    charter.space = SpaceId::personal("vault-founder");
    sign_charter(&charter, founder).unwrap()
}

/// The anchor address an invitation into a space anchored on `anchor` carries.
pub(super) fn anchor_address(anchor: &Device) -> AnchorAddress {
    let certificate = &anchor.certificate.certificate;
    AnchorAddress {
        device_id: certificate.device_id.clone(),
        device_key: certificate.device_key,
        tls_fingerprint: certificate.tls_fingerprint,
        endpoints: vec!["192.168.1.20:43821".to_string()],
    }
}

/// A verified card of `key`, with a relay mailbox when `mailbox` is set.
pub(super) fn card(key: &PersonKeyPair, mailbox: bool) -> SignedCard {
    sign_card(
        &ContactCard {
            public_key: key.public_key(),
            display_name: "Ana".to_string(),
            color: 3,
            full_name: String::new(),
            nonce: [7u8; 16],
            endpoint_hint: "192.168.1.30:43821".to_string(),
            coordinator_fingerprint: None,
            encryption_key: key.encryption_key_pair().public_key(),
            mailbox: mailbox.then(|| CardMailbox {
                relay_address: RelayAddress::parse("relay.example.org:443").unwrap(),
                relay_pin: [5u8; 32],
                mailbox_id: [6u8; 16],
            }),
            issued_at_ms: NOW - DAY,
        },
        key,
    )
    .unwrap()
}

/// The capabilities the tests grant by default.
pub(super) const GRANT: Capabilities = Capabilities::COMMENT.union(Capabilities::EDIT_NOTES);

/// An owner who founded a shared Notes page space, a guest, and the owner's ledger.
pub(super) struct World {
    pub(super) owner: PersonKeyPair,
    pub(super) owner_device: Device,
    pub(super) guest: PersonKeyPair,
    pub(super) guest_device: Device,
    pub(super) charter: SignedCharter,
    pub(super) scopes: ShareableScopes,
    pub(super) ledger: InvitationLedger,
}

impl World {
    /// A fresh world.
    pub(super) fn new() -> Self {
        let owner = person();
        let owner_device = Device::of(&owner);
        let guest = person();
        let guest_device = Device::of(&guest);
        let charter = shared_charter(&owner, &owner_device, ScopeKind::NotesPage, "page-1");
        Self {
            owner,
            owner_device,
            guest,
            guest_device,
            charter,
            scopes: ShareableScopes::for_tests(&[ScopeKind::NotesPage]),
            ledger: InvitationLedger::new(),
        }
    }

    /// An invitation draft for `invitee` into the world's space.
    pub(super) fn draft_for(&self, invitee: PersonPublicKey) -> InvitationDraft {
        InvitationDraft {
            charter: self.charter.clone(),
            title: "Trip plans".to_string(),
            anchor: anchor_address(&self.owner_device),
            relay: None,
            capabilities: GRANT,
            access_end_ms: None,
            invitee,
            lifetime_ms: 7 * DAY,
        }
    }

    /// An invitation draft for the guest.
    pub(super) fn draft(&self) -> InvitationDraft {
        self.draft_for(self.guest.public_key())
    }

    /// The owner's standing: every capability, no access end.
    pub(super) fn owner_standing() -> InviterStanding {
        InviterStanding {
            capabilities: Capabilities::ALL,
            access_end_ms: None,
        }
    }

    /// Issues `draft` from the owner's device.
    pub(super) fn issue_draft(
        &mut self,
        draft: InvitationDraft,
    ) -> Result<Issued, crate::CollaborationError> {
        self.ledger.issue(
            draft,
            Self::owner_standing(),
            InviteeStanding::New,
            self.owner_device.inviter(),
            &self.scopes,
            NOW,
        )
    }

    /// Issues the default invitation to the guest.
    pub(super) fn issue(&mut self) -> Issued {
        let draft = self.draft();
        self.issue_draft(draft).unwrap()
    }

    /// The guest's acceptance of `issued`, an hour after issue.
    pub(super) fn accept(&self, issued: &Issued) -> SignedAcceptance {
        accept_invitation(
            &issued.invitation,
            &self.guest,
            self.guest_device.accepting(),
            NOW + DAY / 24,
        )
        .unwrap()
    }
}
