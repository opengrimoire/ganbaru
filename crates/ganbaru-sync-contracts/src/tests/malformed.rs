//! Malformed input for every remote decoder of signed and sealed artifacts: truncation at every
//! length, trailing bytes, seeded mutation under a canonical re-encoding oracle, hostile inner
//! payloads signed again so they reach the checks behind the signature, and oversized counts
//! that must be refused before anything is allocated for them.

use super::authorization::bind_entries;
use super::fixtures::{
    GOLDEN_DEVICE_ID, XorShift, admin_key, certificate_for, device_key, golden_authorization_log,
    golden_cause, golden_chain, golden_charter, golden_device_certificate, golden_entries,
    golden_group, golden_key_entries, golden_person_device, golden_person_entries,
    golden_shared_charter, other_writer_id, other_writer_key, proposal, writer_id, writer_key,
};
use super::mutation::mutate;
use crate::codec::{CodecError, Writer};
use crate::op::{GROUP_FORMAT_VERSION, OPERATION_MAGIC};
use crate::signing::{DEVICE_PROPOSAL_DOMAIN, PROPOSAL_DOMAIN};
use crate::{
    AuthorizationError, AuthorizationRecord, Content, Entry, Envelope, SignedCertificate,
    SignedCharter, SignedDeviceCertificate, SignedProposal, VersionVector, WriterId, WriterKeyPair,
    verify_tls_proof,
};

/// Mutations tried per vector; each decode is cheap, so this stays fast in debug builds.
const MUTATIONS: usize = 1_500;

/// The proposal format version the golden proposals carry.
const PROPOSAL_FORMAT: u8 = 2;

/// Bytes of a proposal before its entry: version, space, charter digest, author, creation time,
/// kind, and the entry length prefix.
const PROPOSAL_PREFIX_BYTES: usize = 1 + 16 + 32 + 32 + 8 + 1 + 4;

/// Decodes `bytes` and returns the canonical encoding of what it accepted, or `None` when it
/// refused them.
pub(super) type Reencode<'a> = &'a dyn Fn(&[u8]) -> Option<Vec<u8>>;

/// Asserts that `reencode` accepts `bytes` exactly, refuses every proper prefix, and refuses the
/// encoding followed by trailing bytes.
pub(super) fn assert_strict(name: &str, bytes: &[u8], reencode: Reencode<'_>) {
    assert_eq!(reencode(bytes).as_deref(), Some(bytes), "{name}: baseline");
    for length in 0..bytes.len() {
        assert_eq!(
            reencode(&bytes[..length]),
            None,
            "{name}: accepted a {length} byte prefix"
        );
    }
    for tail in [&[0u8][..], &[0xff; 9]] {
        let mut extended = bytes.to_vec();
        extended.extend_from_slice(tail);
        assert_eq!(
            reencode(&extended),
            None,
            "{name}: accepted {} trailing bytes",
            tail.len()
        );
    }
}

/// Asserts that seeded mutations of `bytes` never panic `reencode`, and that whatever it accepts
/// is the canonical encoding of the value it decoded, so no two encodings mean the same thing.
pub(super) fn assert_canonical_under_mutation(
    name: &str,
    bytes: &[u8],
    seed: u64,
    reencode: Reencode<'_>,
) {
    let mut random = XorShift::new(seed);
    for _ in 0..MUTATIONS {
        let mutated = mutate(bytes, &mut random);
        if let Some(encoding) = reencode(&mutated) {
            assert_eq!(
                encoding, mutated,
                "{name}: accepted a non-canonical encoding"
            );
        }
    }
}

/// Runs [`assert_strict`] and [`assert_canonical_under_mutation`] on one vector.
pub(super) fn assert_malformed_refused(
    name: &str,
    bytes: &[u8],
    seed: u64,
    reencode: Reencode<'_>,
) {
    assert_strict(name, bytes, reencode);
    assert_canonical_under_mutation(name, bytes, seed, reencode);
}

fn proposal_vectors() -> Vec<(&'static str, SignedProposal)> {
    golden_entries()
        .into_iter()
        .chain(golden_key_entries())
        .chain(golden_person_entries())
        .map(|(name, entry, _)| (name, proposal(entry, 0)))
        .collect()
}

