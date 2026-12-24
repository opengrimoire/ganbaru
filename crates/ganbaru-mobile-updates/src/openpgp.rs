//! Verification of detached OpenPGP signatures made by the package repository key.
//!
//! This is a deliberately small subset of RFC 4880 and RFC 9580: an ASCII-armored v4 RSA
//! primary public key, and one ASCII-armored v4 binary-document signature (type 0x00) over
//! SHA-256, SHA-384, or SHA-512. Anything else is refused rather than interpreted. The
//! committed key file is the trust anchor, so its self-signatures, user IDs, and subkeys are
//! not evaluated; rotating the key means replacing that file. RSA verification runs in `ring`.

use base64::Engine as _;
use ring::{digest, signature};

/// The package repository public key committed with the app, which signs every release's
/// checksum manifest.
pub const PACKAGE_REPOSITORY_KEY: &str =
    include_str!("../../../apps/client/src-tauri/release-keys/ganbaru-package-repo.asc");

const PUBLIC_KEY_TAG: u8 = 6;
const SIGNATURE_TAG: u8 = 2;
const BINARY_DOCUMENT_SIGNATURE: u8 = 0x00;
const RSA_ENCRYPT_OR_SIGN: u8 = 1;
const RSA_SIGN_ONLY: u8 = 3;
const SUBPACKET_CREATION_TIME: u8 = 2;
const SUBPACKET_EXPIRATION_TIME: u8 = 3;
const SUBPACKET_ISSUER_KEY_ID: u8 = 16;
const SUBPACKET_ISSUER_FINGERPRINT: u8 = 33;
const CRITICAL_BIT: u8 = 0x80;
const MIN_MODULUS_BITS: usize = 2048;
const MAX_MODULUS_BITS: usize = 8192;

/// Why a key or signature is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureError {
    /// The ASCII armor is malformed or its checksum does not match.
    Armor,
    /// The packet structure is malformed or not the single packet expected.
    Packet,
    /// The key is not a v4 RSA key of a supported size.
    UnsupportedKey,
    /// The signature is not a v4 RSA binary-document signature with a supported hash.
    UnsupportedSignature,
    /// The signature names a different issuer than the trusted key.
    WrongIssuer,
    /// The signature has expired.
    Expired,
    /// The signature does not verify against the data and the trusted key.
    Invalid,
}

impl std::fmt::Display for SignatureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Armor => "the OpenPGP armor is malformed",
            Self::Packet => "the OpenPGP packets are malformed",
            Self::UnsupportedKey => "the OpenPGP key is not a supported RSA key",
            Self::UnsupportedSignature => "the OpenPGP signature uses an unsupported format",
            Self::WrongIssuer => "the checksum manifest is signed by another key",
            Self::Expired => "the checksum manifest signature has expired",
            Self::Invalid => "the checksum manifest signature does not verify",
        })
    }
}

impl std::error::Error for SignatureError {}

/// A v4 RSA public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    modulus: Vec<u8>,
    exponent: Vec<u8>,
    fingerprint: [u8; 20],
}

impl PublicKey {
    /// Read the primary key of an ASCII-armored public key block.
    pub fn from_armored(text: &str) -> Result<Self, SignatureError> {
        let bytes = dearmor(text, "PGP PUBLIC KEY BLOCK")?;
        let mut packets = Packets { rest: &bytes };
        let (tag, body) = packets.next_packet()?.ok_or(SignatureError::Packet)?;
        if tag != PUBLIC_KEY_TAG {
            return Err(SignatureError::Packet);
        }
        // Later packets (user IDs, self-signatures, subkeys) must still be well formed.
        while packets.next_packet()?.is_some() {}
        Self::from_packet_body(body)
    }

