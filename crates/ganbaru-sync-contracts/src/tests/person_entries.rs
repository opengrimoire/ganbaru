use super::fixtures::{
    GOLDEN_CREATED_AT_MS, GOLDEN_DEVICE_ID, GUEST_DEVICE_ID, admin_key, device_key, golden_charter,
    golden_device_certificate, golden_person_device, golden_person_entries,
    guest_device_certificate, guest_person, person, proposal, space, tls_identity,
    writer_id_for_index,
};
use super::golden::assert_vector;
use crate::authorization::PROPOSAL_VERSION;
use crate::bounds::{
    MAX_DEVICE_CERTIFICATE_BYTES, MAX_DEVICE_ID_BYTES, MAX_REMOVAL_CUTOFFS, MAX_WRITERS_PER_SPACE,
};
use crate::codec::{CodecError, Writer};
use crate::ids::hex;
use crate::ids::{Seq, WriterId};
use crate::signing::{DEVICE_PROPOSAL_DOMAIN, TLS_PROOF_DOMAIN, domain_message};
use crate::{
    AccessLevel, AdminPublicKey, AuthorizationError, AuthorizationRecord, Capabilities,
    DeviceCertificateError, Entry, PersonAccess, PersonAdmit, PersonDevice, PersonDeviceRemove,
    PersonRemoval, PersonRemove, Proposal, Sequencing, SignedDeviceCertificate, SignedProposal,
    TlsProofError, sign_device_certificate, sign_device_proposal, sign_proposal,
};
use ganbaru_contacts::PersonPublicKey;

/// Offset of the device kind byte of the golden certificate: version, person key, device id,
/// device key, TLS fingerprint, and encryption key come first.
const KIND_OFFSET: usize = 1 + 32 + 1 + GUEST_DEVICE_ID.len() + 32 + 32 + 32;
/// The identity point, a small-order Ed25519 key that verifies forged signatures.
const SMALL_ORDER_KEY: [u8; 32] = {
    let mut bytes = [0u8; 32];
    bytes[0] = 1;
    bytes
};

fn device_author() -> AdminPublicKey {
    AdminPublicKey::from_bytes(*device_key().public_key().as_bytes())
}

fn unsigned_proposal(entry: Entry, author: AdminPublicKey) -> Proposal {
    Proposal {
        space: space(),
        charter: golden_charter().hash(),
        author,
        created_at_ms: GOLDEN_CREATED_AT_MS,
        entry,
    }
}

fn sign_error(entry: Entry) -> AuthorizationError {
    sign_device_proposal(&unsigned_proposal(entry, device_author()), &device_key()).unwrap_err()
}

/// A device-signed proposal whose entry bytes are `entry`, so malformed entries reach the decoder.
fn device_signed_raw(kind: u8, entry: &[u8]) -> Result<SignedProposal, AuthorizationError> {
    let mut writer = Writer::default();
    writer.u8(PROPOSAL_VERSION);
    writer.raw(space().as_bytes());
    writer.raw(&golden_charter().hash());
    writer.raw(device_author().as_bytes());
    writer.i64(GOLDEN_CREATED_AT_MS);
    writer.u8(kind);
    writer.bytes_u32(entry);
    let signature = device_key().sign(DEVICE_PROPOSAL_DOMAIN, writer.as_bytes());
    writer.raw(&signature);
    SignedProposal::decode(writer.as_bytes())
}

/// Offset of the entry bytes in a proposal: version, space id, charter hash, author, creation
/// time, kind, and entry length come first.
const ENTRY_OFFSET: usize = 1 + 16 + 32 + 32 + 8 + 1 + 4;

/// The kind and wire bytes of a valid entry.
fn encoded(entry: Entry) -> (u8, Vec<u8>) {
    let kind = entry.kind();
    let bytes = proposal(entry, 0).encode();
    (kind, bytes[ENTRY_OFFSET..bytes.len() - 64].to_vec())
}

