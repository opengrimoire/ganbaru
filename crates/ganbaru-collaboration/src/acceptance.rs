//! The acceptance: the invitee's answer to one invitation, carrying the enrollment of the
//! accepting device.
//!
//! Big endian: version (1) | invitation id (16) | inviter person key (32) | space id (16) |
//! charter hash (32) | created at milliseconds (8) | enrollment proposal length (4) and the
//! device-signed `PersonDevice` proposal | person signature (64) by the invitee over the
//! acceptance domain and everything before it.
//!
//! The invitee's person key signs the acceptance, so only the person the invitation names can
//! answer it, and the enrollment proposal is signed by the device its certificate names. The
//! inviter checks both against its own record of the invitation before it forwards the
//! enrollment to the anchor, which admits the device only when the space log already admits the
//! person.

use crate::error::CollaborationError;
use crate::invitation::{INVITATION_ID_BYTES, InvitationId, SignedInvitation};
use crate::limits::{CLOCK_TOLERANCE_MS, MAX_ACCEPTANCE_TLS_CERTIFICATE_BYTES};
use crate::wire::read_person_key;
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES, verify};
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::mailbox::MAX_MAILBOX_BODY_BYTES;
use ganbaru_sync_contracts::signing::domain_message;
use ganbaru_sync_contracts::{
    AdminPublicKey, CodecError, DeviceKeyPair, Digest32, Entry, PersonDevice, Proposal,
    SignedDeviceCertificate, SignedProposal, SpaceId, sign_device_proposal,
};

/// Version of the acceptance encoding.
pub const ACCEPTANCE_VERSION: u8 = 1;
/// Domain the invitee's person key signs an acceptance under.
pub const ACCEPTANCE_SIGNATURE_DOMAIN: &[u8] = b"ganbaru-collaboration/acceptance/v1";
/// Largest acceptance encoding: one mailbox message body.
pub const MAX_ACCEPTANCE_BYTES: usize = MAX_MAILBOX_BODY_BYTES;

/// Unsigned acceptance contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceptance {
    /// The accepted invitation.
    pub invitation_id: InvitationId,
    /// The person who issued the invitation.
    pub inviter: PersonPublicKey,
    /// The space the invitation offers.
    pub space: SpaceId,
    /// Hash of the space's charter.
    pub charter: Digest32,
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
    /// The accepting device's `PersonDevice` proposal, signed by that device.
    pub enrollment: SignedProposal,
}

/// An acceptance with the invitee's person signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedAcceptance {
    /// Acceptance contents.
    pub acceptance: Acceptance,
    /// Invitee's person signature over the acceptance domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

impl Acceptance {
    /// The enrolled device's certificate; `None` when the proposal is not a person device entry.
    pub fn device_certificate(&self) -> Option<&SignedDeviceCertificate> {
        match &self.enrollment.proposal.entry {
            Entry::PersonDevice(device) => Some(&device.certificate),
            _ => None,
        }
    }

    /// The person whose device the acceptance enrolls, who must also have signed it.
    pub fn invitee(&self) -> Option<PersonPublicKey> {
        self.device_certificate()
            .map(|certificate| certificate.certificate.person_key)
    }

    /// Checks that the enrollment is a verified `PersonDevice` entry for this acceptance's space
    /// and charter, signed by the device its certificate names, with a TLS certificate inside
    /// the acceptance bound.
    pub(crate) fn validate(&self) -> Result<(), CollaborationError> {
        let proposal = &self.enrollment.proposal;
        if proposal.space != self.space || proposal.charter != self.charter {
            return Err(CollaborationError::WrongSpace);
        }
        let Entry::PersonDevice(device) = &proposal.entry else {
            return Err(CollaborationError::WrongEntry);
        };
        if device.tls_certificate.len() > MAX_ACCEPTANCE_TLS_CERTIFICATE_BYTES {
            return Err(CollaborationError::TlsCertificate);
        }
        if proposal.device_author() != Some(device.certificate.certificate.device_key) {
            return Err(CollaborationError::WrongEntry);
        }
        device.verify()?;
        if self.inviter == device.certificate.certificate.person_key {
            return Err(CollaborationError::NamesOwner);
        }
        Ok(())
    }

    fn encode_unsigned(&self, writer: &mut Writer) {
        writer.u8(ACCEPTANCE_VERSION);
        writer.raw(self.invitation_id.as_bytes());
        writer.raw(self.inviter.as_bytes());
        writer.raw(self.space.as_bytes());
        writer.raw(&self.charter);
        writer.i64(self.created_at_ms);
        writer.bytes_u32(&self.enrollment.encode());
    }