/// One valid record per golden entry kind, and the golden handover record.
fn record_vectors() -> Vec<(&'static str, AuthorizationRecord)> {
    let mut records: Vec<_> = golden_entries()
        .into_iter()
        .chain(golden_key_entries())
        .chain(golden_person_entries())
        .chain(bind_entries())
        .map(|(name, entry, sequencing)| {
            let record = AuthorizationRecord {
                epoch: 0,
                revision: 1,
                previous_entry_hash: golden_charter().hash(),
                anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
                proposal: proposal(entry, 0),
                sequencing,
            };
            (name, record)
        })
        .collect();
    let (name, handover, _, _) = golden_authorization_log().pop().unwrap();
    let Content::Authorization(record) = handover.content else {
        panic!("the golden log ends with an authorization operation");
    };
    records.push((name, *record));
    records
}

fn record_reencode(bytes: &[u8]) -> Option<Vec<u8>> {
    AuthorizationRecord::decode(bytes)
        .ok()
        .map(|record| record.encode())
}

/// Splits a record encoding into the bytes before its proposal's entry, the entry, and the
/// sequencing body after the proposal signature and the sequencing length prefix.
fn record_parts(record: &AuthorizationRecord) -> (Vec<u8>, Vec<u8>) {
    let proposal = record.proposal.encode();
    let entry = proposal[PROPOSAL_PREFIX_BYTES..proposal.len() - 64].to_vec();
    let encoded = record.encode();
    let sequencing = encoded[record_head_bytes(record) + proposal.len() + 4..].to_vec();
    (entry, sequencing)
}

/// Bytes of a record before its proposal: epoch, revision, previous entry hash, and anchor id.
fn record_head_bytes(record: &AuthorizationRecord) -> usize {
    4 + 8 + 32 + 1 + record.anchor_device_id.len()
}

/// Builds a record around `entry` and `sequencing` with the proposal signed again by the key its
/// golden entry is signed with, as a hostile admin or anchor device could.
fn resigned_record(
    record: &AuthorizationRecord,
    kind: u8,
    entry: &[u8],
    sequencing: &[u8],
) -> Vec<u8> {
    let proposal = &record.proposal.proposal;
    let mut unsigned = Writer::default();
    unsigned.u8(PROPOSAL_FORMAT);
    unsigned.raw(proposal.space.as_bytes());
    unsigned.raw(&proposal.charter);
    unsigned.raw(proposal.author.as_bytes());
    unsigned.i64(proposal.created_at_ms);
    unsigned.u8(kind);
    unsigned.bytes_u32(entry);
    let signature = if proposal.entry.device_signed() {
        device_key().sign(DEVICE_PROPOSAL_DOMAIN, unsigned.as_bytes())
    } else {
        admin_key().sign(PROPOSAL_DOMAIN, unsigned.as_bytes())
    };
    let mut writer = Writer::default();
    writer.u32(record.epoch);
    writer.u64(record.revision);
    writer.raw(&record.previous_entry_hash);
    writer.bytes_u8(record.anchor_device_id.as_bytes());
    writer.raw(unsigned.as_bytes());
    writer.raw(&signature);
    writer.bytes_u32(sequencing);
    writer.into_bytes()
}

/// The key that sealed each golden operation vector.
fn operation_vectors() -> Vec<(&'static str, Vec<u8>, WriterKeyPair)> {
    let mut vectors: Vec<_> = golden_chain()
        .into_iter()
        .chain([golden_cause(), golden_group()])
        .map(|(_, bytes)| ("operation", bytes, writer_key()))
        .collect();
    for (name, _, bytes, public_key) in golden_authorization_log() {
        let key = if public_key == writer_key().public_key() {
            writer_key()
        } else {
            other_writer_key()
        };
        vectors.push((name, bytes, key));
    }
    vectors
}

