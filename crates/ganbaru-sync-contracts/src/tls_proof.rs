//! Proofs that a device holds the TLS identity its device certificate names.
//!
//! A device certificate carries only the SHA-256 fingerprint of the device's TLS certificate,
//! and the person key that signs it never sees the TLS private key. A person device entry
//! therefore carries the DER TLS certificate and a signature by its key over the TLS proof domain
//! and the signed device certificate encoding. A verifier checks that the certificate hashes to
//! the certified fingerprint, takes its subject public key, and verifies the signature, so a
//! member cannot claim another device's fingerprint.
//!
//! Device TLS identities are ECDSA P-256 keys in self-signed certificates, the key type the
//! handoff pairing identity and the server identity generate. A certificate with any other key
//! type is refused rather than read loosely.

use crate::bounds::{MAX_TLS_CERTIFICATE_BYTES, MAX_TLS_PROOF_SIGNATURE_BYTES};
use crate::device_certificate::SignedDeviceCertificate;
use crate::signing::{TLS_PROOF_DOMAIN, domain_message};
use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_ASN1, ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, UnparsedPublicKey,
};
use sha2::{Digest, Sha256};
use std::fmt;

/// DER prefix of a P-256 subject public key info, up to the uncompressed point: the
/// `id-ecPublicKey` and `prime256v1` identifiers and a 66-byte bit string with no unused bits.
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];
/// Length of an uncompressed P-256 point.
const P256_POINT_BYTES: usize = 65;
/// DER tag of a sequence.
const TAG_SEQUENCE: u8 = 0x30;
/// DER tag of the explicit version field of a TBS certificate.
const TAG_VERSION: u8 = 0xa0;
/// DER tag of an integer.
const TAG_INTEGER: u8 = 0x02;

/// A TLS proof that cannot be made or does not verify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsProofError {
    /// The TLS certificate is empty, too large, or not a certificate this module reads.
    Certificate,
    /// The TLS certificate does not hash to the certified fingerprint.
    Fingerprint,
    /// The TLS certificate's key is not an ECDSA P-256 key.
    KeyType,
    /// The private key does not parse or does not belong to the TLS certificate.
    PrivateKey,
    /// The signature is too large or does not verify.
    Signature,
}

impl fmt::Display for TlsProofError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Certificate => "TLS proof certificate is invalid",
            Self::Fingerprint => "TLS proof certificate does not match the certified fingerprint",
            Self::KeyType => "TLS proof certificate key is not ECDSA P-256",
            Self::PrivateKey => "TLS proof private key does not match the certificate",
            Self::Signature => "TLS proof signature does not verify",
        })
    }
}

impl std::error::Error for TlsProofError {}

/// The SHA-256 fingerprint of a DER TLS certificate, as device certificates name it.
pub fn tls_fingerprint(certificate_der: &[u8]) -> [u8; 32] {
    Sha256::digest(certificate_der).into()
}

/// Signs the TLS proof of `certificate` with the PKCS #8 ECDSA P-256 key of the TLS certificate
/// `tls_certificate`, after checking that the certificate matches the certified fingerprint and
/// the key.
pub fn sign_tls_proof(
    certificate: &SignedDeviceCertificate,
    tls_certificate: &[u8],
    tls_private_key_pkcs8: &[u8],
) -> Result<Vec<u8>, TlsProofError> {
    let public_key = certified_public_key(certificate, tls_certificate)?;
    let random = SystemRandom::new();
    let key = EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_ASN1_SIGNING,
        tls_private_key_pkcs8,
        &random,
    )
    .map_err(|_| TlsProofError::PrivateKey)?;
    if ring::signature::KeyPair::public_key(&key).as_ref() != public_key {
        return Err(TlsProofError::PrivateKey);
    }
    let signature = key
        .sign(&random, &proof_message(certificate))
        .map_err(|_| TlsProofError::PrivateKey)?;
    Ok(signature.as_ref().to_vec())
}