    pub(crate) fn signed_message(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_unsigned(&mut writer);
        domain_message(ACCEPTANCE_SIGNATURE_DOMAIN, writer.as_bytes())
    }
}

/// Everything the accepting device contributes to an acceptance.
pub struct AcceptingDevice<'a> {
    /// The device key, which signs the enrollment proposal.
    pub device: &'a DeviceKeyPair,
    /// The device's certificate, signed by the invitee's person key.
    pub certificate: SignedDeviceCertificate,
    /// The DER TLS certificate the device presents.
    pub tls_certificate: Vec<u8>,
    /// The PKCS #8 private key of that TLS certificate, which signs the TLS proof.
    pub tls_private_key_pkcs8: &'a [u8],
}

/// Accepts `invitation` as `person` from `accepting` at `now_ms`.
///
/// The caller has already run [`SignedInvitation::check_received`] and the person has chosen to
/// accept; nothing here accepts on its own.
pub fn accept_invitation(
    invitation: &SignedInvitation,
    person: &PersonKeyPair,
    accepting: AcceptingDevice<'_>,
    now_ms: i64,
) -> Result<SignedAcceptance, CollaborationError> {
    let offered = &invitation.invitation;
    if person.public_key() != offered.invitee
        || accepting.certificate.certificate.person_key != offered.invitee
    {
        return Err(CollaborationError::WrongInvitee);
    }
    if accepting.certificate.certificate.device_key != accepting.device.public_key() {
        return Err(CollaborationError::WrongEntry);
    }
    if accepting.tls_certificate.len() > MAX_ACCEPTANCE_TLS_CERTIFICATE_BYTES {
        return Err(CollaborationError::TlsCertificate);
    }
    let entry = PersonDevice::prove(
        accepting.certificate,
        accepting.tls_certificate,
        accepting.tls_private_key_pkcs8,
    )?;
    let proposal = Proposal {
        space: offered.space(),
        charter: offered.charter_digest(),
        author: AdminPublicKey::from_bytes(*accepting.device.public_key().as_bytes()),
        created_at_ms: now_ms,
        entry: Entry::PersonDevice(entry),
    };
    let enrollment = sign_device_proposal(&proposal, accepting.device)?;
    let acceptance = Acceptance {
        invitation_id: offered.id,
        inviter: offered.inviter(),
        space: offered.space(),
        charter: offered.charter_digest(),
        created_at_ms: now_ms,
        enrollment,
    };
    acceptance.validate()?;
    let signature = person.sign(&acceptance.signed_message());
    let signed = SignedAcceptance {
        acceptance,
        signature,
    };
    if signed.encode().len() > MAX_ACCEPTANCE_BYTES {
        return Err(CodecError::Bounds("acceptance").into());
    }
    Ok(signed)
}

impl SignedAcceptance {
    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(1024);
        self.acceptance.encode_unsigned(&mut writer);
        writer.raw(&self.signature);
        writer.into_bytes()
    }

    /// Decodes a complete acceptance and checks the enrollment and the person signature by the
    /// person the enrollment names. Whether that person is the one the invitation named is the
    /// inviter's ledger's question.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_ACCEPTANCE_BYTES {
            return Err(CodecError::Bounds("acceptance").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != ACCEPTANCE_VERSION {
            return Err(CollaborationError::Version);
        }
        let invitation_id = InvitationId::from_bytes(reader.array::<INVITATION_ID_BYTES>()?);
        let inviter = read_person_key(&mut reader)?;
        let space = SpaceId::from_bytes(reader.array()?);
        let charter = reader.array()?;
        let created_at_ms = reader.i64()?;
        let enrollment_bytes = reader.bytes_u32(MAX_ACCEPTANCE_BYTES, "enrollment")?;
        let mut enrollment_reader = Reader::new(enrollment_bytes);
        let enrollment = SignedProposal::decode_from(&mut enrollment_reader)?;
        enrollment_reader.finish()?;
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        reader.finish()?;
        let acceptance = Acceptance {
            invitation_id,
            inviter,
            space,
            charter,
            created_at_ms,
            enrollment,
        };
        acceptance.validate()?;
        let signer = acceptance.invitee().ok_or(CollaborationError::WrongEntry)?;
        verify(&signer, &acceptance.signed_message(), &signature)
            .map_err(|_| CollaborationError::Signature)?;
        Ok(Self {
            acceptance,
            signature,
        })
    }

    /// Whether the acceptance was created no further ahead of `now_ms` than the clock
    /// tolerance.
    pub(crate) fn check_created(&self, now_ms: i64) -> Result<(), CollaborationError> {
        if self.acceptance.created_at_ms > now_ms.saturating_add(CLOCK_TOLERANCE_MS) {
            return Err(CollaborationError::NotYetValid);
        }
        Ok(())
    }
}
