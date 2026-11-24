//! Device certificates: a person key vouching for one of that person's devices.
//!
//! Big endian: version (1, value 1) | person public key (32) | device id length (1) and device id
//! | device public key (32) | TLS fingerprint (32) | device encryption public key (32) | device
//! kind (1) | issued at milliseconds (8) | person signature (64) over the device certificate domain
//! and everything before it.
//!
//! A sibling device that holds the person key issues the certificate, and a person device entry
//! carries it into each space the person belongs to. The certificate names no device label, so
//! the other people of a space learn an opaque device id and its form factor, never a device
//! name. Decoding verifies the signature against the embedded person key; whether that person is
//! admitted to the space is the authorization log's question.

use crate::authorization::DeviceKind;
use crate::bounds::{MAX_DEVICE_CERTIFICATE_BYTES, TLS_FINGERPRINT_BYTES};
use crate::certificate::{CertificateError, read_device_id, validate_device_id};
use crate::codec::{CodecError, Reader, Writer};
use crate::crypto::{ENCRYPTION_PUBLIC_KEY_BYTES, EncryptionPublicKey};
use crate::keys::{DevicePublicKey, PUBLIC_KEY_BYTES};
use crate::signing::{DEVICE_CERTIFICATE_DOMAIN, domain_message};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES, verify};
use std::fmt;

const DEVICE_CERTIFICATE_VERSION: u8 = 1;

/// A device certificate that cannot be issued, decoded, or verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceCertificateError {
    /// The encoding is malformed or exceeds a bound.
    Codec(CodecError),
    /// The certificate version is unknown.
    Version,
    /// The device id is not a valid identifier.
    DeviceId,
    /// The signing key is not the certified person key.
    WrongPerson,
    /// The person signature does not verify.
    Signature,
}

impl fmt::Display for DeviceCertificateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => write!(formatter, "device certificate: {error}"),
            Self::Version => formatter.write_str("device certificate version is unsupported"),
            Self::DeviceId => formatter.write_str("device certificate device id is invalid"),
            Self::WrongPerson => formatter.write_str("device certificate person key mismatch"),
            Self::Signature => formatter.write_str("device certificate signature does not verify"),
        }
    }
}

impl std::error::Error for DeviceCertificateError {}

impl From<CodecError> for DeviceCertificateError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<CertificateError> for DeviceCertificateError {
    fn from(error: CertificateError) -> Self {
        match error {
            CertificateError::Codec(error) => Self::Codec(error),
            _ => Self::DeviceId,
        }
    }
}

/// Unsigned device certificate contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCertificate {
    /// The person the device belongs to, whose key signs the certificate.
    pub person_key: PersonPublicKey,
    /// Handoff device id.
    pub device_id: String,
    /// Device key that signs the device's writer certificates and proposals.
    pub device_key: DevicePublicKey,
    /// TLS certificate fingerprint the device presents.
    pub tls_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// Encryption key that space keys are sealed to.
    pub encryption_key: EncryptionPublicKey,
    /// Form factor, which decides whether the device may anchor a space.
    pub device_kind: DeviceKind,
    /// Issue time in Unix milliseconds.
    pub issued_at_ms: i64,
}

/// A device certificate with its person signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedDeviceCertificate {
    /// Certified contents.
    pub certificate: DeviceCertificate,
    /// Person signature over the device certificate domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

fn encode_unsigned(certificate: &DeviceCertificate, writer: &mut Writer) {
    writer.u8(DEVICE_CERTIFICATE_VERSION);
    writer.raw(certificate.person_key.as_bytes());
    writer.bytes_u8(certificate.device_id.as_bytes());
    writer.raw(certificate.device_key.as_bytes());
    writer.raw(&certificate.tls_fingerprint);
    writer.raw(certificate.encryption_key.as_bytes());
    writer.u8(certificate.device_kind.as_u8());
    writer.i64(certificate.issued_at_ms);
}

fn signed_message(certificate: &DeviceCertificate) -> Vec<u8> {
    let mut writer = Writer::default();
    encode_unsigned(certificate, &mut writer);
    domain_message(DEVICE_CERTIFICATE_DOMAIN, writer.as_bytes())
}

/// Signs a device certificate with the person key it names.
pub fn sign_device_certificate(
    certificate: &DeviceCertificate,
    person: &PersonKeyPair,
) -> Result<SignedDeviceCertificate, DeviceCertificateError> {
    validate_device_id(&certificate.device_id)?;
    if person.public_key() != certificate.person_key {
        return Err(DeviceCertificateError::WrongPerson);
    }
    let signature = person.sign(&signed_message(certificate));
    Ok(SignedDeviceCertificate {
        certificate: certificate.clone(),
        signature,
    })
}

impl SignedDeviceCertificate {
    /// Appends the canonical encoding.
    pub fn encode_into(&self, writer: &mut Writer) {
        encode_unsigned(&self.certificate, writer);
        writer.raw(&self.signature);
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_into(&mut writer);
        writer.into_bytes()
    }

    /// Reads one certificate and verifies its person signature.
    pub fn decode_from(reader: &mut Reader<'_>) -> Result<Self, DeviceCertificateError> {
        if reader.u8()? != DEVICE_CERTIFICATE_VERSION {
            return Err(DeviceCertificateError::Version);
        }
        let person_key = PersonPublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let device_id = read_device_id(reader)?;
        let device_key = DevicePublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let tls_fingerprint = reader.array::<TLS_FINGERPRINT_BYTES>()?;
        let encryption_key =
            EncryptionPublicKey::from_bytes(reader.array::<ENCRYPTION_PUBLIC_KEY_BYTES>()?)
                .map_err(|_| CodecError::Malformed("encryption key"))?;
        let device_kind =
            DeviceKind::from_u8(reader.u8()?).ok_or(CodecError::Malformed("device kind"))?;
        let issued_at_ms = reader.i64()?;
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        let certificate = DeviceCertificate {
            person_key,
            device_id,
            device_key,
            tls_fingerprint,
            encryption_key,
            device_kind,
            issued_at_ms,
        };
        verify(
            &certificate.person_key,
            &signed_message(&certificate),
            &signature,
        )
        .map_err(|_| DeviceCertificateError::Signature)?;
        Ok(Self {
            certificate,
            signature,
        })
    }

    /// Decodes a complete certificate encoding and verifies its person signature.
    pub fn decode(bytes: &[u8]) -> Result<Self, DeviceCertificateError> {
        if bytes.len() > MAX_DEVICE_CERTIFICATE_BYTES {
            return Err(CodecError::Bounds("device certificate").into());
        }
        let mut reader = Reader::new(bytes);
        let certificate = Self::decode_from(&mut reader)?;
        reader.finish()?;
        Ok(certificate)
    }
}