/// Verifies that `signature` is the TLS proof of `certificate` by the key of `tls_certificate`,
/// and that `tls_certificate` is the one the certificate's fingerprint names.
pub fn verify_tls_proof(
    certificate: &SignedDeviceCertificate,
    tls_certificate: &[u8],
    signature: &[u8],
) -> Result<(), TlsProofError> {
    if signature.is_empty() || signature.len() > MAX_TLS_PROOF_SIGNATURE_BYTES {
        return Err(TlsProofError::Signature);
    }
    let public_key = certified_public_key(certificate, tls_certificate)?;
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public_key)
        .verify(&proof_message(certificate), signature)
        .map_err(|_| TlsProofError::Signature)
}

fn proof_message(certificate: &SignedDeviceCertificate) -> Vec<u8> {
    domain_message(TLS_PROOF_DOMAIN, &certificate.encode())
}

/// The uncompressed P-256 point of `tls_certificate`, once it matches the certified fingerprint.
fn certified_public_key<'a>(
    certificate: &SignedDeviceCertificate,
    tls_certificate: &'a [u8],
) -> Result<&'a [u8], TlsProofError> {
    if tls_certificate.is_empty() || tls_certificate.len() > MAX_TLS_CERTIFICATE_BYTES {
        return Err(TlsProofError::Certificate);
    }
    if tls_fingerprint(tls_certificate) != certificate.certificate.tls_fingerprint {
        return Err(TlsProofError::Fingerprint);
    }
    p256_public_key(tls_certificate)
}

/// The uncompressed P-256 point of a DER X.509 certificate's subject public key info.
///
/// The walk reads `Certificate { tbsCertificate { [0] version?, serialNumber, signature, issuer,
/// validity, subject, subjectPublicKeyInfo, .. }, .. }` and requires the whole certificate to be
/// one sequence.
fn p256_public_key(certificate: &[u8]) -> Result<&[u8], TlsProofError> {
    let (tag, outer, rest) = read_tlv(certificate)?;
    if tag != TAG_SEQUENCE || !rest.is_empty() {
        return Err(TlsProofError::Certificate);
    }
    let (tag, mut tbs, _) = read_tlv(outer)?;
    if tag != TAG_SEQUENCE {
        return Err(TlsProofError::Certificate);
    }
    let (tag, _, after) = read_tlv(tbs)?;
    if tag == TAG_VERSION {
        tbs = after;
    }
    let (tag, _, after) = read_tlv(tbs)?;
    if tag != TAG_INTEGER {
        return Err(TlsProofError::Certificate);
    }
    tbs = after;
    // Signature algorithm, issuer, validity, and subject.
    for _ in 0..4 {
        let (tag, _, after) = read_tlv(tbs)?;
        if tag != TAG_SEQUENCE {
            return Err(TlsProofError::Certificate);
        }
        tbs = after;
    }
    let (tag, _, after) = read_tlv(tbs)?;
    if tag != TAG_SEQUENCE {
        return Err(TlsProofError::Certificate);
    }
    let spki = &tbs[..tbs.len() - after.len()];
    if spki.len() != P256_SPKI_PREFIX.len() + P256_POINT_BYTES
        || spki[..P256_SPKI_PREFIX.len()] != P256_SPKI_PREFIX
    {
        return Err(TlsProofError::KeyType);
    }
    Ok(&spki[P256_SPKI_PREFIX.len()..])
}

/// Reads one DER tag, length, and value, returning the tag, the value, and what follows.
fn read_tlv(input: &[u8]) -> Result<(u8, &[u8], &[u8]), TlsProofError> {
    let (&tag, input) = input.split_first().ok_or(TlsProofError::Certificate)?;
    let (&first, mut input) = input.split_first().ok_or(TlsProofError::Certificate)?;
    let length = if first < 0x80 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 2 || input.len() < count {
            return Err(TlsProofError::Certificate);
        }
        let (bytes, rest) = input.split_at(count);
        input = rest;
        bytes
            .iter()
            .fold(0usize, |length, byte| (length << 8) | usize::from(*byte))
    };
    if input.len() < length {
        return Err(TlsProofError::Certificate);
    }
    let (value, rest) = input.split_at(length);
    Ok((tag, value, rest))
}
