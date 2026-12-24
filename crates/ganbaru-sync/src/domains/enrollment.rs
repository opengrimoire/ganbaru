//! Device enrollment adapter: the codec of a `device_enrollments` row and value checks that
//! decode every stored value with its bounded contract decoder.
//!
//! The binary values travel as lowercase hexadecimal text. The row key is a digest of the
//! space and the device id, which a reader recomputes from the decoded charter and certificate
//! before it trusts a row.

use ganbaru_sync_contracts::bounds::{
    MAX_CHARTER_BYTES, MAX_DEVICE_CERTIFICATE_BYTES, MAX_TLS_CERTIFICATE_BYTES,
    MAX_TLS_PROOF_SIGNATURE_BYTES,
};
use ganbaru_sync_contracts::ids::hex;
use ganbaru_sync_contracts::signing::domain_digest;
use ganbaru_sync_contracts::{
    Entry, Field, GroupId, PersonDevice, SignedCharter, SignedDeviceCertificate, SignedProposal,
    SpaceId, TableId, Value,
};

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::manifest::vault::enrollment::{ADAPTER, ENROLLMENTS_TABLE, group};

/// Characters of a row key: the hex SHA-256 of [`ENROLLMENT_KEY_DOMAIN`], the space, and the
/// device id.
pub const ENROLLMENT_KEY_CHARS: usize = 64;

/// Domain separator of the row key digest.
pub const ENROLLMENT_KEY_DOMAIN: &[u8] = b"ganbaru-sync/device-enrollment/v1";

/// Largest encoded signed `PersonDevice` proposal: the proposal header, the entry with the
/// longest certificate, TLS certificate, and TLS signature under four-byte length prefixes,
/// and the device signature.
pub const MAX_PROPOSAL_BYTES: usize = (1 + 16 + 32 + 32 + 8 + 1 + 4)
    + (MAX_DEVICE_CERTIFICATE_BYTES
        + 4
        + MAX_TLS_CERTIFICATE_BYTES
        + 4
        + MAX_TLS_PROOF_SIGNATURE_BYTES)
    + 64;

/// Largest `charter` text.
pub const MAX_CHARTER_CHARS: usize = 2 * MAX_CHARTER_BYTES;

/// Largest `certificate` text.
pub const MAX_CERTIFICATE_CHARS: usize = 2 * MAX_DEVICE_CERTIFICATE_BYTES;

/// Largest `proposal` text.
pub const MAX_PROPOSAL_CHARS: usize = 2 * MAX_PROPOSAL_BYTES;

/// A value of an enrollment row that does not decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnrollmentError(pub &'static str);

impl std::fmt::Display for EnrollmentError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for EnrollmentError {}

/// The row key of the request that `space` admit `device_id`.
pub fn enrollment_key(space: &SpaceId, device_id: &str) -> String {
    hex(&domain_digest(
        ENROLLMENT_KEY_DOMAIN,
        &[space.as_bytes(), device_id.as_bytes()],
    ))
}

/// Lowercase hex text of `bytes`.
pub fn encode_hex(bytes: &[u8]) -> String {
    hex(bytes)
}

/// The bytes of lowercase hex text of at most `max_bytes` bytes. Uppercase digits, an odd
/// length, or a longer text are refused, so every value has one encoding.
pub fn decode_hex(text: &str, max_bytes: usize) -> Result<Vec<u8>, EnrollmentError> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) || digits.len() > 2 * max_bytes {
        return Err(EnrollmentError("hex length"));
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(EnrollmentError("hex digit")),
    };
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[high, low]| Ok((digit(*high)? << 4) | digit(*low)?))
        .collect()
}

/// What the issuing desktop writes: the shared space's charter and the person-signed
/// certificate of the device the space should admit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentIssue {
    /// Charter of the shared space, signed by its founder.
    pub charter: SignedCharter,
    /// Certificate of the device, signed by its person.
    pub certificate: SignedDeviceCertificate,
}

impl EnrollmentIssue {
    /// The shared space the row asks to admit the device into.
    pub fn space(&self) -> SpaceId {
        self.charter.charter.space
    }

    /// The row key of the request.
    pub fn key(&self) -> String {
        enrollment_key(&self.space(), &self.certificate.certificate.device_id)
    }

    /// The `charter` and `certificate` texts.
    pub fn encode(&self) -> (String, String) {
        (
            encode_hex(&self.charter.encode()),
            encode_hex(&self.certificate.encode()),
        )
    }