fn entry_bytes(name: &str) -> (u8, Vec<u8>) {
    let (_, entry, _) = golden_person_entries()
        .into_iter()
        .find(|(entry_name, _, _)| *entry_name == name)
        .unwrap();
    encoded(entry)
}

#[test]
fn presets_nest_and_map_back_from_their_bits() {
    let mut previous = Capabilities::NONE;
    for level in AccessLevel::ALL {
        let capabilities = level.capabilities();
        assert!(previous.within(capabilities), "{level:?}");
        assert!(!capabilities.has_unknown(), "{level:?}");
        previous = capabilities;
    }
    assert_eq!(AccessLevel::CanView.capabilities(), Capabilities::NONE);
    assert_eq!(
        AccessLevel::CanComment.capabilities(),
        Capabilities::COMMENT
    );
    assert_eq!(
        AccessLevel::FullAccess.capabilities(),
        AccessLevel::Owner.capabilities()
    );
    assert_eq!(AccessLevel::Owner.capabilities(), Capabilities::ALL);
    for level in AccessLevel::ALL {
        let expected = match level {
            AccessLevel::Owner => AccessLevel::FullAccess,
            other => other,
        };
        assert_eq!(AccessLevel::preset(level.capabilities()), Some(expected));
    }
    let custom = AccessLevel::CanComment
        .capabilities()
        .union(Capabilities::INVITE);
    assert_eq!(AccessLevel::preset(custom), None);
}

#[test]
fn unknown_capability_bits_are_kept_and_grant_nothing() {
    let future = Capabilities::from_bits(1 << 20);
    let held = Capabilities::EDIT_NOTES.union(future);
    assert_eq!(held.bits(), Capabilities::EDIT_NOTES.bits() | 1 << 20);
    assert!(held.has_unknown());
    assert_eq!(held.known(), Capabilities::EDIT_NOTES);
    assert!(held.grants(Capabilities::EDIT_NOTES));
    assert!(!held.grants(future));
    assert!(!Capabilities::from_bits(u32::MAX).grants(future));
    assert!(Capabilities::from_bits(u32::MAX).grants(Capabilities::ALL));
    assert!(!held.grants(Capabilities::EDIT_TASKS));
    assert_eq!(
        AccessLevel::preset(AccessLevel::CanEdit.capabilities().union(future)),
        Some(AccessLevel::CanEdit)
    );
    assert_eq!(held.without(Capabilities::EDIT_NOTES), future);
    assert!(Capabilities::EDIT_NOTES.within(held));
    assert!(held.within(held));
    assert!(!held.within(Capabilities::ALL));
    assert!(!future.within(Capabilities::NONE));

    let entry = Entry::PersonAccess(PersonAccess {
        person_key: guest_person().public_key(),
        capabilities: Capabilities::from_bits(u32::MAX),
        expires_at_ms: None,
    });
    let signed = proposal(entry.clone(), 0);
    let decoded = SignedProposal::decode(&signed.encode()).unwrap();
    assert_eq!(decoded.proposal.entry, entry);
    assert_eq!(decoded.encode(), signed.encode());
}

#[test]
fn device_certificates_encode_to_frozen_bytes_and_round_trip() {
    let certificate = golden_device_certificate();
    let bytes = certificate.encode();
    assert_vector("device-certificate", &hex(&bytes));
    let decoded = SignedDeviceCertificate::decode(&bytes).unwrap();
    assert_eq!(decoded, certificate);
    assert_eq!(decoded.encode(), bytes);
}

#[test]
fn only_the_named_person_signs_a_device_certificate() {
    assert_eq!(
        sign_device_certificate(&guest_device_certificate(), &person()),
        Err(DeviceCertificateError::WrongPerson)
    );
    let mut claimed = golden_device_certificate();
    claimed.certificate.person_key = person().public_key();
    assert_eq!(
        SignedDeviceCertificate::decode(&claimed.encode()),
        Err(DeviceCertificateError::Signature)
    );
    let mut forged = golden_device_certificate();
    forged.signature[0] ^= 1;
    assert_eq!(
        SignedDeviceCertificate::decode(&forged.encode()),
        Err(DeviceCertificateError::Signature)
    );
}

