//! The invitation: an offer to join one shared space, made to one person.
//!
//! Big endian: version (1) | invitation id (16) | signed space charter | title length (1) and
//! title | anchor device id length (1) and id | anchor device key (32) | anchor TLS fingerprint
//! (32) | anchor endpoint count (1), each with a length (1) | relay presence (1), then mode (1),
//! endpoint count (1) and endpoints, and certificate fingerprint (32) | capabilities (4) | access
//! end presence (1) and instant (8) | invitee person key (32) | created and expires at
//! milliseconds (8 each) | inviter device certificate | device signature (64) over the
//! invitation domain and everything before it.
//!
//! The inviting device signs the invitation with the device key its certificate names, and the
//! certificate's person signature ties that device to the inviter. The invitation itself grants
//! nothing: the inviter's device proposes the matching `PersonAdmit` when it issues the
//! invitation, and the space log decides whether the inviter may make that grant. The anchor
//! endpoints are LAN hints, dialed only under the sync dial policy and pinned by the anchor's
//! TLS fingerprint; the relay configuration is the inviter's claim until the joined space log
//! confirms it.

use crate::error::CollaborationError;
use crate::limits::{MAX_ANCHOR_ENDPOINTS, MAX_TITLE_BYTES};
use crate::scopes::ShareableScopes;
use crate::wire::{
    check_current, check_lifetime, decode_text, encode_text, random_array, read_optional_ms,
    read_person_key, read_presence, write_optional_ms, write_presence,
};
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonPublicKey, SIGNATURE_BYTES, validate_display_text};
use ganbaru_sync_contracts::bounds::{
    MAX_CHARTER_BYTES, MAX_DEVICE_CERTIFICATE_BYTES, MAX_DEVICE_ID_BYTES,
    MAX_SERVER_ENDPOINT_BYTES, MAX_SERVER_ENDPOINTS, TLS_FINGERPRINT_BYTES,
};
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::mailbox::MAX_MAILBOX_BODY_BYTES;
use ganbaru_sync_contracts::{
    Capabilities, CodecError, DeviceKeyPair, DevicePublicKey, Digest32, ScopeKind, Server,
    ServerMode, SignedCharter, SignedDeviceCertificate, SpaceId, SpaceKind,
    authorization::validate_server_endpoint, validate_device_id,
};

/// Version of the invitation encoding.
pub const INVITATION_VERSION: u8 = 1;
/// Domain the inviting device signs an invitation under.
pub const INVITATION_SIGNATURE_DOMAIN: &[u8] = b"ganbaru-collaboration/invitation/v1";
/// Prefix of the pasteable text form.
pub const INVITATION_TEXT_PREFIX: &str = "GANBI-";
/// Length of an invitation id.
pub const INVITATION_ID_BYTES: usize = 16;

pub(crate) const ENDPOINT_LIST_BYTES: usize =
    1 + MAX_ANCHOR_ENDPOINTS * (1 + MAX_SERVER_ENDPOINT_BYTES);
const RELAY_BYTES: usize =
    1 + 1 + 1 + MAX_SERVER_ENDPOINTS * (1 + MAX_SERVER_ENDPOINT_BYTES) + TLS_FINGERPRINT_BYTES;

/// Largest invitation encoding.
pub const MAX_INVITATION_BYTES: usize = 1
    + INVITATION_ID_BYTES
    + MAX_CHARTER_BYTES
    + (1 + MAX_TITLE_BYTES)
    + (1 + MAX_DEVICE_ID_BYTES)
    + PUBLIC_KEY_BYTES
    + TLS_FINGERPRINT_BYTES
    + ENDPOINT_LIST_BYTES
    + RELAY_BYTES
    + 4
    + (1 + 8)
    + PUBLIC_KEY_BYTES
    + 8
    + 8
    + MAX_DEVICE_CERTIFICATE_BYTES
    + SIGNATURE_BYTES;

const _: () = assert!(MAX_INVITATION_BYTES <= MAX_MAILBOX_BODY_BYTES);

/// The random id of one invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InvitationId([u8; INVITATION_ID_BYTES]);