/// Decodes an operation the way a replica does before verifying it, and returns the canonical
/// sealed encoding of what it accepted. The signature is not checked here, so a mutated
/// signature is put back to compare the rest.
fn operation_reencode(bytes: &[u8], key: &WriterKeyPair) -> Option<Vec<u8>> {
    let envelope = Envelope::decode(bytes).ok()?;
    let _ = envelope.header_fields();
    let _ = envelope.proof_bytes();
    let _ = envelope.genesis();
    let operation = envelope.operation().ok()?;
    if let Ok(header) = envelope.header_fields() {
        assert_eq!(
            header, operation.header,
            "header fields disagree with the operation"
        );
    }
    if operation.writer != WriterId::for_public_key(&key.public_key()) {
        // Only the writer's key reseals; a different writer field is refused by verification.
        return None;
    }
    let mut sealed = operation.seal(key).ok()?.into_bytes();
    let signature_start = sealed.len().checked_sub(64)?;
    if bytes.len() == sealed.len() {
        sealed[signature_start..].copy_from_slice(&bytes[signature_start..]);
        if same_layout_versions(sealed[VERSION_OFFSET], bytes[VERSION_OFFSET]) {
            sealed[VERSION_OFFSET] = bytes[VERSION_OFFSET];
        }
    }
    Some(sealed)
}

/// Offset of the format version byte, after the operation magic.
const VERSION_OFFSET: usize = OPERATION_MAGIC.len();

/// Whether an operation that seals at `sealed` may also be read at `received` with the same
/// meaning: a writer may sign a later version below the header flags format, whose layout is
/// unchanged for a value the earlier version expresses, and the signed version byte binds it.
///
/// The header flags format is a second encoding too: an operation without flags may be signed
/// at that version with a zero flags byte. Its header is one byte longer, so a mutation that
/// only rewrites bytes in place never reaches it, and the oracle need not accept it. It is safe
/// for the same reason, because the writer signs both the version byte and the flags byte.
fn same_layout_versions(sealed: u8, received: u8) -> bool {
    sealed <= received && received < GROUP_FORMAT_VERSION
}

#[test]
fn writer_certificates_refuse_truncation_trailing_bytes_and_mutation() {
    let reencode = |bytes: &[u8]| SignedCertificate::decode(bytes).ok().map(|c| c.encode());
    for (index, predecessor) in [None, Some(other_writer_id())].into_iter().enumerate() {
        let bytes = certificate_for(&writer_key().public_key(), predecessor).encode();
        assert_malformed_refused(
            "writer certificate",
            &bytes,
            0x3a1f_0001 + index as u64,
            &reencode,
        );
    }
}

#[test]
fn device_certificates_refuse_truncation_trailing_bytes_and_mutation() {
    let reencode = |bytes: &[u8]| {
        SignedDeviceCertificate::decode(bytes)
            .ok()
            .map(|c| c.encode())
    };
    let bytes = golden_device_certificate().encode();
    assert_malformed_refused("device certificate", &bytes, 0x3a1f_0002, &reencode);
}

#[test]
fn charters_refuse_truncation_trailing_bytes_and_mutation() {
    let reencode = |bytes: &[u8]| SignedCharter::decode(bytes).ok().map(|c| c.encode());
    for (index, charter) in [golden_charter(), golden_shared_charter()]
        .into_iter()
        .enumerate()
    {
        assert_malformed_refused(
            "charter",
            &charter.encode(),
            0x3a1f_0003 + index as u64,
            &reencode,
        );
    }
}

#[test]
fn proposals_of_every_kind_refuse_truncation_trailing_bytes_and_mutation() {
    let reencode = |bytes: &[u8]| SignedProposal::decode(bytes).ok().map(|p| p.encode());
    for (index, (name, proposal)) in proposal_vectors().into_iter().enumerate() {
        assert_malformed_refused(
            name,
            &proposal.encode(),
            0x3a1f_0100 + index as u64,
            &reencode,
        );
    }
}

#[test]
fn records_of_every_kind_refuse_truncation_trailing_bytes_and_mutation() {
    for (index, (name, record)) in record_vectors().into_iter().enumerate() {
        assert_malformed_refused(
            name,
            &record.encode(),
            0x3a1f_0200 + index as u64,
            &record_reencode,
        );
    }
}