#[test]
fn malformed_device_certificates_are_refused() {
    let bytes = golden_device_certificate().encode();
    for length in 0..bytes.len() {
        assert!(
            SignedDeviceCertificate::decode(&bytes[..length]).is_err(),
            "truncated at {length}"
        );
    }

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(
        SignedDeviceCertificate::decode(&trailing),
        Err(DeviceCertificateError::Codec(CodecError::Trailing))
    );

    let mut version = bytes.clone();
    version[0] = 2;
    assert_eq!(
        SignedDeviceCertificate::decode(&version),
        Err(DeviceCertificateError::Version)
    );

    let mut kind = bytes.clone();
    kind[KIND_OFFSET] = 0xff;
    assert_eq!(
        SignedDeviceCertificate::decode(&kind),
        Err(DeviceCertificateError::Codec(CodecError::Malformed(
            "device kind"
        )))
    );

    assert_eq!(
        SignedDeviceCertificate::decode(&vec![1; MAX_DEVICE_CERTIFICATE_BYTES + 1]),
        Err(DeviceCertificateError::Codec(CodecError::Bounds(
            "device certificate"
        )))
    );

    let mut bad_id = guest_device_certificate();
    bad_id.device_id = String::new();
    assert_eq!(
        sign_device_certificate(&bad_id, &guest_person()),
        Err(DeviceCertificateError::DeviceId)
    );
    bad_id.device_id = "d".repeat(MAX_DEVICE_ID_BYTES + 1);
    assert!(sign_device_certificate(&bad_id, &guest_person()).is_err());
}

#[test]
fn the_device_certificate_bound_fits_the_largest_certificate() {
    let mut largest = guest_device_certificate();
    largest.device_id = "d".repeat(MAX_DEVICE_ID_BYTES);
    let signed = sign_device_certificate(&largest, &guest_person()).unwrap();
    let bytes = signed.encode();
    assert_eq!(bytes.len(), MAX_DEVICE_CERTIFICATE_BYTES);
    assert_eq!(SignedDeviceCertificate::decode(&bytes).unwrap(), signed);
}

#[test]
fn person_entries_encode_to_frozen_bytes_and_round_trip() {
    for (name, entry, sequencing) in golden_person_entries() {
        let record = AuthorizationRecord {
            epoch: 0,
            revision: 5,
            previous_entry_hash: [0x0d; 32],
            anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
            proposal: proposal(entry, 0),
            sequencing,
        };
        let bytes = record.encode();
        assert_vector(name, &hex(&bytes));
        let decoded = AuthorizationRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, record, "{name}");
        assert_eq!(decoded.encode(), bytes, "{name}");
        assert_eq!(decoded.proposal.proposal.entry.binding(), None, "{name}");
    }
}

#[test]
fn person_entries_are_signed_by_the_proposing_device_only() {
    for (name, entry, _) in golden_person_entries() {
        assert!(entry.device_signed(), "{name}");
        let signed = proposal(entry.clone(), 0);
        assert!(signed.proposal.device_author().is_some(), "{name}");
        assert!(signed.proposal.admin_author().is_none(), "{name}");
        let as_admin = unsigned_proposal(entry, admin_key().public_key());
        assert_eq!(
            sign_proposal(&as_admin, &admin_key()),
            Err(AuthorizationError::Signer),
            "{name}"
        );
    }
}