impl InvitationId {
    /// A fresh random id.
    pub fn generate() -> Result<Self, CollaborationError> {
        Ok(Self(random_array()?))
    }

    /// Wraps raw id bytes.
    pub const fn from_bytes(bytes: [u8; INVITATION_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// Raw id bytes.
    pub const fn as_bytes(&self) -> &[u8; INVITATION_ID_BYTES] {
        &self.0
    }
}

/// Where the space's anchor can be reached and which TLS identity it must present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorAddress {
    /// Device id of the anchor.
    pub device_id: String,
    /// Device key of the anchor.
    pub device_key: DevicePublicKey,
    /// SHA-256 of the anchor's DER TLS certificate, the pin for every connection to it.
    pub tls_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// LAN addresses as `host:port`, at most [`MAX_ANCHOR_ENDPOINTS`].
    pub endpoints: Vec<String>,
}

/// Unsigned invitation contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    /// Random id, unique per invitation.
    pub id: InvitationId,
    /// The founder-signed charter of the offered space.
    pub charter: SignedCharter,
    /// Title of the space as the inviter shows it.
    pub title: String,
    /// The space's current anchor.
    pub anchor: AnchorAddress,
    /// The space's server configuration as the inviter knows it.
    pub relay: Option<Server>,
    /// What the invitee may do once admitted.
    pub capabilities: Capabilities,
    /// When the invitee's access ends, in Unix milliseconds.
    pub access_end_ms: Option<i64>,
    /// The only person who may accept.
    pub invitee: PersonPublicKey,
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
    /// Time after which the invitation can no longer be accepted.
    pub expires_at_ms: i64,
    /// Certificate of the inviting device, signed by the inviter's person key.
    pub inviter_device: SignedDeviceCertificate,
}

/// An invitation with its device signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedInvitation {
    /// Invitation contents.
    pub invitation: Invitation,
    /// Inviting device's signature over the invitation domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

impl Invitation {
    /// The offered space.
    pub fn space(&self) -> SpaceId {
        self.charter.charter.space
    }

    /// Hash of the offered space's charter.
    pub fn charter_digest(&self) -> Digest32 {
        self.charter.hash()
    }

    /// The kind of row the offered space hangs from; `None` for a personal space, which
    /// [`Self::validate`] refuses.
    pub fn scope_kind(&self) -> Option<ScopeKind> {
        match &self.charter.charter.kind {
            SpaceKind::Shared { root, .. } => Some(root.kind),
            SpaceKind::Personal => None,
        }
    }

    /// The inviter's person key.
    pub fn inviter(&self) -> PersonPublicKey {
        self.inviter_device.certificate.person_key
    }

    /// Whether accepting makes the space's content from before the acceptance readable. Always
    /// true: an invitation carries no history boundary, so every joiner receives the space's
    /// full current content. A boundary that starts at acceptance needs a new field here.
    pub const fn includes_history(&self) -> bool {
        true
    }

    /// Checks every rule that does not depend on the receiver or the clock.
    pub(crate) fn validate(&self) -> Result<(), CollaborationError> {
        if self.charter.charter.shared_space_id().is_none() {
            return Err(CollaborationError::NotShared);
        }
        self.charter.verify(&self.charter.charter.founder)?;
        validate_display_text(&self.title, MAX_TITLE_BYTES)
            .map_err(|_| CollaborationError::Title)?;
        validate_anchor(&self.anchor)?;
        if let Some(server) = &self.relay {
            validate_server(server)?;
        }
        validate_grant(self.capabilities, self.access_end_ms, self.created_at_ms)?;
        if self.invitee == self.inviter() || self.invitee == self.charter.charter.founder {
            return Err(CollaborationError::NamesOwner);
        }
        check_lifetime(self.created_at_ms, self.expires_at_ms)
    }