    fn from_packet_body(body: &[u8]) -> Result<Self, SignatureError> {
        let mut reader = Reader { rest: body };
        if reader.byte()? != 4 {
            return Err(SignatureError::UnsupportedKey);
        }
        reader.take(4)?;
        if !matches!(reader.byte()?, RSA_ENCRYPT_OR_SIGN | RSA_SIGN_ONLY) {
            return Err(SignatureError::UnsupportedKey);
        }
        let modulus = reader.mpi()?.to_vec();
        let exponent = reader.mpi()?.to_vec();
        if !reader.rest.is_empty() {
            return Err(SignatureError::Packet);
        }
        let modulus_bits = modulus.len() * 8 - modulus[0].leading_zeros() as usize;
        if !(MIN_MODULUS_BITS..=MAX_MODULUS_BITS).contains(&modulus_bits) {
            return Err(SignatureError::UnsupportedKey);
        }
        let body_length = u16::try_from(body.len()).map_err(|_| SignatureError::Packet)?;
        let mut context = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
        context.update(&[0x99]);
        context.update(&body_length.to_be_bytes());
        context.update(body);
        let mut fingerprint = [0_u8; 20];
        fingerprint.copy_from_slice(context.finish().as_ref());
        Ok(Self {
            modulus,
            exponent,
            fingerprint,
        })
    }

    /// The v4 fingerprint.
    pub fn fingerprint(&self) -> &[u8; 20] {
        &self.fingerprint
    }

    fn key_id(&self) -> &[u8] {
        &self.fingerprint[12..]
    }
}

/// Verify an ASCII-armored detached signature over `data`.
///
/// `now_unix_seconds` decides whether a signature with an expiration time has expired.
pub fn verify_detached(
    key: &PublicKey,
    data: &[u8],
    armored_signature: &str,
    now_unix_seconds: u64,
) -> Result<(), SignatureError> {
    let bytes = dearmor(armored_signature, "PGP SIGNATURE")?;
    let mut packets = Packets { rest: &bytes };
    let (tag, body) = packets.next_packet()?.ok_or(SignatureError::Packet)?;
    if tag != SIGNATURE_TAG || packets.next_packet()?.is_some() {
        return Err(SignatureError::Packet);
    }
    let parsed = ParsedSignature::parse(body)?;
    parsed.check_issuer_and_time(key, now_unix_seconds)?;

    let hashed_length =
        u32::try_from(parsed.hashed_prefix.len()).map_err(|_| SignatureError::Packet)?;
    let mut message = Vec::with_capacity(data.len() + parsed.hashed_prefix.len() + 6);
    message.extend_from_slice(data);
    message.extend_from_slice(parsed.hashed_prefix);
    message.extend_from_slice(&[4, 0xff]);
    message.extend_from_slice(&hashed_length.to_be_bytes());

    let message_digest = digest::digest(parsed.hash.digest, &message);
    if message_digest.as_ref()[..2] != parsed.digest_prefix {
        return Err(SignatureError::Invalid);
    }
    if parsed.value.len() > key.modulus.len() {
        return Err(SignatureError::Invalid);
    }
    let mut padded = vec![0_u8; key.modulus.len() - parsed.value.len()];
    padded.extend_from_slice(parsed.value);
    signature::RsaPublicKeyComponents {
        n: key.modulus.as_slice(),
        e: key.exponent.as_slice(),
    }
    .verify(parsed.hash.rsa, &message, &padded)
    .map_err(|_| SignatureError::Invalid)
}

#[derive(Clone, Copy)]
struct HashAlgorithm {
    digest: &'static digest::Algorithm,
    rsa: &'static signature::RsaParameters,
}

impl HashAlgorithm {
    fn from_id(id: u8) -> Option<Self> {
        match id {
            8 => Some(Self {
                digest: &digest::SHA256,
                rsa: &signature::RSA_PKCS1_2048_8192_SHA256,
            }),
            9 => Some(Self {
                digest: &digest::SHA384,
                rsa: &signature::RSA_PKCS1_2048_8192_SHA384,
            }),
            10 => Some(Self {
                digest: &digest::SHA512,
                rsa: &signature::RSA_PKCS1_2048_8192_SHA512,
            }),
            _ => None,
        }
    }
}

struct ParsedSignature<'a> {
    hash: HashAlgorithm,
    /// The signature packet from its version through the hashed subpackets.
    hashed_prefix: &'a [u8],
    creation_time: u32,
    expiration_seconds: Option<u32>,
    issuer_fingerprint: Option<&'a [u8]>,
    issuer_key_ids: Vec<&'a [u8]>,
    digest_prefix: [u8; 2],
    value: &'a [u8],
}

