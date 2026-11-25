//! One-time checkpoint fetch grants on a relay.
//!
//! An admin device of a space uploads a sealed checkpoint under a random locator, together with
//! the digest of a fetch secret it drew. The relay keeps the digest, never the secret, and lets
//! one connection that presents the secret read the checkpoint before any space authentication,
//! because the joiner holds no space key until it imports the checkpoint. The locator and secret
//! reach the joiner sealed inside its mailbox; the relay deletes the checkpoint once its last
//! chunk is read or its grant expires.

use super::{decode_relay_fixed, encode_relay_bytes};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

/// Bytes of a checkpoint locator.
pub const RELAY_CHECKPOINT_LOCATOR_BYTES: usize = 32;
/// Bytes of a checkpoint fetch secret.
pub const RELAY_CHECKPOINT_SECRET_BYTES: usize = 32;
/// Bytes of a checkpoint secret digest.
pub const RELAY_CHECKPOINT_DIGEST_BYTES: usize = 32;
/// Raw checkpoint bytes in one put or get. Every chunk but the last carries exactly this many.
pub const RELAY_CHECKPOINT_CHUNK_BYTES: usize = super::RELAY_PAGE_BYTES;
/// Domain of the digest a relay keeps of a fetch secret.
const SECRET_DIGEST_DOMAIN: &[u8] = b"ganbaru-sync/relay-checkpoint-secret/v1";

fn draw<const N: usize>(label: &str) -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| format!("generate {label}"))?;
    Ok(bytes)
}

/// The random name a checkpoint is stored under. It names the upload, not the space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RelayCheckpointLocator([u8; RELAY_CHECKPOINT_LOCATOR_BYTES]);

impl RelayCheckpointLocator {
    /// Draws a fresh locator from the system random source.
    pub fn generate() -> Result<Self, String> {
        draw("relay checkpoint locator").map(Self)
    }

    /// Wraps raw locator bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_CHECKPOINT_LOCATOR_BYTES]) -> Self {
        Self(bytes)
    }

    /// Raw locator bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_CHECKPOINT_LOCATOR_BYTES] {
        &self.0
    }

    /// Parses the wire form, refusing any other length before decoding.
    pub fn from_text(text: &str) -> Result<Self, String> {
        decode_relay_fixed("relay checkpoint locator", text).map(Self)
    }

    /// The wire form.
    pub fn to_text(&self) -> String {
        encode_relay_bytes(&self.0)
    }
}

/// The secret that lets one device read a checkpoint once. Its `Debug` output is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayCheckpointSecret([u8; RELAY_CHECKPOINT_SECRET_BYTES]);

impl RelayCheckpointSecret {
    /// Draws a fresh secret from the system random source.
    pub fn generate() -> Result<Self, String> {
        draw("relay checkpoint secret").map(Self)
    }

    /// Wraps raw secret bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_CHECKPOINT_SECRET_BYTES]) -> Self {
        Self(bytes)
    }

    /// Raw secret bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_CHECKPOINT_SECRET_BYTES] {
        &self.0
    }

    /// Parses the wire form, refusing any other length before decoding.
    pub fn from_text(text: &str) -> Result<Self, String> {
        decode_relay_fixed("relay checkpoint secret", text).map(Self)
    }

    /// The wire form.
    pub fn to_text(&self) -> String {
        encode_relay_bytes(&self.0)
    }

    /// The digest the relay keeps in place of the secret.
    pub fn digest(&self) -> [u8; RELAY_CHECKPOINT_DIGEST_BYTES] {
        let mut hasher = Sha256::new();
        hasher.update(SECRET_DIGEST_DOMAIN);
        hasher.update([0]);
        hasher.update(self.0);
        hasher.finalize().into()
    }
}

impl fmt::Debug for RelayCheckpointSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RelayCheckpointSecret(<redacted>)")
    }
}

/// What a joiner needs to read a checkpoint from a relay: where it is stored and the secret
/// that opens it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RelayCheckpointGrant {
    /// Wire form of the [`RelayCheckpointLocator`].
    pub locator: String,
    /// Wire form of the [`RelayCheckpointSecret`].
    pub secret: String,
}

impl RelayCheckpointGrant {
    /// The grant of `locator` and `secret`.
    pub fn new(locator: &RelayCheckpointLocator, secret: &RelayCheckpointSecret) -> Self {
        Self {
            locator: locator.to_text(),
            secret: secret.to_text(),
        }
    }

    /// The locator and secret, after both decode.
    pub fn parts(&self) -> Result<(RelayCheckpointLocator, RelayCheckpointSecret), String> {
        Ok((
            RelayCheckpointLocator::from_text(&self.locator)?,
            RelayCheckpointSecret::from_text(&self.secret)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locators_and_secrets_round_trip_and_refuse_other_lengths() {
        let locator = RelayCheckpointLocator::generate().unwrap();
        let secret = RelayCheckpointSecret::generate().unwrap();
        assert_ne!(locator.as_bytes(), secret.as_bytes());
        assert_eq!(
            RelayCheckpointLocator::from_text(&locator.to_text()).unwrap(),
            locator
        );
        assert_eq!(
            RelayCheckpointSecret::from_text(&secret.to_text()).unwrap(),
            secret
        );
        for text in [
            String::new(),
            encode_relay_bytes(&[1; 31]),
            encode_relay_bytes(&[1; 33]),
            format!("{}=", locator.to_text()),
            "!".repeat(43),
        ] {
            assert!(RelayCheckpointLocator::from_text(&text).is_err(), "{text}");
            assert!(RelayCheckpointSecret::from_text(&text).is_err(), "{text}");
        }
        assert_eq!(format!("{secret:?}"), "RelayCheckpointSecret(<redacted>)");
    }

    #[test]
    fn the_secret_digest_is_domain_separated_and_differs_per_secret() {
        let secret = RelayCheckpointSecret::from_bytes([3; 32]);
        let plain: [u8; 32] = Sha256::digest([3u8; 32]).into();
        assert_ne!(secret.digest(), plain);
        assert_eq!(secret.digest(), secret.clone().digest());
        assert_ne!(
            secret.digest(),
            RelayCheckpointSecret::from_bytes([4; 32]).digest()
        );
    }

    #[test]
    fn a_grant_refuses_a_part_that_does_not_decode_or_an_unknown_field() {
        let locator = RelayCheckpointLocator::from_bytes([1; 32]);
        let secret = RelayCheckpointSecret::from_bytes([2; 32]);
        let grant = RelayCheckpointGrant::new(&locator, &secret);
        assert_eq!(grant.parts().unwrap(), (locator, secret.clone()));
        let text = serde_json::to_string(&grant).unwrap();
        assert_eq!(
            serde_json::from_str::<RelayCheckpointGrant>(&text).unwrap(),
            grant
        );
        let bad = RelayCheckpointGrant {
            locator: "short".to_string(),
            secret: secret.to_text(),
        };
        assert!(bad.parts().is_err());
        let extra = text.replace('}', ",\"space\":\"x\"}");
        assert!(serde_json::from_str::<RelayCheckpointGrant>(&extra).is_err());
    }
}