    fn encode_unsigned(&self, writer: &mut Writer) {
        writer.u8(INVITATION_VERSION);
        writer.raw(self.id.as_bytes());
        self.charter.encode_into(writer);
        writer.bytes_u8(self.title.as_bytes());
        writer.bytes_u8(self.anchor.device_id.as_bytes());
        writer.raw(self.anchor.device_key.as_bytes());
        writer.raw(&self.anchor.tls_fingerprint);
        write_endpoints(writer, &self.anchor.endpoints);
        write_presence(writer, self.relay.is_some());
        if let Some(server) = &self.relay {
            writer.u8(server.mode.as_u8());
            write_endpoints(writer, &server.endpoints);
            writer.raw(&server.certificate_fingerprint);
        }
        writer.u32(self.capabilities.bits());
        write_optional_ms(writer, self.access_end_ms);
        writer.raw(self.invitee.as_bytes());
        writer.i64(self.created_at_ms);
        writer.i64(self.expires_at_ms);
        self.inviter_device.encode_into(writer);
    }

    fn unsigned_bytes(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_unsigned(&mut writer);
        writer.into_bytes()
    }
}

/// Signs `invitation` with the inviting device's key, which its certificate must name.
pub(crate) fn sign_invitation(
    invitation: Invitation,
    device: &DeviceKeyPair,
) -> Result<SignedInvitation, CollaborationError> {
    invitation.validate()?;
    SignedDeviceCertificate::decode(&invitation.inviter_device.encode())?;
    if device.public_key() != invitation.inviter_device.certificate.device_key {
        return Err(CollaborationError::WrongInviter);
    }
    let signature = device.sign(INVITATION_SIGNATURE_DOMAIN, &invitation.unsigned_bytes());
    Ok(SignedInvitation {
        invitation,
        signature,
    })
}

impl SignedInvitation {
    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(1024);
        self.invitation.encode_unsigned(&mut writer);
        writer.raw(&self.signature);
        writer.into_bytes()
    }

    /// Decodes a complete invitation and checks every rule that does not depend on the receiver
    /// or the clock: the charter's founder signature, the device certificate's person
    /// signature, and the device signature over the invitation.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_INVITATION_BYTES {
            return Err(CodecError::Bounds("invitation").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != INVITATION_VERSION {
            return Err(CollaborationError::Version);
        }
        let id = InvitationId(reader.array()?);
        let charter = SignedCharter::decode_from(&mut reader)?;
        let title = read_string(&mut reader, MAX_TITLE_BYTES, "title")?;
        let device_id = read_string(&mut reader, MAX_DEVICE_ID_BYTES, "device id")?;
        let device_key = DevicePublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let tls_fingerprint = reader.array()?;
        let endpoints = read_endpoints(&mut reader, MAX_ANCHOR_ENDPOINTS)?;
        let relay = if read_presence(&mut reader)? {
            let mode =
                ServerMode::from_u8(reader.u8()?).ok_or(CodecError::Malformed("server mode"))?;
            let endpoints = read_endpoints(&mut reader, MAX_SERVER_ENDPOINTS)?;
            let certificate_fingerprint = reader.array()?;
            Some(Server {
                mode,
                endpoints,
                certificate_fingerprint,
                companion: None,
            })
        } else {
            None
        };
        let capabilities = Capabilities::from_bits(reader.u32()?);
        let access_end_ms = read_optional_ms(&mut reader)?;
        let invitee = read_person_key(&mut reader)?;
        let created_at_ms = reader.i64()?;
        let expires_at_ms = reader.i64()?;
        let inviter_device = SignedDeviceCertificate::decode_from(&mut reader)?;
        let signed_length = reader.position();
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        reader.finish()?;
        let invitation = Invitation {
            id,
            charter,
            title,
            anchor: AnchorAddress {
                device_id,
                device_key,
                tls_fingerprint,
                endpoints,
            },
            relay,
            capabilities,
            access_end_ms,
            invitee,
            created_at_ms,
            expires_at_ms,
            inviter_device,
        };
        invitation.validate()?;
        let device = invitation.inviter_device.certificate.device_key;
        if !device.verify(
            INVITATION_SIGNATURE_DOMAIN,
            &bytes[..signed_length],
            &signature,
        ) {
            return Err(CollaborationError::Signature);
        }
        Ok(Self {
            invitation,
            signature,
        })
    }

    /// Pasteable text form.
    pub fn to_text(&self) -> String {
        encode_text(INVITATION_TEXT_PREFIX, &self.encode())
    }

    /// Decodes the pasteable text form, see [`Self::decode`].
    pub fn from_text(text: &str) -> Result<Self, CollaborationError> {
        Self::decode(&decode_text(
            INVITATION_TEXT_PREFIX,
            text,
            MAX_INVITATION_BYTES,
        )?)
    }

    /// Checks the rules that depend on the receiver: the invitation names `own_key`, is inside
    /// its lifetime at `now_ms`, grants access that has not already ended, and offers a scope
    /// kind `scopes` allows.
    pub fn check_received(
        &self,
        own_key: &PersonPublicKey,
        scopes: &ShareableScopes,
        now_ms: i64,
    ) -> Result<(), CollaborationError> {
        let invitation = &self.invitation;
        if invitation.invitee != *own_key {
            return Err(CollaborationError::WrongInvitee);
        }
        check_current(invitation.created_at_ms, invitation.expires_at_ms, now_ms)?;
        if invitation.access_end_ms.is_some_and(|end| end <= now_ms) {
            return Err(CollaborationError::AccessEnd);
        }
        match invitation.scope_kind() {
            Some(kind) if scopes.allows(kind) => Ok(()),
            Some(_) => Err(CollaborationError::ScopeNotShareable),
            None => Err(CollaborationError::NotShared),
        }
    }
}