#[test]
fn hostile_entries_signed_again_are_refused_or_canonical() {
    for (index, (name, record)) in record_vectors().into_iter().enumerate() {
        let kind = record.proposal.proposal.entry.kind();
        let (entry, sequencing) = record_parts(&record);
        let build = |entry: &[u8]| resigned_record(&record, kind, entry, &sequencing);
        assert_eq!(build(&entry), record.encode(), "{name}: rebuilt record");
        let empty_entry_valid = matches!(
            record.proposal.proposal.entry,
            Entry::ServerConfig(_) | Entry::SpaceClose
        );
        for length in 0..entry.len() {
            let accepted = record_reencode(&build(&entry[..length]));
            // An empty server configuration clears the server, so only it may end early.
            if !(empty_entry_valid && length == 0) {
                assert_eq!(
                    accepted, None,
                    "{name}: accepted a {length} byte entry prefix"
                );
            }
        }
        let mut trailing = entry.clone();
        trailing.push(0);
        assert_eq!(
            record_reencode(&build(&trailing)),
            None,
            "{name}: entry trailing byte"
        );
        let mut random = XorShift::new(0x3a1f_0300 + index as u64);
        for _ in 0..MUTATIONS / 3 {
            let mutated = if entry.is_empty() {
                vec![random.byte()]
            } else {
                mutate(&entry, &mut random)
            };
            let bytes = build(&mutated);
            if let Some(encoding) = record_reencode(&bytes) {
                assert_eq!(encoding, bytes, "{name}: accepted a non-canonical entry");
            }
        }
    }
}

#[test]
fn hostile_sequencing_bodies_are_refused_or_canonical() {
    for (index, (name, record)) in record_vectors().into_iter().enumerate() {
        let kind = record.proposal.proposal.entry.kind();
        let (entry, sequencing) = record_parts(&record);
        let build = |sequencing: &[u8]| resigned_record(&record, kind, &entry, sequencing);
        assert_eq!(
            build(&sequencing),
            record.encode(),
            "{name}: rebuilt record"
        );
        for length in 0..sequencing.len() {
            assert_eq!(
                record_reencode(&build(&sequencing[..length])),
                None,
                "{name}: accepted a {length} byte sequencing prefix"
            );
        }
        let mut trailing = sequencing.clone();
        trailing.push(0);
        assert_eq!(
            record_reencode(&build(&trailing)),
            None,
            "{name}: sequencing trailing byte"
        );
        let mut random = XorShift::new(0x3a1f_0400 + index as u64);
        for _ in 0..MUTATIONS / 3 {
            let mutated = if sequencing.is_empty() {
                (0..=random.below(40)).map(|_| random.byte()).collect()
            } else {
                mutate(&sequencing, &mut random)
            };
            let bytes = build(&mutated);
            if let Some(encoding) = record_reencode(&bytes) {
                assert_eq!(
                    encoding, bytes,
                    "{name}: accepted a non-canonical sequencing"
                );
            }
        }
    }
}

/// The golden record whose entry matches `wanted`.
fn record_where(wanted: fn(&Entry) -> bool) -> AuthorizationRecord {
    record_vectors()
        .into_iter()
        .map(|(_, record)| record)
        .find(|record| wanted(&record.proposal.proposal.entry))
        .unwrap()
}

fn bounds(result: Result<AuthorizationRecord, AuthorizationError>) -> &'static str {
    match result {
        Err(AuthorizationError::Codec(CodecError::Bounds(field))) => field,
        other => panic!("expected a bounds error, got {other:?}"),
    }
}

/// Decodes a record built with a count at its type's maximum and no elements after it. A
/// bounds error, not a truncation, shows the count was refused before anything was reserved.
fn decode_with_entry(
    wanted: fn(&Entry) -> bool,
    entry: &[u8],
) -> Result<AuthorizationRecord, AuthorizationError> {
    let record = record_where(wanted);
    let (_, sequencing) = record_parts(&record);
    let kind = record.proposal.proposal.entry.kind();
    AuthorizationRecord::decode(&resigned_record(&record, kind, entry, &sequencing))
}

fn decode_with_sequencing(
    wanted: fn(&Entry) -> bool,
    sequencing: &[u8],
) -> Result<AuthorizationRecord, AuthorizationError> {
    let record = record_where(wanted);
    let (entry, _) = record_parts(&record);
    let kind = record.proposal.proposal.entry.kind();
    AuthorizationRecord::decode(&resigned_record(&record, kind, &entry, sequencing))
}