#[test]
fn person_entries_refuse_small_order_keys_and_non_positive_end_dates() {
    let small = PersonPublicKey::from_bytes(SMALL_ORDER_KEY);
    for entry in [
        Entry::PersonAdmit(PersonAdmit {
            person_key: small,
            capabilities: Capabilities::COMMENT,
            expires_at_ms: None,
        }),
        Entry::PersonAccess(PersonAccess {
            person_key: small,
            capabilities: Capabilities::COMMENT,
            expires_at_ms: None,
        }),
        Entry::PersonRemove(PersonRemove { person_key: small }),
        Entry::PersonDeviceRemove(PersonDeviceRemove {
            person_key: small,
            device_id: GUEST_DEVICE_ID.to_string(),
        }),
    ] {
        assert_eq!(sign_error(entry), AuthorizationError::PersonKey);
    }
    for name in [
        "authorization-person-admit",
        "authorization-person-access",
        "authorization-person-remove",
        "authorization-person-device-remove",
    ] {
        let (kind, mut bytes) = entry_bytes(name);
        bytes[..32].copy_from_slice(&SMALL_ORDER_KEY);
        assert_eq!(
            device_signed_raw(kind, &bytes),
            Err(AuthorizationError::PersonKey),
            "{name}"
        );
    }

    let (kind, admit) = entry_bytes("authorization-person-admit");
    let end = 32 + 4 + 1;
    for expires_at_ms in [0, -1, i64::MIN] {
        let entry = Entry::PersonAdmit(PersonAdmit {
            person_key: guest_person().public_key(),
            capabilities: Capabilities::COMMENT,
            expires_at_ms: Some(expires_at_ms),
        });
        assert_eq!(sign_error(entry), AuthorizationError::EndDate);
        let mut bytes = admit.clone();
        bytes[end..end + 8].copy_from_slice(&expires_at_ms.to_be_bytes());
        assert_eq!(
            device_signed_raw(kind, &bytes),
            Err(AuthorizationError::EndDate)
        );
    }

    let invalid_id = Entry::PersonDeviceRemove(PersonDeviceRemove {
        person_key: guest_person().public_key(),
        device_id: String::new(),
    });
    assert!(matches!(
        sign_error(invalid_id),
        AuthorizationError::Codec(_) | AuthorizationError::DeviceId
    ));
}

#[test]
fn malformed_person_entries_are_refused() {
    let (kind, mut admit) = entry_bytes("authorization-person-admit");
    let end_flag = 32 + 4;
    admit[end_flag] = 2;
    assert_eq!(
        device_signed_raw(kind, &admit),
        Err(AuthorizationError::Codec(CodecError::Malformed("end date")))
    );

    for name in [
        "authorization-person-admit",
        "authorization-person-access",
        "authorization-person-remove",
        "authorization-person-device",
        "authorization-person-device-remove",
        "authorization-space-parent",
        "authorization-space-close",
        "authorization-space-membership",
    ] {
        let (kind, bytes) = entry_bytes(name);
        assert!(device_signed_raw(kind, &bytes).is_ok(), "{name}");
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            device_signed_raw(kind, &trailing),
            Err(AuthorizationError::Codec(CodecError::Trailing)),
            "{name}"
        );
        for length in 0..bytes.len() {
            assert!(
                device_signed_raw(kind, &bytes[..length]).is_err(),
                "{name} truncated at {length}"
            );
        }
    }

    let (kind, mut parent) = entry_bytes("authorization-space-parent");
    parent[16] = 0xff;
    assert_eq!(
        device_signed_raw(kind, &parent),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "space membership"
        )))
    );
    let (kind, _) = entry_bytes("authorization-space-membership");
    assert_eq!(
        device_signed_raw(kind, &[2]),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "space membership"
        )))
    );

    let (kind, device) = entry_bytes("authorization-person-device");
    let mut certificate_signature = device.clone();
    certificate_signature[golden_device_certificate().encode().len() - 1] ^= 1;
    assert_eq!(
        device_signed_raw(kind, &certificate_signature),
        Err(AuthorizationError::DeviceCertificate(
            DeviceCertificateError::Signature
        ))
    );
    let mut tls_signature = device.clone();
    let last = tls_signature.len() - 1;
    tls_signature[last] ^= 1;
    assert_eq!(
        device_signed_raw(kind, &tls_signature),
        Err(AuthorizationError::TlsProof(TlsProofError::Signature))
    );

    let mut forged = golden_person_device();
    forged.certificate.signature[0] ^= 1;
    assert_eq!(
        sign_error(Entry::PersonDevice(forged)),
        AuthorizationError::DeviceCertificate(DeviceCertificateError::Signature)
    );
}