impl<'a> ParsedSignature<'a> {
    fn parse(body: &'a [u8]) -> Result<Self, SignatureError> {
        let mut reader = Reader { rest: body };
        if reader.byte()? != 4 || reader.byte()? != BINARY_DOCUMENT_SIGNATURE {
            return Err(SignatureError::UnsupportedSignature);
        }
        if !matches!(reader.byte()?, RSA_ENCRYPT_OR_SIGN | RSA_SIGN_ONLY) {
            return Err(SignatureError::UnsupportedSignature);
        }
        let hash =
            HashAlgorithm::from_id(reader.byte()?).ok_or(SignatureError::UnsupportedSignature)?;
        let hashed_length = usize::from(reader.u16()?);
        let hashed = reader.take(hashed_length)?;
        let hashed_prefix = &body[..6 + hashed_length];
        let unhashed_length = usize::from(reader.u16()?);
        let unhashed = reader.take(unhashed_length)?;
        let digest_prefix = [reader.byte()?, reader.byte()?];
        let value = reader.mpi()?;
        if !reader.rest.is_empty() {
            return Err(SignatureError::Packet);
        }

        let mut creation_time = None;
        let mut expiration_seconds = None;
        let mut issuer_fingerprint = None;
        let mut issuer_key_ids = Vec::new();
        for subpacket in (Subpackets { rest: hashed }) {
            let (kind, critical, data) = subpacket?;
            match kind {
                SUBPACKET_CREATION_TIME => {
                    if creation_time.replace(be_u32(data)?).is_some() {
                        return Err(SignatureError::UnsupportedSignature);
                    }
                }
                SUBPACKET_EXPIRATION_TIME => {
                    if expiration_seconds.replace(be_u32(data)?).is_some() {
                        return Err(SignatureError::UnsupportedSignature);
                    }
                }
                SUBPACKET_ISSUER_FINGERPRINT => {
                    if data.len() != 21 || data[0] != 4 {
                        return Err(SignatureError::WrongIssuer);
                    }
                    if issuer_fingerprint.replace(&data[1..]).is_some() {
                        return Err(SignatureError::UnsupportedSignature);
                    }
                }
                SUBPACKET_ISSUER_KEY_ID => issuer_key_ids.push(data),
                _ if critical => return Err(SignatureError::UnsupportedSignature),
                _ => {}
            }
        }
        // Unhashed subpackets are not covered by the signature; only their issuer hint is read,
        // so a mismatch is reported as the wrong key instead of a bad signature.
        for subpacket in (Subpackets { rest: unhashed }) {
            let (kind, _, data) = subpacket?;
            if kind == SUBPACKET_ISSUER_KEY_ID {
                issuer_key_ids.push(data);
            }
        }

        Ok(Self {
            hash,
            hashed_prefix,
            creation_time: creation_time.ok_or(SignatureError::UnsupportedSignature)?,
            expiration_seconds: expiration_seconds.filter(|seconds| *seconds != 0),
            issuer_fingerprint,
            issuer_key_ids,
            digest_prefix,
            value,
        })
    }

    fn check_issuer_and_time(&self, key: &PublicKey, now: u64) -> Result<(), SignatureError> {
        if self
            .issuer_fingerprint
            .is_some_and(|fingerprint| fingerprint != key.fingerprint())
            || self.issuer_key_ids.iter().any(|id| *id != key.key_id())
        {
            return Err(SignatureError::WrongIssuer);
        }
        if let Some(seconds) = self.expiration_seconds
            && now >= u64::from(self.creation_time) + u64::from(seconds)
        {
            return Err(SignatureError::Expired);
        }
        Ok(())
    }
}

fn be_u32(data: &[u8]) -> Result<u32, SignatureError> {
    let bytes: [u8; 4] = data.try_into().map_err(|_| SignatureError::Packet)?;
    Ok(u32::from_be_bytes(bytes))
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], SignatureError> {
        let (taken, rest) = self
            .rest
            .split_at_checked(length)
            .ok_or(SignatureError::Packet)?;
        self.rest = rest;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, SignatureError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, SignatureError> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, SignatureError> {
        be_u32(self.take(4)?)
    }

    /// A multiprecision integer, which must be non-zero and carry no leading zero bytes.
    fn mpi(&mut self) -> Result<&'a [u8], SignatureError> {
        let bits = usize::from(self.u16()?);
        let value = self.take(bits.div_ceil(8))?;
        let Some(first) = value.first() else {
            return Err(SignatureError::Packet);
        };
        if bits.div_ceil(8) * 8 - first.leading_zeros() as usize != bits {
            return Err(SignatureError::Packet);
        }
        Ok(value)
    }
}

