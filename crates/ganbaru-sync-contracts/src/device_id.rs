//! Device ids derived from TLS certificates.
//!
//! A device id commits to the TLS certificate its installation presents, so nobody else can
//! prove the identity behind it. The id is [`DEVICE_ID_PREFIX`] followed by the first
//! [`DEVICE_ID_DIGEST_BYTES`] bytes of SHA-256 over [`DEVICE_ID_LABEL`], a zero byte, and the
//! certificate fingerprint, in lowercase Crockford base32. A new TLS identity is a new device.

use crate::recovery::encode_base32;
use sha2::{Digest, Sha256};
use std::fmt;

/// Prefix of every device id.
pub const DEVICE_ID_PREFIX: &str = "d-";
/// Domain label hashed before the fingerprint.
pub const DEVICE_ID_LABEL: &[u8] = b"ganbaru-device-id/v1";
/// Digest bytes a device id keeps.
pub const DEVICE_ID_DIGEST_BYTES: usize = 20;
/// Length of the TLS certificate fingerprint an id derives from, a SHA-256 digest.
pub const DEVICE_ID_FINGERPRINT_BYTES: usize = 32;
/// Length of every device id, prefix included.
pub const DEVICE_ID_CHARS: usize =
    DEVICE_ID_PREFIX.len() + (DEVICE_ID_DIGEST_BYTES * 8).div_ceil(5);
/// Separates the label from the fingerprint.
const LABEL_TERMINATOR: [u8; 1] = [0];

/// A fingerprint no device id derives from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceIdError {
    /// The fingerprint is not [`DEVICE_ID_FINGERPRINT_BYTES`] long.
    FingerprintLength,
}

impl fmt::Display for DeviceIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::FingerprintLength => "TLS certificate fingerprint has an invalid length",
        })
    }
}

impl std::error::Error for DeviceIdError {}

/// The id of the device whose TLS certificate has the SHA-256 digest `fingerprint`.
pub fn device_id_for_fingerprint(fingerprint: &[u8]) -> Result<String, DeviceIdError> {
    if fingerprint.len() != DEVICE_ID_FINGERPRINT_BYTES {
        return Err(DeviceIdError::FingerprintLength);
    }
    let digest = Sha256::new()
        .chain_update(DEVICE_ID_LABEL)
        .chain_update(LABEL_TERMINATOR)
        .chain_update(fingerprint)
        .finalize();
    let mut id = String::with_capacity(DEVICE_ID_CHARS);
    id.push_str(DEVICE_ID_PREFIX);
    id.extend(
        encode_base32(&digest[..DEVICE_ID_DIGEST_BYTES])
            .into_iter()
            .map(|digit| char::from(digit.to_ascii_lowercase())),
    );
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tls_fingerprint, validate_device_id};

    #[test]
    fn device_ids_follow_the_golden_vectors() {
        for (fingerprint, expected) in [
            ([0_u8; 32], "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3a"),
            ([0xff_u8; 32], "d-t29gzx6cm37a0rs5262hyhzns3r2adjf"),
            (
                tls_fingerprint(b"certificate"),
                "d-55dfzezfkwem7tgghxe8d4m5g1ag3x4b",
            ),
        ] {
            let id = device_id_for_fingerprint(&fingerprint).expect("derive device id");
            assert_eq!(id, expected);
            assert_eq!(id.len(), DEVICE_ID_CHARS);
            validate_device_id(&id).expect("a derived id is a valid device id");
        }
    }

    #[test]
    fn a_fingerprint_of_another_length_is_refused() {
        for length in [0, 20, 31, 33, 64] {
            assert_eq!(
                device_id_for_fingerprint(&vec![7; length]),
                Err(DeviceIdError::FingerprintLength)
            );
        }
    }
}
