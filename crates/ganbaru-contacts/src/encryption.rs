//! The person encryption key: an X25519 key pair derived from the person signing key.
//!
//! Every device that holds a copy of the person key derives the same pair, so a message sealed
//! to the key published in the person's card opens on any of those devices. The signed card
//! carries the public half; the secret half never leaves the device that derived it.

use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use std::fmt;
use zeroize::Zeroizing;

/// Length of an X25519 key, public or secret.
pub const ENCRYPTION_KEY_BYTES: usize = 32;
/// HKDF info that binds the derivation to the person encryption key.
pub const ENCRYPTION_KEY_INFO: &[u8] = b"ganbaru-contacts/person-encryption-key/v1";

/// A person encryption key that cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncryptionKeyError;

impl fmt::Display for EncryptionKeyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("person encryption key is invalid")
    }
}

impl std::error::Error for EncryptionKeyError {}

/// A person's X25519 public encryption key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonEncryptionKey([u8; ENCRYPTION_KEY_BYTES]);

impl PersonEncryptionKey {
    /// Parses a raw key, refusing a point of small order, whose shared secrets carry no
    /// contribution from the other side.
    pub fn from_bytes(bytes: [u8; ENCRYPTION_KEY_BYTES]) -> Result<Self, EncryptionKeyError> {
        // A clamped scalar clears the cofactor, so the product is the identity exactly when the
        // point has small order. The scalar is public; only the point is checked.
        if x25519_dalek::x25519([1u8; ENCRYPTION_KEY_BYTES], bytes) == [0u8; ENCRYPTION_KEY_BYTES] {
            return Err(EncryptionKeyError);
        }
        Ok(Self(bytes))
    }

    /// Parses a raw key from a slice, see [`Self::from_bytes`].
    pub fn from_slice(bytes: &[u8]) -> Result<Self, EncryptionKeyError> {
        let bytes =
            <[u8; ENCRYPTION_KEY_BYTES]>::try_from(bytes).map_err(|_| EncryptionKeyError)?;
        Self::from_bytes(bytes)
    }

    /// Raw key bytes.
    pub fn as_bytes(&self) -> &[u8; ENCRYPTION_KEY_BYTES] {
        &self.0
    }

    /// The canonical encoding of the point the key decodes to. X25519 ignores the top bit and
    /// reduces the coordinate modulo `p = 2^255 - 19`, so several byte strings decode to one
    /// point; this form is the same for all of them.
    pub fn canonical_bytes(&self) -> [u8; ENCRYPTION_KEY_BYTES] {
        let mut bytes = self.0;
        bytes[31] &= 0x7f;
        // With the top bit clear, a coordinate is at least p only when it lies in p..=p+18:
        // bytes 1 to 30 all 0xff, byte 31 0x7f, and byte 0 at least 0xed.
        let at_least_p =
            bytes[31] == 0x7f && bytes[1..31].iter().all(|byte| *byte == 0xff) && bytes[0] >= 0xed;
        if at_least_p {
            let low = bytes[0] - 0xed;
            bytes = [0u8; ENCRYPTION_KEY_BYTES];
            bytes[0] = low;
        }
        bytes
    }

    /// Whether both keys decode to the same point, whatever their encodings.
    pub fn same_point(&self, other: &Self) -> bool {
        self.canonical_bytes() == other.canonical_bytes()
    }
}

impl fmt::Debug for PersonEncryptionKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PersonEncryptionKey(")?;
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        formatter.write_str(")")
    }
}

/// A person's X25519 key pair, held as its secret bytes.
pub struct PersonEncryptionKeyPair {
    secret: Zeroizing<[u8; ENCRYPTION_KEY_BYTES]>,
    public: PersonEncryptionKey,
}

struct SecretLength;

impl KeyType for SecretLength {
    fn len(&self) -> usize {
        ENCRYPTION_KEY_BYTES
    }
}

impl PersonEncryptionKeyPair {
    /// Derives the pair from the 32-byte person signing seed with HKDF-SHA256 and a fixed label.
    pub(crate) fn derive(seed: &[u8; 32]) -> Result<Self, EncryptionKeyError> {
        let mut secret = Zeroizing::new([0u8; ENCRYPTION_KEY_BYTES]);
        Salt::new(HKDF_SHA256, &[])
            .extract(seed)
            .expand(&[ENCRYPTION_KEY_INFO], SecretLength)
            .and_then(|okm| okm.fill(secret.as_mut()))
            .map_err(|_| EncryptionKeyError)?;
        let scalar = x25519_dalek::StaticSecret::from(*secret);
        let public =
            PersonEncryptionKey::from_bytes(x25519_dalek::PublicKey::from(&scalar).to_bytes())?;
        Ok(Self { secret, public })
    }

    /// The secret bytes, for opening messages sealed to the public key and nothing else.
    pub fn secret_bytes(&self) -> &[u8; ENCRYPTION_KEY_BYTES] {
        &self.secret
    }

    /// Public half of the pair.
    pub fn public_key(&self) -> PersonEncryptionKey {
        self.public
    }
}

impl fmt::Debug for PersonEncryptionKeyPair {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("PersonEncryptionKeyPair")
            .field(&self.public)
            .finish()
    }
}