struct Packets<'a> {
    rest: &'a [u8],
}

impl<'a> Packets<'a> {
    /// The next packet's tag and body. Partial and indeterminate lengths are refused because
    /// neither key blocks nor detached signatures use them.
    fn next_packet(&mut self) -> Result<Option<(u8, &'a [u8])>, SignatureError> {
        if self.rest.is_empty() {
            return Ok(None);
        }
        let mut reader = Reader { rest: self.rest };
        let header = reader.byte()?;
        if header & 0x80 == 0 {
            return Err(SignatureError::Packet);
        }
        let (tag, length) = if header & 0x40 != 0 {
            let first = reader.byte()?;
            let length = match first {
                0..=191 => usize::from(first),
                192..=223 => ((usize::from(first) - 192) << 8) + usize::from(reader.byte()?) + 192,
                255 => usize::try_from(reader.u32()?).map_err(|_| SignatureError::Packet)?,
                _ => return Err(SignatureError::Packet),
            };
            (header & 0x3f, length)
        } else {
            let length = match header & 0x03 {
                0 => usize::from(reader.byte()?),
                1 => usize::from(reader.u16()?),
                2 => usize::try_from(reader.u32()?).map_err(|_| SignatureError::Packet)?,
                _ => return Err(SignatureError::Packet),
            };
            ((header >> 2) & 0x0f, length)
        };
        let body = reader.take(length)?;
        self.rest = reader.rest;
        Ok(Some((tag, body)))
    }
}

struct Subpackets<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Subpackets<'a> {
    /// The subpacket type without its critical bit, whether it is critical, and its data.
    type Item = Result<(u8, bool, &'a [u8]), SignatureError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let mut reader = Reader { rest: self.rest };
        let item = (|| {
            let first = reader.byte()?;
            let length = match first {
                0..=191 => usize::from(first),
                192..=254 => ((usize::from(first) - 192) << 8) + usize::from(reader.byte()?) + 192,
                255 => usize::try_from(reader.u32()?).map_err(|_| SignatureError::Packet)?,
            };
            let content = reader.take(length)?;
            let (&kind, data) = content.split_first().ok_or(SignatureError::Packet)?;
            Ok((kind & !CRITICAL_BIT, kind & CRITICAL_BIT != 0, data))
        })();
        match item {
            Ok(value) => {
                self.rest = reader.rest;
                Some(Ok(value))
            }
            Err(error) => {
                self.rest = &[];
                Some(Err(error))
            }
        }
    }
}

/// Decode ASCII armor with the given label, checking its CRC-24 when present.
fn dearmor(text: &str, label: &str) -> Result<Vec<u8>, SignatureError> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let mut lines = text
        .lines()
        .map(|line| line.trim_end_matches([' ', '\t', '\r']));
    loop {
        let line = lines.next().ok_or(SignatureError::Armor)?;
        if line == begin {
            break;
        }
        if !line.trim().is_empty() {
            return Err(SignatureError::Armor);
        }
    }
    // Armor headers run until the first blank line.
    loop {
        let line = lines.next().ok_or(SignatureError::Armor)?;
        if line.is_empty() {
            break;
        }
        if !line.contains(": ") {
            return Err(SignatureError::Armor);
        }
    }
    let mut body = String::new();
    let mut checksum = None;
    loop {
        let line = lines.next().ok_or(SignatureError::Armor)?;
        if line == end {
            break;
        }
        if checksum.is_some() {
            return Err(SignatureError::Armor);
        }
        if let Some(value) = line.strip_prefix('=') {
            checksum = Some(value.to_owned());
        } else {
            body.push_str(line);
        }
    }
    if lines.any(|line| !line.trim().is_empty()) {
        return Err(SignatureError::Armor);
    }
    let engine = base64::engine::general_purpose::STANDARD;
    let bytes = engine.decode(body).map_err(|_| SignatureError::Armor)?;
    if let Some(checksum) = checksum {
        let expected = engine.decode(checksum).map_err(|_| SignatureError::Armor)?;
        if expected.as_slice() != &crc24(&bytes).to_be_bytes()[1..] {
            return Err(SignatureError::Armor);
        }
    }
    if bytes.is_empty() {
        return Err(SignatureError::Armor);
    }
    Ok(bytes)
}

