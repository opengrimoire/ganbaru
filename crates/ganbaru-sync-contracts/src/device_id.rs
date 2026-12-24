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

/// Whether `id` is the id of the device whose TLS certificate has the SHA-256 digest
/// `fingerprint`.
pub fn device_id_matches(id: &str, fingerprint: &[u8; DEVICE_ID_FINGERPRINT_BYTES]) -> bool {
    device_id_for_fingerprint(fingerprint).is_ok_and(|derived| derived == id)
}

/// Whether `id` has the form [`device_id_for_fingerprint`] gives every device id.
pub fn is_derived_device_id(id: &str) -> bool {
    id.len() == DEVICE_ID_CHARS
        && id
            .strip_prefix(DEVICE_ID_PREFIX)
            .is_some_and(|digits| digits.bytes().all(is_digit))
}

/// Whether `byte` is a digit of the lowercase Crockford base32 alphabet.
fn is_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'z') && !matches!(byte, b'i' | b'l' | b'o' | b'u')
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
            assert!(is_derived_device_id(&id));
        }
    }

    #[test]
    fn only_the_derived_form_counts_as_a_derived_id() {
        for id in [
            "",
            "d-",
            "device-phone",
            "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3",
            "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3aa",
            "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3u",
            "d-TCQTGPBWK9T3DCPRF29YKXF6A3JMJV3A",
            "2-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3a",
        ] {
            assert!(!is_derived_device_id(id), "{id}");
        }
    }

    #[test]
    fn an_id_matches_only_the_fingerprint_it_derives_from() {
        let id = device_id_for_fingerprint(&[7; 32]).expect("derive device id");
        assert!(device_id_matches(&id, &[7; 32]));
        assert!(!device_id_matches(&id, &[8; 32]));
        assert!(!device_id_matches(&id.to_uppercase(), &[7; 32]));
        assert!(!device_id_matches("device-phone", &[7; 32]));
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