    /// Decodes the two texts. The charter must be shared and its founder signature valid; the
    /// certificate's person signature is verified by its decoder.
    pub fn decode(charter: &str, certificate: &str) -> Result<Self, EnrollmentError> {
        let charter = SignedCharter::decode(&decode_hex(charter, MAX_CHARTER_BYTES)?)
            .map_err(|_| EnrollmentError("charter"))?;
        if charter.charter.shared_space_id().is_none() {
            return Err(EnrollmentError("charter of a personal space"));
        }
        charter
            .verify(&charter.charter.founder)
            .map_err(|_| EnrollmentError("charter signature"))?;
        let certificate = SignedDeviceCertificate::decode(&decode_hex(
            certificate,
            MAX_DEVICE_CERTIFICATE_BYTES,
        )?)
        .map_err(|_| EnrollmentError("device certificate"))?;
        Ok(Self {
            charter,
            certificate,
        })
    }
}

/// The signed `PersonDevice` proposal of `text`, its device signature verified by the decoder.
pub fn decode_proposal(text: &str) -> Result<SignedProposal, EnrollmentError> {
    let proposal = SignedProposal::decode(&decode_hex(text, MAX_PROPOSAL_BYTES)?)
        .map_err(|_| EnrollmentError("proposal"))?;
    match &proposal.proposal.entry {
        Entry::PersonDevice(_) => Ok(proposal),
        _ => Err(EnrollmentError("proposal is not a person device entry")),
    }
}

/// The `PersonDevice` entry of a proposal [`decode_proposal`] returned.
pub fn person_device(proposal: &SignedProposal) -> Option<&PersonDevice> {
    match &proposal.proposal.entry {
        Entry::PersonDevice(device) => Some(device),
        _ => None,
    }
}

/// Adapter of the device enrollment domain.
#[derive(Debug, Default, Clone, Copy)]
pub struct EnrollmentAdapter;

impl DomainAdapter for EnrollmentAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn derived(
        &self,
        _table: TableId,
        _group: GroupId,
        _value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        Ok(Vec::new())
    }

    fn priority(&self, _table: TableId, _group: GroupId, _value: &Value) -> u8 {
        0
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        if table != ENROLLMENTS_TABLE {
            return Ok(());
        }
        if group == group::ISSUE {
            let [Field::Text(charter), Field::Text(certificate)] = value.fields() else {
                return Err(AdapterError("enrollment issue"));
            };
            EnrollmentIssue::decode(charter, certificate)
                .map_err(|_| AdapterError("enrollment issue does not decode"))?;
        } else if group == group::PROPOSAL {
            match value.fields() {
                [Field::Null] => {}
                [Field::Text(proposal)] => {
                    decode_proposal(proposal)
                        .map_err(|_| AdapterError("enrollment proposal does not decode"))?;
                }
                _ => return Err(AdapterError("enrollment proposal")),
            }
        }
        Ok(())
    }

    /// Enrollment conflicts are never surfaced, so rows present nothing.
    fn presentation(&self, _table: TableId, _values: &[(GroupId, Value)]) -> Presentation {
        Presentation::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrollment_hex_round_trips_and_refuses_other_encodings() {
        let bytes = [0x00, 0x7f, 0xa5, 0xff];
        let text = encode_hex(&bytes);
        assert_eq!(text, "007fa5ff");
        assert_eq!(decode_hex(&text, 4), Ok(bytes.to_vec()));
        assert!(decode_hex(&text, 3).is_err(), "longer than the bound");
        assert!(decode_hex("007FA5FF", 4).is_err(), "uppercase");
        assert!(decode_hex("007", 4).is_err(), "odd length");
        assert!(decode_hex("0g", 4).is_err(), "not a digit");
        assert_eq!(decode_hex("", 4), Ok(Vec::new()));
    }

    #[test]
    fn enrollment_keys_separate_spaces_and_devices() {
        let space = SpaceId::from_bytes([1; 16]);
        let other = SpaceId::from_bytes([2; 16]);
        let key = enrollment_key(&space, "device-a");
        assert_eq!(key.len(), ENROLLMENT_KEY_CHARS);
        assert_ne!(key, enrollment_key(&other, "device-a"));
        assert_ne!(key, enrollment_key(&space, "device-b"));
        assert_eq!(key, enrollment_key(&space, "device-a"));
    }

    #[test]
    fn enrollment_values_that_do_not_decode_are_refused() {
        let adapter = EnrollmentAdapter;
        let text = |value: &str| Field::Text(value.to_owned());
        let value = |fields| Value::new(fields).unwrap();
        let issue = |charter: &str, certificate: &str| {
            adapter.validate(
                ENROLLMENTS_TABLE,
                group::ISSUE,
                &value(vec![text(charter), text(certificate)]),
            )
        };
        assert!(issue("", "").is_err());
        assert!(issue("00", "00").is_err());
        let proposal =
            |field| adapter.validate(ENROLLMENTS_TABLE, group::PROPOSAL, &value(vec![field]));
        assert_eq!(proposal(Field::Null), Ok(()));
        assert!(proposal(text("")).is_err());
        assert!(proposal(text("0102")).is_err());
        assert!(proposal(Field::Integer(1)).is_err());
    }
}
