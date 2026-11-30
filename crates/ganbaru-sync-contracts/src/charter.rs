//! Space charter: revision 0 of a space's authorization log.
//!
//! Big endian: version (1) | space id (16) | founder person public key (32) | space kind tag (1),
//! for a shared space followed by parent space id (16), scope kind (1), and root key length (1)
//! and root key | anchor device id length (1) and device id | anchor device public key (32) |
//! anchor TLS fingerprint (32) | anchor admin public key (32) | recovery admin public key (32) |
//! initial discovery key (32) | created at milliseconds (8) | person signature (64) over the
//! charter domain and everything before it.
//!
//! The founder signs the charter with their person key. A personal space's id derives from the
//! vault id, which the charter does not carry, so a receiver checks it against the vault it
//! pinned. A shared space's id derives from every other charter field but the anchor admin key,
//! and decoding refuses a shared charter whose id does not match, so the id commits to the
//! founder, the parent, the root, and the first anchor's device. The anchor admin key of a shared
//! space is free to derive from its id, which gives every space an admin key of its own.
//!
//! The charter enrolls the first anchor as an admin desktop holding the anchor admin key, so the
//! anchor signs its own proposals from revision 1 on. Decoding does not verify the signature,
//! because a receiver may hold the charter before it trusts the founder's key; verification is a
//! separate step against the person key the receiver trusts. The charter hash is the previous
//! entry hash of authorization revision 1.

use crate::bounds::{DISCOVERY_KEY_BYTES, MAX_CHARTER_BYTES, TLS_FINGERPRINT_BYTES};
use crate::certificate::{CertificateError, read_device_id, validate_device_id};
use crate::codec::{CodecError, Reader, Writer};
use crate::ids::SpaceId;
use crate::keys::{AdminPublicKey, DevicePublicKey, PUBLIC_KEY_BYTES};
use crate::signing::{
    CHARTER_DOMAIN, CHARTER_HASH_DOMAIN, Digest32, domain_digest, domain_message,
};
use crate::space::SpaceKind;
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES, verify};
use std::fmt;

const CHARTER_VERSION: u8 = 2;

/// A charter that cannot be signed, decoded, or verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharterError {
    /// The encoding is malformed or exceeds a bound.
    Codec(CodecError),
    /// The charter version is unknown.
    Version,
    /// The anchor device id is not a valid identifier.
    DeviceId,
    /// A shared space's id does not derive from its charter.
    SpaceId,
    /// The person key that signs or verifies the charter is not its founder.
    Founder,
    /// The person signature does not verify against the founder's person key.
    Signature,
}

impl fmt::Display for CharterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => write!(formatter, "space charter: {error}"),
            Self::Version => formatter.write_str("space charter version is unsupported"),
            Self::DeviceId => formatter.write_str("space charter anchor device id is invalid"),
            Self::SpaceId => {
                formatter.write_str("shared space id does not derive from its charter")
            }
            Self::Founder => formatter.write_str("space charter founder is another person"),
            Self::Signature => formatter.write_str("space charter signature does not verify"),
        }
    }
}

impl std::error::Error for CharterError {}

impl From<CodecError> for CharterError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<CertificateError> for CharterError {
    fn from(error: CertificateError) -> Self {
        match error {
            CertificateError::Codec(error) => Self::Codec(error),
            _ => Self::DeviceId,
        }
    }
}

/// Unsigned charter contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charter {
    /// The space the charter founds.
    pub space: SpaceId,
    /// Person key of the founder, who signs the charter and owns the space.
    pub founder: PersonPublicKey,
    /// Whether the space is personal or shared, and for a shared space its parent and root.
    pub kind: SpaceKind,
    /// Device id of the first anchor.
    pub anchor_device_id: String,
    /// Device public key of the first anchor.
    pub anchor_device_key: DevicePublicKey,
    /// TLS certificate fingerprint of the first anchor.
    pub anchor_tls_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// Admin public key the first anchor signs its proposals with.
    pub anchor_admin_key: AdminPublicKey,
    /// Recovery admin public key derived from the recovery kit.
    pub recovery_admin_key: AdminPublicKey,
    /// Discovery key in force until the first removal rotates it.
    pub discovery_key: [u8; DISCOVERY_KEY_BYTES],
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
}

impl Charter {
    /// The id a shared space with this charter has: a digest of every field but the space id
    /// and the anchor admin key. `None` for a personal space, whose id derives from its vault id
    /// instead.
    ///
    /// The anchor admin key stays out so it can derive from the id: every space has an admin key
    /// of its own, and a relay cannot link one person's spaces through a common key. The founder's
    /// signature and the parent's bind still commit to the key.
    pub fn shared_space_id(&self) -> Option<SpaceId> {
        match self.kind {
            SpaceKind::Personal => None,
            SpaceKind::Shared { .. } => {
                let mut writer = Writer::default();
                self.encode_fields(Fields::Founding, &mut writer);
                Some(SpaceId::shared(writer.as_bytes()))
            }
        }
    }