fn crc24(data: &[u8]) -> u32 {
    let mut crc: u32 = 0x00b7_04ce;
    for byte in data {
        crc ^= u32::from(*byte) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x0100_0000 != 0 {
                crc ^= 0x0186_4cfb;
            }
        }
    }
    crc & 0x00ff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_MANIFEST: &[u8] = include_bytes!("../fixtures/release-SHA256SUMS");
    const RELEASE_SIGNATURE: &str = include_str!("../fixtures/release-SHA256SUMS.asc");
    const TEST_KEY: &str = include_str!("../fixtures/test-key.asc");
    const TEST_MANIFEST: &[u8] = include_bytes!("../fixtures/test-SHA256SUMS");
    const TEST_SIGNATURE: &str = include_str!("../fixtures/test-SHA256SUMS.asc");
    /// 2026-12-04, after both fixture signatures were made.
    const NOW: u64 = 1_796_400_000;

    fn package_key() -> PublicKey {
        PublicKey::from_armored(PACKAGE_REPOSITORY_KEY).expect("package key parses")
    }

    fn test_key() -> PublicKey {
        PublicKey::from_armored(TEST_KEY).expect("test key parses")
    }

    fn hex(bytes: &[u8]) -> String {
        crate::checksums::to_hex(bytes)
    }

    #[test]
    fn reads_the_committed_package_repository_key() {
        assert_eq!(
            hex(package_key().fingerprint()),
            "04c007bfaad2c4d564784dc4cca260da92335fe0"
        );
    }

    #[test]
    fn accepts_a_published_release_manifest_signature() {
        verify_detached(&package_key(), RELEASE_MANIFEST, RELEASE_SIGNATURE, NOW)
            .expect("release signature verifies");
    }

    #[test]
    fn accepts_a_sha256_signature_from_its_own_key() {
        verify_detached(&test_key(), TEST_MANIFEST, TEST_SIGNATURE, NOW)
            .expect("test signature verifies");
    }

    #[test]
    fn rejects_a_tampered_manifest() {
        let mut tampered = RELEASE_MANIFEST.to_vec();
        tampered[0] = if tampered[0] == b'0' { b'1' } else { b'0' };
        assert_eq!(
            verify_detached(&package_key(), &tampered, RELEASE_SIGNATURE, NOW),
            Err(SignatureError::Invalid)
        );
        let mut extended = RELEASE_MANIFEST.to_vec();
        extended.extend_from_slice(b"\n");
        assert_eq!(
            verify_detached(&package_key(), &extended, RELEASE_SIGNATURE, NOW),
            Err(SignatureError::Invalid)
        );
    }

    #[test]
    fn rejects_a_signature_from_another_key() {
        assert_eq!(
            verify_detached(&package_key(), TEST_MANIFEST, TEST_SIGNATURE, NOW),
            Err(SignatureError::WrongIssuer)
        );
        assert_eq!(
            verify_detached(&test_key(), RELEASE_MANIFEST, RELEASE_SIGNATURE, NOW),
            Err(SignatureError::WrongIssuer)
        );
    }

    #[test]
    fn rejects_a_signature_whose_issuer_hint_was_rewritten() {
        // Rewriting the unhashed issuer key ID of the test signature to the package key's ID
        // passes the issuer check only if the hashed fingerprint is ignored; it is not.
        let bytes = dearmor(TEST_SIGNATURE, "PGP SIGNATURE").unwrap();
        let key_id = &package_key().fingerprint()[12..].to_vec();
        let test_id = test_key().fingerprint()[12..].to_vec();
        let position = bytes
            .windows(8)
            .rposition(|window| window == test_id.as_slice())
            .unwrap();
        let mut rewritten = bytes.clone();
        rewritten[position..position + 8].copy_from_slice(key_id);
        let armored = armor(&rewritten);
        assert_eq!(
            verify_detached(&package_key(), TEST_MANIFEST, &armored, NOW),
            Err(SignatureError::WrongIssuer)
        );
    }

    #[test]
    fn rejects_a_corrupted_signature_value() {
        let mut bytes = dearmor(RELEASE_SIGNATURE, "PGP SIGNATURE").unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        assert_eq!(
            verify_detached(&package_key(), RELEASE_MANIFEST, &armor(&bytes), NOW),
            Err(SignatureError::Invalid)
        );
    }

    #[test]
    fn rejects_malformed_armor() {
        let without_end = RELEASE_SIGNATURE.replace("-----END PGP SIGNATURE-----", "");
        let wrong_label = RELEASE_SIGNATURE.replace("PGP SIGNATURE", "PGP MESSAGE");
        let bad_checksum = RELEASE_SIGNATURE.replace("=Cr01", "=AAAA");
        let leading_text = format!("hello\n{RELEASE_SIGNATURE}");
        for armored in [without_end, wrong_label, bad_checksum, leading_text] {
            assert_eq!(
                verify_detached(&package_key(), RELEASE_MANIFEST, &armored, NOW),
                Err(SignatureError::Armor)
            );
        }
    }

    #[test]
    fn rejects_a_key_block_in_place_of_a_signature() {
        assert_eq!(
            verify_detached(
                &package_key(),
                RELEASE_MANIFEST,
                PACKAGE_REPOSITORY_KEY,
                NOW
            ),
            Err(SignatureError::Armor)
        );
    }

    #[test]
    fn rejects_text_mode_and_unsupported_hash_signatures() {
        let bytes = dearmor(TEST_SIGNATURE, "PGP SIGNATURE").unwrap();
        // The signature packet uses a three-byte header, so its body starts at index 3.
        let mut text_mode = bytes.clone();
        text_mode[4] = 0x01;
        let mut sha1 = bytes.clone();
        sha1[6] = 2;
        for altered in [text_mode, sha1] {
            assert_eq!(
                verify_detached(&test_key(), TEST_MANIFEST, &armor(&altered), NOW),
                Err(SignatureError::UnsupportedSignature)
            );
        }
    }

    #[test]
    fn rejects_trailing_packets_after_the_signature() {
        let mut bytes = dearmor(RELEASE_SIGNATURE, "PGP SIGNATURE").unwrap();
        bytes.extend_from_slice(&[0xc2, 0x00]);
        assert_eq!(
            verify_detached(&package_key(), RELEASE_MANIFEST, &armor(&bytes), NOW),
            Err(SignatureError::Packet)
        );
    }

    #[test]
    fn rejects_an_expired_signature() {
        let parsed_bytes = dearmor(TEST_SIGNATURE, "PGP SIGNATURE").unwrap();
        let body = &parsed_bytes[3..];
        let mut parsed = ParsedSignature::parse(body).unwrap();
        parsed.expiration_seconds = Some(60);
        let created = u64::from(parsed.creation_time);
        assert_eq!(
            parsed.check_issuer_and_time(&test_key(), created + 60),
            Err(SignatureError::Expired)
        );
        assert_eq!(
            parsed.check_issuer_and_time(&test_key(), created + 59),
            Ok(())
        );
    }

    #[test]
    fn computes_the_armor_checksum() {
        // The CRC-24 of no data is the initial value, by definition of the algorithm.
        assert_eq!(crc24(&[]), 0x00b7_04ce);
        let bytes = dearmor(RELEASE_SIGNATURE, "PGP SIGNATURE").unwrap();
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(&crc24(&bytes).to_be_bytes()[1..]),
            "Cr01"
        );
    }

    fn armor(bytes: &[u8]) -> String {
        let engine = base64::engine::general_purpose::STANDARD;
        let checksum = engine.encode(&crc24(bytes).to_be_bytes()[1..]);
        format!(
            "-----BEGIN PGP SIGNATURE-----\n\n{}\n={checksum}\n-----END PGP SIGNATURE-----\n",
            engine.encode(bytes)
        )
    }
}