#[test]
fn oversized_entry_counts_are_refused_before_any_element_is_read() {
    let mut late = Vec::new();
    late.extend_from_slice(&4u64.to_be_bytes());
    late.extend_from_slice(&u16::MAX.to_be_bytes());
    assert_eq!(
        bounds(decode_with_entry(
            |entry| matches!(entry, Entry::ResolveLate(_)),
            &late
        )),
        "late resolutions"
    );
    let mut epoch = Vec::new();
    epoch.extend_from_slice(&2u32.to_be_bytes());
    epoch.push(0);
    epoch.extend_from_slice(&u16::MAX.to_be_bytes());
    assert_eq!(
        bounds(decode_with_entry(
            |entry| matches!(entry, Entry::KeyEpoch(_)),
            &epoch
        )),
        "key envelopes"
    );
    let server = record_where(
        |entry| matches!(entry, Entry::ServerConfig(config) if config.server.is_some()),
    );
    let (server_entry, _) = record_parts(&server);
    let endpoints = [server_entry[0], u8::MAX];
    assert_eq!(
        bounds(decode_with_entry(
            |entry| matches!(entry, Entry::ServerConfig(config) if config.server.is_some()),
            &endpoints
        )),
        "server endpoints"
    );
}

#[test]
fn oversized_sequencing_counts_are_refused_before_any_cutoff_is_read() {
    let count = u16::MAX.to_be_bytes();
    assert_eq!(
        bounds(decode_with_sequencing(
            |entry| matches!(entry, Entry::Remove(_)),
            &count
        )),
        "removal cutoffs"
    );
    assert_eq!(
        bounds(decode_with_sequencing(
            |entry| matches!(entry, Entry::ChildSpace(_)),
            &count
        )),
        "bind cutoffs"
    );
    let person_removal = [1 << 1, u8::MAX, u8::MAX];
    assert_eq!(
        bounds(decode_with_sequencing(
            |entry| matches!(entry, Entry::PersonRemove(_)),
            &person_removal
        )),
        "person removal cutoffs"
    );
    let narrowing = [1 << 2, u8::MAX, u8::MAX];
    assert_eq!(
        bounds(decode_with_sequencing(
            |entry| matches!(entry, Entry::PersonAccess(_)),
            &narrowing
        )),
        "narrowing cutoffs"
    );
}

#[test]
fn operations_refuse_truncation_trailing_bytes_and_stay_canonical_under_mutation() {
    for (index, (name, bytes, key)) in operation_vectors().into_iter().enumerate() {
        let reencode = |bytes: &[u8]| operation_reencode(bytes, &key);
        assert_malformed_refused(name, &bytes, 0x3a1f_0500 + index as u64, &reencode);
    }
}

#[test]
fn version_vectors_refuse_truncation_trailing_bytes_and_mutation() {
    let vector: VersionVector = [(writer_id(), 12), (other_writer_id(), 1)]
        .into_iter()
        .collect();
    let reencode = |bytes: &[u8]| VersionVector::decode(bytes).ok().map(|v| v.encode());
    assert_malformed_refused("version vector", &vector.encode(), 0x3a1f_0600, &reencode);
}

#[test]
fn mutated_tls_proofs_never_verify() {
    let device = golden_person_device();
    let verifies = |certificate: &[u8], signature: &[u8]| {
        verify_tls_proof(&device.certificate, certificate, signature).is_ok()
    };
    assert!(verifies(&device.tls_certificate, &device.tls_signature));
    let mut random = XorShift::new(0x3a1f_0700);
    for round in 0..MUTATIONS {
        if round % 2 == 0 {
            let certificate = mutate(&device.tls_certificate, &mut random);
            if certificate != device.tls_certificate {
                assert!(!verifies(&certificate, &device.tls_signature));
            }
        } else {
            let signature = mutate(&device.tls_signature, &mut random);
            if signature != device.tls_signature {
                assert!(!verifies(&device.tls_certificate, &signature));
            }
        }
    }
    for length in 0..device.tls_certificate.len() {
        assert!(!verifies(
            &device.tls_certificate[..length],
            &device.tls_signature
        ));
    }
}