/// Refuses capabilities with unknown bits, `manage_space` without `manage_members`, and an
/// access end at or before the epoch or before `created_at_ms`.
pub(crate) fn validate_grant(
    capabilities: Capabilities,
    access_end_ms: Option<i64>,
    created_at_ms: i64,
) -> Result<(), CollaborationError> {
    let space = capabilities.grants(Capabilities::MANAGE_SPACE);
    let members = capabilities.grants(Capabilities::MANAGE_MEMBERS);
    if capabilities.has_unknown() || (space && !members) {
        return Err(CollaborationError::Capabilities);
    }
    if access_end_ms.is_some_and(|end| end <= 0 || end <= created_at_ms) {
        return Err(CollaborationError::AccessEnd);
    }
    Ok(())
}

fn validate_anchor(anchor: &AnchorAddress) -> Result<(), CollaborationError> {
    validate_device_id(&anchor.device_id).map_err(|_| CollaborationError::Endpoint)?;
    if anchor.endpoints.len() > MAX_ANCHOR_ENDPOINTS
        || !anchor
            .endpoints
            .iter()
            .all(|endpoint| validate_server_endpoint(endpoint))
    {
        return Err(CollaborationError::Endpoint);
    }
    Ok(())
}

fn validate_server(server: &Server) -> Result<(), CollaborationError> {
    if server.companion.is_some()
        || server.endpoints.is_empty()
        || server.endpoints.len() > MAX_SERVER_ENDPOINTS
        || !server
            .endpoints
            .iter()
            .all(|endpoint| validate_server_endpoint(endpoint))
    {
        return Err(CollaborationError::Endpoint);
    }
    Ok(())
}

pub(crate) fn write_endpoints(writer: &mut Writer, endpoints: &[String]) {
    writer.u8(u8::try_from(endpoints.len()).unwrap_or(u8::MAX));
    for endpoint in endpoints {
        writer.bytes_u8(endpoint.as_bytes());
    }
}

pub(crate) fn read_endpoints(
    reader: &mut Reader<'_>,
    max: usize,
) -> Result<Vec<String>, CollaborationError> {
    let count = usize::from(reader.u8()?);
    if count > max {
        return Err(CodecError::Bounds("endpoints").into());
    }
    (0..count)
        .map(|_| read_string(reader, MAX_SERVER_ENDPOINT_BYTES, "endpoint"))
        .collect()
}

fn read_string(
    reader: &mut Reader<'_>,
    max: usize,
    field: &'static str,
) -> Result<String, CollaborationError> {
    let bytes = reader.bytes_u8(max, field)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| CodecError::Malformed(field).into())
}