/// A certificate for the golden guest's desktop key and id that names `tls_fingerprint`.
fn certificate_naming(tls_fingerprint: [u8; 32]) -> SignedDeviceCertificate {
    let mut certificate = guest_device_certificate();
    certificate.tls_fingerprint = tls_fingerprint;
    sign_device_certificate(&certificate, &guest_person()).unwrap()
}

#[test]
fn a_person_device_entry_proves_the_tls_identity_its_certificate_names() {
    let (tls_certificate, tls_key) = tls_identity();
    let certificate = certificate_naming(crate::tls_fingerprint(&tls_certificate));
    let device =
        PersonDevice::prove(certificate.clone(), tls_certificate.clone(), &tls_key).unwrap();
    assert_eq!(device.verify(), Ok(()));
    let (kind, bytes) = encoded(Entry::PersonDevice(device.clone()));
    assert_eq!(
        device_signed_raw(kind, &bytes).unwrap().proposal.entry,
        Entry::PersonDevice(device)
    );

    // The key of another TLS identity cannot prove this one.
    let (_, other_key) = tls_identity();
    assert_eq!(
        PersonDevice::prove(certificate.clone(), tls_certificate.clone(), &other_key),
        Err(AuthorizationError::TlsProof(TlsProofError::PrivateKey))
    );
    // A certificate whose fingerprint names another TLS certificate is refused.
    let (other_certificate, _) = tls_identity();
    assert_eq!(
        PersonDevice::prove(certificate.clone(), other_certificate, &tls_key),
        Err(AuthorizationError::TlsProof(TlsProofError::Fingerprint))
    );
    // Only ECDSA P-256 TLS identities are read.
    let ed25519 = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519).unwrap();
    let ed25519_certificate = rcgen::CertificateParams::new(vec!["device".to_string()])
        .unwrap()
        .self_signed(&ed25519)
        .unwrap()
        .der()
        .to_vec();
    assert_eq!(
        PersonDevice::prove(
            certificate_naming(crate::tls_fingerprint(&ed25519_certificate)),
            ed25519_certificate,
            &ed25519.serialize_der(),
        ),
        Err(AuthorizationError::TlsProof(TlsProofError::KeyType))
    );
    // Bytes that are not a certificate are refused.
    let garbage = vec![0x30, 0x82, 0xff];
    assert_eq!(
        PersonDevice::prove(
            certificate_naming(crate::tls_fingerprint(&garbage)),
            garbage,
            &tls_key
        ),
        Err(AuthorizationError::TlsProof(TlsProofError::Certificate))
    );
}