    /// Refuses a shared charter whose space id does not derive from its other fields.
    fn check_space_id(&self) -> Result<(), CharterError> {
        match self.shared_space_id() {
            Some(derived) if derived != self.space => Err(CharterError::SpaceId),
            _ => Ok(()),
        }
    }

    /// Appends the unsigned encoding, or for [`Fields::Founding`] the fields a shared space id
    /// derives from.
    fn encode_fields(&self, fields: Fields, writer: &mut Writer) {
        let unsigned = matches!(fields, Fields::Unsigned);
        writer.u8(CHARTER_VERSION);
        if unsigned {
            writer.raw(self.space.as_bytes());
        }
        writer.raw(self.founder.as_bytes());
        self.kind.encode_into(writer);
        writer.bytes_u8(self.anchor_device_id.as_bytes());
        writer.raw(self.anchor_device_key.as_bytes());
        writer.raw(&self.anchor_tls_fingerprint);
        if unsigned {
            writer.raw(self.anchor_admin_key.as_bytes());
        }
        writer.raw(self.recovery_admin_key.as_bytes());
        writer.raw(&self.discovery_key);
        writer.i64(self.created_at_ms);
    }

    fn signed_message(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_fields(Fields::Unsigned, &mut writer);
        domain_message(CHARTER_DOMAIN, writer.as_bytes())
    }
}

/// Which charter fields an encoding carries.
#[derive(Debug, Clone, Copy)]
enum Fields {
    /// Every field the founder signs.
    Unsigned,
    /// The fields a shared space id derives from: all but the space id and the anchor admin key.
    Founding,
}

/// A charter with its person signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedCharter {
    /// Charter contents.
    pub charter: Charter,
    /// Person signature over the charter domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

/// Signs a charter with the founder's person key. Refuses a key other than the charter's founder
/// and a shared charter whose space id does not derive from it.
pub fn sign_charter(
    charter: &Charter,
    person: &PersonKeyPair,
) -> Result<SignedCharter, CharterError> {
    validate_device_id(&charter.anchor_device_id)?;
    if person.public_key() != charter.founder {
        return Err(CharterError::Founder);
    }
    charter.check_space_id()?;
    let signature = person.sign(&charter.signed_message());
    Ok(SignedCharter {
        charter: charter.clone(),
        signature,
    })
}

impl SignedCharter {
    /// Appends the canonical encoding.
    pub fn encode_into(&self, writer: &mut Writer) {
        self.charter.encode_fields(Fields::Unsigned, writer);
        writer.raw(&self.signature);
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_into(&mut writer);
        writer.into_bytes()
    }

    /// Reads one charter without verifying its signature. Refuses a shared charter whose space
    /// id does not derive from it.
    pub fn decode_from(reader: &mut Reader<'_>) -> Result<Self, CharterError> {
        if reader.u8()? != CHARTER_VERSION {
            return Err(CharterError::Version);
        }
        let space = SpaceId::from_bytes(reader.array()?);
        let founder = PersonPublicKey::from_bytes(reader.array()?);
        let kind = SpaceKind::decode_from(reader)?;
        let anchor_device_id = read_device_id(reader)?;
        let anchor_device_key = DevicePublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let anchor_tls_fingerprint = reader.array()?;
        let anchor_admin_key = AdminPublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let recovery_admin_key = AdminPublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let discovery_key = reader.array()?;
        let created_at_ms = reader.i64()?;
        let signature = reader.array()?;
        let charter = Charter {
            space,
            founder,
            kind,
            anchor_device_id,
            anchor_device_key,
            anchor_tls_fingerprint,
            anchor_admin_key,
            recovery_admin_key,
            discovery_key,
            created_at_ms,
        };
        charter.check_space_id()?;
        Ok(Self { charter, signature })
    }

    /// Decodes a complete charter encoding without verifying its signature.
    pub fn decode(bytes: &[u8]) -> Result<Self, CharterError> {
        if bytes.len() > MAX_CHARTER_BYTES {
            return Err(CodecError::Bounds("space charter").into());
        }
        let mut reader = Reader::new(bytes);
        let charter = Self::decode_from(&mut reader)?;
        reader.finish()?;
        Ok(charter)
    }

    /// Verifies that `person`, the key the receiver trusts as the space's founder, is the
    /// charter's founder and signed it.
    pub fn verify(&self, person: &PersonPublicKey) -> Result<(), CharterError> {
        if *person != self.charter.founder {
            return Err(CharterError::Founder);
        }
        verify(person, &self.charter.signed_message(), &self.signature)
            .map_err(|_| CharterError::Signature)
    }

    /// Charter hash over the signed encoding: the previous entry hash of revision 1.
    pub fn hash(&self) -> Digest32 {
        domain_digest(CHARTER_HASH_DOMAIN, &[&self.encode()])
    }
}