#[test]
fn a_member_cannot_squat_another_device_tls_identity() {
    // The victim's entry is public to every member of a space it joined.
    let victim = golden_person_device();
    assert_eq!(victim.verify(), Ok(()));

    // Naming the victim's fingerprint with the squatter's own TLS certificate does not match.
    let (squatter_certificate, squatter_key) = tls_identity();
    let claimed = certificate_naming(victim.certificate.certificate.tls_fingerprint);
    assert_eq!(
        PersonDevice::prove(claimed.clone(), squatter_certificate, &squatter_key),
        Err(AuthorizationError::TlsProof(TlsProofError::Fingerprint))
    );

    // Replaying the victim's certificate and proof under another device certificate fails,
    // because the proof covers the whole signed device certificate.
    let mut other = guest_device_certificate();
    other.device_id = "device-squat.desktop".to_string();
    let replayed = PersonDevice {
        certificate: sign_device_certificate(&other, &guest_person()).unwrap(),
        tls_certificate: victim.tls_certificate.clone(),
        tls_signature: victim.tls_signature.clone(),
    };
    assert_eq!(
        replayed.verify(),
        Err(AuthorizationError::TlsProof(TlsProofError::Signature))
    );
    assert_eq!(
        sign_error(Entry::PersonDevice(replayed)),
        AuthorizationError::TlsProof(TlsProofError::Signature)
    );

    // A squatter's own key signing the proof message over the victim's certificate does not
    // verify either.
    let random = ring::rand::SystemRandom::new();
    let key = ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &squatter_key,
        &random,
    )
    .unwrap();
    let message = domain_message(TLS_PROOF_DOMAIN, &claimed.encode());
    let forged = PersonDevice {
        certificate: claimed,
        tls_certificate: victim.tls_certificate.clone(),
        tls_signature: key.sign(&random, &message).unwrap().as_ref().to_vec(),
    };
    assert_eq!(
        forged.verify(),
        Err(AuthorizationError::TlsProof(TlsProofError::Signature))
    );
}

fn sequenced(entry: Entry, sequencing: Sequencing) -> AuthorizationRecord {
    AuthorizationRecord {
        epoch: 0,
        revision: 5,
        previous_entry_hash: [0x0d; 32],
        anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
        proposal: proposal(entry, 0),
        sequencing,
    }
}

/// The wire form of person sequencing, written out independently of the codec: a flags byte,
/// then for a removal the cutoff count, each writer and sequence, and the discovery key, and for
/// a narrowing the cutoff count, each writer and sequence.
fn person_sequencing_bytes(sequencing: &Sequencing) -> Vec<u8> {
    let Sequencing::Person {
        inherited,
        removal,
        narrowing,
    } = sequencing
    else {
        panic!("person sequencing");
    };
    let mut writer = Writer::default();
    writer.u8(u8::from(*inherited)
        | if removal.is_some() { 2 } else { 0 }
        | if narrowing.is_some() { 4 } else { 0 });
    let write_cutoffs = |writer: &mut Writer, cutoffs: &[(WriterId, Seq)]| {
        writer.u16(cutoffs.len() as u16);
        for (writer_id, seq) in cutoffs {
            writer.raw(writer_id.as_bytes());
            writer.u64(*seq);
        }
    };
    if let Some(removal) = removal {
        write_cutoffs(&mut writer, &removal.cutoffs);
        writer.raw(&removal.discovery_key);
    }
    if let Some(cutoffs) = narrowing {
        write_cutoffs(&mut writer, cutoffs);
    }
    writer.into_bytes()
}

fn narrowing(cutoffs: usize) -> Sequencing {
    Sequencing::Person {
        inherited: false,
        removal: None,
        narrowing: Some(
            (1..=cutoffs)
                .map(|index| (writer_id_for_index(index as u16), 1))
                .collect(),
        ),
    }
}

/// Replaces the sequencing bytes of an encoded record, its last field, with `sequencing`.
fn with_sequencing_bytes(record: &AuthorizationRecord, sequencing: &[u8]) -> Vec<u8> {
    let encoded = record.encode();
    let old = person_sequencing_bytes(&record.sequencing).len();
    let mut writer = Writer::default();
    writer.raw(&encoded[..encoded.len() - old - 4]);
    writer.bytes_u32(sequencing);
    writer.into_bytes()
}

fn person_removal(cutoffs: usize) -> Sequencing {
    Sequencing::Person {
        inherited: false,
        removal: Some(PersonRemoval {
            cutoffs: (1..=cutoffs)
                .map(|index| (writer_id_for_index(index as u16), 1))
                .collect(),
            discovery_key: [0xd3; 32],
        }),
        narrowing: None,
    }
}

fn golden(name: &str) -> AuthorizationRecord {
    let (_, entry, sequencing) = golden_person_entries()
        .into_iter()
        .find(|(golden, ..)| *golden == name)
        .expect("golden person entry");
    sequenced(entry, sequencing)
}

#[test]
fn person_entries_take_their_own_sequencing_shape_only() {
    for (name, entry, sequencing) in golden_person_entries() {
        let record = sequenced(entry.clone(), sequencing);
        assert_eq!(
            AuthorizationRecord::decode(&record.encode()).as_ref(),
            Ok(&record),
            "{name}"
        );
        let foreign = sequenced(
            entry,
            Sequencing::Removal {
                cutoffs: Vec::new(),
                discovery_key: [0xd3; 32],
            },
        );
        assert!(
            AuthorizationRecord::decode(&foreign.encode()).is_err(),
            "{name}"
        );
    }

    let guest = guest_person().public_key();
    let admit = Entry::PersonAdmit(PersonAdmit {
        person_key: guest,
        capabilities: Capabilities::COMMENT,
        expires_at_ms: None,
    });
    let device_remove = Entry::PersonDeviceRemove(PersonDeviceRemove {
        person_key: guest,
        device_id: GUEST_DEVICE_ID.to_string(),
    });
    let device = Entry::PersonDevice(golden_person_device());
    let refused = [
        ("admit with a removal", admit.clone(), person_removal(1)),
        (
            "device removal without cutoffs",
            device_remove.clone(),
            Sequencing::Person {
                inherited: false,
                removal: None,
                narrowing: None,
            },
        ),
        (
            "device removal over the device bound",
            device_remove,
            person_removal(MAX_REMOVAL_CUTOFFS + 1),
        ),
        (
            "person sequencing on a device",
            device,
            Sequencing::Person {
                inherited: false,
                removal: None,
                narrowing: None,
            },
        ),
        ("admit with empty sequencing", admit, Sequencing::Empty),
    ];
    for (name, entry, sequencing) in refused {
        let record = sequenced(entry, sequencing);
        assert!(record.validate().is_err(), "{name}");
        assert!(
            AuthorizationRecord::decode(&record.encode()).is_err(),
            "{name}"
        );
    }

    let remove = sequenced(
        Entry::PersonRemove(PersonRemove { person_key: guest }),
        person_removal(MAX_REMOVAL_CUTOFFS + 1),
    );
    assert_eq!(
        AuthorizationRecord::decode(&remove.encode()).as_ref(),
        Ok(&remove),
        "a person removal lists every writer of the space"
    );
}

#[test]
fn person_sequencing_refuses_unknown_flags_and_trailing_bytes() {
    let admit = golden("authorization-person-admit");
    assert_eq!(person_sequencing_bytes(&admit.sequencing), [0]);
    for flags in [1 << 3, 1 << 7, 2 | 4] {
        assert!(
            AuthorizationRecord::decode(&with_sequencing_bytes(&admit, &[flags])).is_err(),
            "{flags:#x}"
        );
    }
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&admit, &[])).is_err());
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&admit, &[0, 0])).is_err());
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing_bytes(&admit, &[0])).as_ref(),
        Ok(&admit)
    );

    let remove = golden("authorization-person-remove");
    let bytes = person_sequencing_bytes(&remove.sequencing);
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing_bytes(&remove, &bytes)).as_ref(),
        Ok(&remove),
        "the independent wire form matches the codec"
    );
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&remove, &trailing)).is_err());
    let mut truncated = bytes;
    truncated.pop();
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&remove, &truncated)).is_err());
}

#[test]
fn a_narrowing_round_trips_on_grant_entries_and_refuses_bad_cutoffs() {
    let narrowed = golden("authorization-person-narrowing");
    let bytes = person_sequencing_bytes(&narrowed.sequencing);
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing_bytes(&narrowed, &bytes)).as_ref(),
        Ok(&narrowed),
        "the independent wire form matches the codec"
    );
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&narrowed, &trailing)).is_err());
    let mut truncated = bytes;
    truncated.pop();
    assert!(AuthorizationRecord::decode(&with_sequencing_bytes(&narrowed, &truncated)).is_err());
    let mut over = Writer::default();
    over.u8(4);
    over.u16((MAX_WRITERS_PER_SPACE + 1) as u16);
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing_bytes(&narrowed, over.as_bytes())),
        Err(AuthorizationError::Codec(CodecError::Bounds(
            "narrowing cutoffs"
        ))),
        "the count is refused before any cutoff is read"
    );

    let guest = guest_person().public_key();
    let access = Entry::PersonAccess(PersonAccess {
        person_key: guest,
        capabilities: Capabilities::COMMENT,
        expires_at_ms: None,
    });
    let remove = Entry::PersonRemove(PersonRemove { person_key: guest });
    let admit = Entry::PersonAdmit(PersonAdmit {
        person_key: guest,
        capabilities: Capabilities::COMMENT,
        expires_at_ms: None,
    });
    for entry in [access.clone(), remove.clone(), admit] {
        let record = sequenced(entry, narrowing(MAX_WRITERS_PER_SPACE));
        assert_eq!(
            AuthorizationRecord::decode(&record.encode()).as_ref(),
            Ok(&record)
        );
    }
    let device_remove = Entry::PersonDeviceRemove(PersonDeviceRemove {
        person_key: guest,
        device_id: GUEST_DEVICE_ID.to_string(),
    });
    let Sequencing::Person {
        removal: Some(removal),
        ..
    } = person_removal(1)
    else {
        panic!("person removal");
    };
    let zero = Sequencing::Person {
        inherited: false,
        removal: None,
        narrowing: Some(vec![(writer_id_for_index(1), 0)]),
    };
    let descending = Sequencing::Person {
        inherited: false,
        removal: None,
        narrowing: Some(vec![
            (writer_id_for_index(2), 1),
            (writer_id_for_index(1), 1),
        ]),
    };
    let both = Sequencing::Person {
        inherited: false,
        removal: Some(removal),
        narrowing: Some(vec![(writer_id_for_index(1), 1)]),
    };
    let refused = [
        ("a zero cutoff", access.clone(), zero),
        ("descending cutoffs", access.clone(), descending),
        (
            "over the space bound",
            access,
            narrowing(MAX_WRITERS_PER_SPACE + 1),
        ),
        ("a removal and a narrowing", remove, both),
        ("a device removal narrowing", device_remove, narrowing(1)),
    ];
    for (name, entry, sequencing) in refused {
        let record = sequenced(entry, sequencing);
        assert!(record.validate().is_err(), "{name}");
        assert!(
            AuthorizationRecord::decode(&record.encode()).is_err(),
            "{name}"
        );
    }
}

#[test]
fn sequencing_reports_removals_and_inheritance() {
    let removal = person_removal(2);
    let (cutoffs, key) = removal.removal().expect("person removal");
    assert_eq!(cutoffs.len(), 2);
    assert_eq!(key, &[0xd3; 32]);
    assert!(!removal.inherited());
    let mirrored = Sequencing::Person {
        inherited: true,
        removal: None,
        narrowing: None,
    };
    assert!(mirrored.inherited());
    assert!(mirrored.removal().is_none());
    assert!(mirrored.narrowing().is_none());
    assert!(removal.narrowing().is_none());
    assert_eq!(narrowing(3).narrowing().map(<[_]>::len), Some(3));
    assert!(narrowing(3).removal().is_none());
    let device = Sequencing::Removal {
        cutoffs: Vec::new(),
        discovery_key: [0xd6; 32],
    };
    assert_eq!(device.removal().map(|(_, key)| *key), Some([0xd6; 32]));
    assert!(Sequencing::Empty.removal().is_none());
}
