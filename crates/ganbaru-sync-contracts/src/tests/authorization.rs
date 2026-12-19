use super::fixtures::{
    GOLDEN_CREATED_AT_MS, GOLDEN_DEVICE_ID, admin_key, authorization_operation, enroll_entry,
    golden_authorization_log, golden_charter, other_writer_id, proposal, space, writer_id,
    writer_id_for_index, writer_key,
};
use super::golden::assert_vector;
use crate::authorization::{PROPOSAL_VERSION, entry_hash};
use crate::bounds::MAX_WRITERS_PER_SPACE;
use crate::codec::{CodecError, Writer};
use crate::ids::hex;
use crate::op::{FORMAT_VERSION, OPERATION_MAGIC};
use crate::signing::PROPOSAL_DOMAIN;
use crate::{
    AdminKeyPair, AuthorizationError, AuthorizationRecord, ChildAnchor, ChildAnchorClaim,
    ChildSpace, Content, DeviceRole, Enroll, Entry, Envelope, Handover, LateResolution, LateRow,
    OperationError, OperationKind, PayloadError, Proposal, ProposalRejection, Remove, ResolveLate,
    RowKey, ScopeBind, ScopeKind, ScopeRoot, Sequencing, SignedProposal, SpaceId, SpaceMembership,
    TableId, Yield, sign_proposal,
};
use std::collections::BTreeSet;

fn record(entry: Entry, sequencing: Sequencing, revision: u64) -> AuthorizationRecord {
    AuthorizationRecord {
        epoch: 0,
        revision,
        previous_entry_hash: [0x0c; 32],
        anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
        proposal: proposal(entry, 0),
        sequencing,
    }
}

fn remove_record(cutoffs: Vec<(crate::WriterId, u64)>) -> AuthorizationRecord {
    record(
        Entry::Remove(Remove {
            device_id: "device-b.phone".to_string(),
        }),
        Sequencing::Removal {
            cutoffs,
            discovery_key: [0xd3; 32],
        },
        2,
    )
}

fn codec_error(result: Result<impl Sized, OperationError>) -> CodecError {
    match result {
        Err(OperationError::Codec(error))
        | Err(OperationError::Authorization(AuthorizationError::Codec(error))) => error,
        Err(error) => panic!("unexpected error {error}"),
        Ok(_) => panic!("an invalid authorization operation sealed"),
    }
}

#[test]
fn charter_certificate_and_proposal_encode_to_frozen_bytes() {
    let charter = golden_charter();
    assert_vector("charter", &hex(&charter.encode()));
    let certificate =
        super::fixtures::certificate_for(&writer_key().public_key(), Some(other_writer_id()));
    assert_vector("certificate", &hex(&certificate.encode()));
    assert_vector(
        "proposal-enroll",
        &hex(&proposal(enroll_entry(), 1).encode()),
    );
}

#[test]
fn authorization_operations_encode_to_frozen_bytes() {
    for (name, _, bytes, _) in golden_authorization_log() {
        assert_vector(name, &hex(&bytes));
    }
}

#[test]
fn authorization_operations_decode_reencode_and_chain_from_the_charter() {
    let mut previous_entry = golden_charter().hash();
    let mut epoch = 0;
    for (name, operation, bytes, key) in golden_authorization_log() {
        let envelope = Envelope::decode(&bytes).unwrap();
        assert_eq!(envelope.format_version, FORMAT_VERSION, "{name}");
        assert_eq!(envelope.kind, OperationKind::Authorization.as_u8());
        assert!(envelope.verify(&key), "{name}");
        let decoded = envelope.operation().unwrap();
        assert_eq!(decoded, operation, "{name}");
        let Content::Authorization(record) = &decoded.content else {
            panic!("{name} is not an authorization");
        };
        assert_eq!(record.previous_entry_hash, previous_entry, "{name}");
        assert_eq!(
            decoded.header.authorization_revision + 1,
            record.revision,
            "{name}"
        );
        assert!(record.epoch >= epoch);
        assert!(envelope.header.ends_with(&record.hash()), "{name}");
        assert_eq!(envelope.body, record.encode().as_slice());
        assert_eq!(entry_hash(envelope.body), record.hash());
        assert_eq!(
            AuthorizationRecord::decode(envelope.body).unwrap(),
            **record
        );
        previous_entry = record.hash();
        epoch = record.epoch;
        let resealed = if key == writer_key().public_key() {
            decoded.seal(&writer_key()).unwrap()
        } else {
            decoded.seal(&super::fixtures::other_writer_key()).unwrap()
        };
        assert_eq!(resealed.bytes(), bytes.as_slice(), "{name}");
    }
    assert_eq!(epoch, 1);
}

#[test]
fn the_golden_log_covers_every_known_entry_kind() {
    let kinds: BTreeSet<u8> = golden_authorization_log()
        .iter()
        .map(|(_, operation, _, _)| match &operation.content {
            Content::Authorization(record) => record.proposal.proposal.entry.kind(),
            _ => panic!("not an authorization"),
        })
        .collect();
    assert_eq!(kinds, (0..=4).collect());
}

#[test]
fn a_body_that_does_not_hash_to_the_signed_entry_hash_is_body_damage() {
    let log = golden_authorization_log();
    let (_, _, bytes, key) = &log[0];
    let (_, _, other, _) = &log[1];
    let envelope = Envelope::decode(bytes).unwrap();
    let swapped_body = Envelope::decode(other).unwrap().body;
    let mut forged = envelope.signed.to_vec();
    forged.extend_from_slice(&(swapped_body.len() as u32).to_be_bytes());
    forged.extend_from_slice(swapped_body);
    forged.extend_from_slice(envelope.signature);
    let forged = Envelope::decode(&forged).unwrap();
    assert!(forged.verify(key));
    assert_eq!(
        forged.operation(),
        Err(PayloadError::Body(CodecError::Malformed(
            "authorization entry hash"
        )))
    );
}

#[test]
fn authorization_is_newer_than_every_older_reader() {
    let log = golden_authorization_log();
    let envelope = Envelope::decode(&log[0].2).unwrap();
    let mut writer = Writer::default();
    writer.raw(OPERATION_MAGIC);
    writer.u8(FORMAT_VERSION + 1);
    writer.u8(envelope.kind);
    writer.raw(envelope.space.as_bytes());
    writer.raw(envelope.writer.as_bytes());
    writer.u64(envelope.seq);
    writer.raw(&envelope.previous_hash);
    writer.bytes_u32(envelope.header);
    let signature = writer_key().sign_operation(writer.as_bytes());
    writer.bytes_u32(envelope.body);
    writer.raw(&signature);
    let newer = writer.into_bytes();
    let newer = Envelope::decode(&newer).unwrap();
    assert!(newer.verify(&writer_key().public_key()));
    assert_eq!(newer.operation(), Err(PayloadError::NewerFormat));
}

#[test]
fn the_header_revision_is_the_revision_before_the_record() {
    let log = golden_authorization_log();
    let mut operation = log[0].1.clone();
    assert_eq!(operation.header.authorization_revision, 0);
    for revision in [1, 2] {
        operation.header.authorization_revision = revision;
        assert_eq!(
            codec_error(operation.seal(&writer_key())),
            CodecError::Malformed("authorization revision")
        );
    }
    let mut foreign = operation.clone();
    foreign.header.authorization_revision = 0;
    if let Content::Authorization(record) = &mut foreign.content {
        let mut entry = record.proposal.proposal.clone();
        entry.space = crate::SpaceId::personal("another-vault");
        record.proposal = sign_proposal(&entry, &admin_key()).unwrap();
    }
    assert_eq!(
        codec_error(foreign.seal(&writer_key())),
        CodecError::Malformed("authorization space")
    );
}

#[test]
fn revision_zero_belongs_to_the_charter() {
    let mut zero = record(enroll_entry(), Sequencing::Empty, 1);
    zero.revision = 0;
    assert_eq!(
        zero.validate(),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "authorization revision"
        )))
    );
}

#[test]
fn a_handover_continues_the_log_it_names() {
    let continues = [0x0c; 32];
    let handover = |epoch, device: &str, from_revision, from_hash| {
        Entry::Handover(Handover {
            new_anchor_device_id: device.to_string(),
            epoch,
            continues_from_revision: from_revision,
            continues_from_hash: from_hash,
        })
    };
    let sequencing = Sequencing::Handover {
        old_anchor_vector: None,
    };
    let valid = |entry| {
        let mut record = record(entry, sequencing.clone(), 5);
        record.epoch = 1;
        record
    };
    assert!(
        valid(handover(1, GOLDEN_DEVICE_ID, 4, continues))
            .validate()
            .is_ok()
    );
    for entry in [
        handover(2, GOLDEN_DEVICE_ID, 4, continues),
        handover(1, "device-z.desktop", 4, continues),
        handover(1, GOLDEN_DEVICE_ID, 3, continues),
        handover(1, GOLDEN_DEVICE_ID, 4, [0x0d; 32]),
    ] {
        assert_eq!(
            valid(entry).validate(),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "handover continuity"
            )))
        );
    }
    assert!(matches!(
        sign_proposal(
            &Proposal {
                space: space(),
                charter: golden_charter().hash(),
                author: admin_key().public_key(),
                created_at_ms: GOLDEN_CREATED_AT_MS,
                entry: handover(0, GOLDEN_DEVICE_ID, 4, continues),
            },
            &admin_key()
        ),
        Err(AuthorizationError::Codec(_))
    ));
}

#[test]
fn sequencing_matches_the_entry_kind() {
    let mismatched = [
        record(enroll_entry(), remove_record(Vec::new()).sequencing, 1),
        record(
            Entry::Remove(Remove {
                device_id: "device-b.phone".to_string(),
            }),
            Sequencing::Empty,
            1,
        ),
        record(
            enroll_entry(),
            Sequencing::Handover {
                old_anchor_vector: None,
            },
            1,
        ),
        record(enroll_entry(), Sequencing::Opaque(vec![1]), 1),
    ];
    for record in mismatched {
        assert_eq!(
            record.validate(),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "sequencing"
            )))
        );
    }
}

#[test]
fn removal_cutoffs_are_ascending_nonzero_and_bounded() {
    let low = crate::WriterId::from_bytes([1; 16]);
    let high = crate::WriterId::from_bytes([2; 16]);
    assert!(remove_record(vec![(low, 1), (high, 9)]).validate().is_ok());
    assert!(remove_record(Vec::new()).validate().is_ok());
    for cutoffs in [
        vec![(high, 1), (low, 1)],
        vec![(low, 1), (low, 2)],
        vec![(low, 0)],
    ] {
        assert_eq!(
            remove_record(cutoffs).validate(),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "removal cutoffs"
            )))
        );
    }
}

#[test]
fn a_yield_names_one_handover_and_round_trips_with_empty_sequencing() {
    let entry = Entry::Yield(Yield {
        handover_hash: [0x5a; 32],
    });
    assert_eq!(entry.kind(), 5);
    let signed = proposal(entry.clone(), 0);
    let decoded = SignedProposal::decode(&signed.encode()).unwrap();
    assert_eq!(decoded, signed);
    assert_eq!(decoded.encode(), signed.encode());

    let mut give_way = record(entry.clone(), Sequencing::Empty, 1);
    give_way.previous_entry_hash = golden_charter().hash();
    assert!(give_way.validate().is_ok());
    let decoded = AuthorizationRecord::decode(&give_way.encode()).unwrap();
    assert_eq!(decoded, give_way);
    assert_eq!(decoded.encode(), give_way.encode());
    assert!(
        record(
            entry,
            Sequencing::Handover {
                old_anchor_vector: None
            },
            1
        )
        .validate()
        .is_err()
    );
}

#[test]
fn unknown_entry_kinds_round_trip_byte_for_byte() {
    let entry = Entry::Unknown {
        kind: 0xc8,
        bytes: b"a future entry".to_vec(),
    };
    let signed = proposal(entry.clone(), 0);
    let decoded = SignedProposal::decode(&signed.encode()).unwrap();
    assert_eq!(decoded, signed);
    assert_eq!(decoded.encode(), signed.encode());

    let mut future = record(entry, Sequencing::Opaque(b"future sequencing".to_vec()), 1);
    future.previous_entry_hash = golden_charter().hash();
    let operation = authorization_operation(writer_id(), 2, [0x0e; 32], future.clone());
    let sealed = operation.seal(&writer_key()).unwrap();
    let envelope = Envelope::decode(sealed.bytes()).unwrap();
    let decoded = envelope.operation().unwrap();
    assert_eq!(decoded, operation);
    assert_eq!(decoded.seal(&writer_key()).unwrap().bytes(), sealed.bytes());
    assert_eq!(future.hash(), entry_hash(envelope.body));

    for kind in 0..=18 {
        let entry = Entry::Unknown {
            kind,
            bytes: Vec::new(),
        };
        let proposal = Proposal {
            space: space(),
            charter: golden_charter().hash(),
            author: admin_key().public_key(),
            created_at_ms: GOLDEN_CREATED_AT_MS,
            entry,
        };
        assert_eq!(
            sign_proposal(&proposal, &admin_key()),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "entry kind"
            )))
        );
    }
}

#[test]
fn proposals_are_idempotent_by_hash_and_signed_by_their_author() {
    let first = proposal(enroll_entry(), 0);
    let again = proposal(enroll_entry(), 0);
    assert_eq!(first.hash(), again.hash());
    assert_ne!(first.hash(), proposal(enroll_entry(), 1).hash());

    let stranger = AdminKeyPair::from_seed(&[0x57; 32]).unwrap();
    assert_eq!(
        sign_proposal(&first.proposal, &stranger),
        Err(AuthorizationError::WrongAuthor)
    );

    let mut forged = first.clone();
    let unsigned = first.encode();
    forged.signature = stranger.sign(PROPOSAL_DOMAIN, &unsigned[..unsigned.len() - 64]);
    assert_eq!(
        SignedProposal::decode(&forged.encode()),
        Err(AuthorizationError::Signature)
    );
    assert!(!SignedProposal::encoding_is_newer(&first.encode()));
    for other in [0, PROPOSAL_VERSION + 1] {
        let mut version = first.encode();
        version[0] = other;
        assert_eq!(
            SignedProposal::decode(&version),
            Err(AuthorizationError::Version)
        );
        assert_eq!(
            SignedProposal::encoding_is_newer(&version),
            other > PROPOSAL_VERSION
        );
    }
}

#[test]
fn enrollment_fields_are_validated() {
    let Entry::Enroll(valid) = enroll_entry() else {
        panic!("enroll entry");
    };
    let invalid = [
        (
            Enroll {
                label: "evil\u{202E}label".to_string(),
                ..valid.clone()
            },
            AuthorizationError::Label,
        ),
        (
            Enroll {
                label: " ".to_string(),
                ..valid.clone()
            },
            AuthorizationError::Label,
        ),
        (
            Enroll {
                label: "l".repeat(129),
                ..valid.clone()
            },
            AuthorizationError::Label,
        ),
        (
            Enroll {
                device_id: "bad id".to_string(),
                ..valid.clone()
            },
            AuthorizationError::DeviceId,
        ),
    ];
    for (enroll, error) in invalid {
        let proposal = Proposal {
            space: space(),
            charter: golden_charter().hash(),
            author: admin_key().public_key(),
            created_at_ms: GOLDEN_CREATED_AT_MS,
            entry: Entry::Enroll(enroll),
        };
        assert_eq!(sign_proposal(&proposal, &admin_key()), Err(error));
    }
    let admin = Enroll {
        role: DeviceRole::Admin(admin_key().public_key()),
        ..valid
    };
    let signed = proposal(Entry::Enroll(admin), 0);
    assert_eq!(SignedProposal::decode(&signed.encode()).unwrap(), signed);
}

#[test]
fn late_resolutions_are_ascending_unique_and_nonempty() {
    let row = |table, key: &str, resolution| LateRow {
        table: TableId(table),
        row: super::fixtures::row(key),
        resolution,
    };
    let resolve = |rows| {
        Entry::ResolveLate(ResolveLate {
            removal_revision: 3,
            rows,
        })
    };
    let attempt = |entry| {
        sign_proposal(
            &Proposal {
                space: space(),
                charter: golden_charter().hash(),
                author: admin_key().public_key(),
                created_at_ms: GOLDEN_CREATED_AT_MS,
                entry,
            },
            &admin_key(),
        )
    };
    assert!(
        attempt(resolve(vec![
            row(1, "b", LateResolution::Restore),
            row(2, "a", LateResolution::Discard),
        ]))
        .is_ok()
    );
    for rows in [
        vec![
            row(2, "a", LateResolution::Restore),
            row(1, "b", LateResolution::Discard),
        ],
        vec![
            row(1, "a", LateResolution::Restore),
            row(1, "a", LateResolution::Discard),
        ],
    ] {
        assert_eq!(
            attempt(resolve(rows)),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "late resolution order"
            )))
        );
    }
    assert_eq!(
        attempt(resolve(Vec::new())),
        Err(AuthorizationError::Codec(CodecError::Bounds(
            "late resolutions"
        )))
    );
}

#[test]
fn rejection_reasons_are_a_closed_stable_set() {
    let mut names = BTreeSet::new();
    for (index, reason) in ProposalRejection::ALL.iter().enumerate() {
        assert_eq!(usize::from(reason.as_u8()), index);
        assert_eq!(ProposalRejection::from_u8(reason.as_u8()), Some(*reason));
        assert!(names.insert(reason.as_str()));
    }
    assert_eq!(
        ProposalRejection::from_u8(ProposalRejection::ALL.len() as u8),
        None
    );
}

/// The bind entries the golden vectors freeze, with their record sequencing.
pub(super) fn bind_entries() -> Vec<(&'static str, Entry, Sequencing)> {
    let root = ScopeRoot {
        kind: ScopeKind::NotesPage,
        key: RowKey::new("page-shared").unwrap(),
    };
    let cutoffs = vec![(writer_id_for_index(1), 4), (writer_id_for_index(2), 9)];
    vec![
        (
            "authorization-child-space",
            Entry::ChildSpace(ChildSpace {
                charter_digest: [0x6c; 32],
                space: SpaceId::from_bytes([0x5c; 16]),
                root: root.clone(),
                membership: SpaceMembership::Inherit,
            }),
            Sequencing::Bind {
                cutoffs: cutoffs.clone(),
            },
        ),
        (
            "authorization-scope-bind",
            Entry::ScopeBind(ScopeBind {
                space: SpaceId::from_bytes([0x5d; 16]),
                root: ScopeRoot {
                    kind: ScopeKind::Project,
                    key: RowKey::new("project-shared").unwrap(),
                },
            }),
            Sequencing::Bind { cutoffs },
        ),
    ]
}

/// A proposal of entry `kind` with entry bytes `entry`, signed by the golden admin key.
fn resigned(kind: u8, entry: &[u8]) -> Result<SignedProposal, AuthorizationError> {
    let mut writer = Writer::default();
    writer.u8(PROPOSAL_VERSION);
    writer.raw(space().as_bytes());
    writer.raw(&golden_charter().hash());
    writer.raw(admin_key().public_key().as_bytes());
    writer.i64(GOLDEN_CREATED_AT_MS);
    writer.u8(kind);
    writer.bytes_u32(entry);
    let signature = admin_key().sign(PROPOSAL_DOMAIN, writer.as_bytes());
    writer.raw(&signature);
    SignedProposal::decode(writer.as_bytes())
}

/// The encoding of a bind record with its sequencing bytes replaced by `sequencing`.
fn with_sequencing(record: &AuthorizationRecord, sequencing: &[u8]) -> Vec<u8> {
    let bytes = record.encode();
    let own = record_sequencing_len(record);
    let mut writer = Writer::default();
    writer.raw(&bytes[..bytes.len() - own - 4]);
    writer.bytes_u32(sequencing);
    writer.into_bytes()
}

fn record_sequencing_len(record: &AuthorizationRecord) -> usize {
    let Sequencing::Bind { cutoffs } = &record.sequencing else {
        panic!("not a bind record");
    };
    2 + cutoffs.len() * 24
}

#[test]
fn bind_authorization_entries_encode_to_frozen_bytes_and_round_trip() {
    for (name, entry, sequencing) in bind_entries() {
        let record = record(entry, sequencing, 3);
        let bytes = record.encode();
        assert_vector(name, &hex(&bytes));
        let decoded = AuthorizationRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, record, "{name}");
        assert_eq!(decoded.encode(), bytes, "{name}");
        assert!(record.proposal.proposal.entry.binding().is_some(), "{name}");
    }
    let kinds: Vec<u8> = bind_entries()
        .iter()
        .map(|(_, entry, _)| entry.kind())
        .collect();
    assert_eq!(kinds, vec![10, 11]);
    assert_eq!(enroll_entry().binding(), None);
}

#[test]
fn a_member_child_is_device_signed_and_round_trips_like_a_child_space() {
    let (_, Entry::ChildSpace(child), sequencing) = bind_entries().remove(0) else {
        panic!("the first bind entry declares a child space");
    };
    let entry = Entry::MemberChild(ChildSpace {
        membership: SpaceMembership::Explicit,
        ..child
    });
    assert_eq!(entry.kind(), 19);
    assert!(entry.device_signed());
    assert!(entry.binding().is_some());
    let record = record(entry.clone(), sequencing, 3);
    assert!(record.proposal.proposal.device_author().is_some());
    let bytes = record.encode();
    assert_vector("authorization-member-child", &hex(&bytes));
    let decoded = AuthorizationRecord::decode(&bytes).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(decoded.encode(), bytes);
    let as_admin = Proposal {
        author: admin_key().public_key(),
        ..record.proposal.proposal
    };
    assert_eq!(
        sign_proposal(&as_admin, &admin_key()),
        Err(AuthorizationError::Signer)
    );
}

#[test]
fn bind_authorization_entries_refuse_trailing_bytes_and_unknown_fields() {
    for (name, entry, _) in bind_entries() {
        let kind = entry.kind();
        let bytes = proposal(entry, 0).encode();
        let entry_bytes = bytes[94..bytes.len() - 64].to_vec();
        assert!(resigned(kind, &entry_bytes).is_ok(), "{name}");

        let mut trailing = entry_bytes.clone();
        trailing.push(0);
        assert_eq!(
            resigned(kind, &trailing),
            Err(AuthorizationError::Codec(CodecError::Trailing)),
            "{name}"
        );
        let truncated = &entry_bytes[..entry_bytes.len() - 1];
        assert!(
            matches!(resigned(kind, truncated), Err(AuthorizationError::Codec(_))),
            "{name}"
        );
        // The scope kind follows the charter hash and space id of a child space, and the space
        // id of a bind.
        let scope_at = if kind == 10 { 48 } else { 16 };
        for code in [0, 6, 0xff] {
            let mut unknown = entry_bytes.clone();
            unknown[scope_at] = code;
            assert_eq!(
                resigned(kind, &unknown),
                Err(AuthorizationError::Codec(CodecError::Malformed(
                    "scope kind"
                ))),
                "{name}"
            );
        }
        let mut empty_key = entry_bytes[..scope_at + 1].to_vec();
        empty_key.push(0);
        if kind == 10 {
            empty_key.push(0);
        }
        assert_eq!(
            resigned(kind, &empty_key),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "scope root key"
            ))),
            "{name}"
        );
    }
    let (_, child, _) = bind_entries().remove(0);
    let bytes = proposal(child, 0).encode();
    let mut entry_bytes = bytes[94..bytes.len() - 64].to_vec();
    *entry_bytes.last_mut().unwrap() = 2;
    assert_eq!(
        resigned(10, &entry_bytes),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "space membership"
        )))
    );
}

#[test]
fn bind_authorization_cutoffs_are_ascending_nonzero_and_bounded() {
    let (_, entry, _) = bind_entries().remove(1);
    let bind = |cutoffs: Vec<(crate::WriterId, u64)>| {
        record(entry.clone(), Sequencing::Bind { cutoffs }, 3)
    };
    let low = writer_id_for_index(1);
    let high = writer_id_for_index(2);
    assert!(bind(Vec::new()).validate().is_ok());
    assert!(bind(vec![(low, 1), (high, 1)]).validate().is_ok());
    for cutoffs in [
        vec![(high, 1), (low, 1)],
        vec![(low, 1), (low, 2)],
        vec![(low, 0)],
    ] {
        let record = bind(cutoffs);
        assert_eq!(
            record.validate(),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "bind cutoffs"
            )))
        );
        assert!(AuthorizationRecord::decode(&record.encode()).is_err());
    }
    let many: Vec<(crate::WriterId, u64)> = (0..=MAX_WRITERS_PER_SPACE as u16)
        .map(|index| (writer_id_for_index(index), 1))
        .collect();
    assert_eq!(
        bind(many.clone()).validate(),
        Err(AuthorizationError::Codec(CodecError::Bounds(
            "bind cutoffs"
        )))
    );
    // The count is refused before any cutoff is read.
    let base = bind(Vec::new());
    let mut over = Writer::default();
    over.u16(MAX_WRITERS_PER_SPACE as u16 + 1);
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing(&base, over.as_bytes())),
        Err(AuthorizationError::Codec(CodecError::Bounds(
            "bind cutoffs"
        )))
    );
    let mut trailing = Writer::default();
    trailing.u16(0);
    trailing.u8(0);
    assert_eq!(
        AuthorizationRecord::decode(&with_sequencing(&base, trailing.as_bytes())),
        Err(AuthorizationError::Codec(CodecError::Trailing))
    );
    let mut short = Writer::default();
    short.u16(1);
    short.raw(low.as_bytes());
    assert!(matches!(
        AuthorizationRecord::decode(&with_sequencing(&base, short.as_bytes())),
        Err(AuthorizationError::Codec(_))
    ));
}

#[test]
fn bind_authorization_entries_take_bind_sequencing_only() {
    for (name, entry, sequencing) in bind_entries() {
        for wrong in [
            Sequencing::Empty,
            remove_record(Vec::new()).sequencing,
            Sequencing::Opaque(vec![0, 0]),
        ] {
            assert_eq!(
                record(entry.clone(), wrong, 3).validate(),
                Err(AuthorizationError::Codec(CodecError::Malformed(
                    "sequencing"
                ))),
                "{name}"
            );
        }
        assert_eq!(
            record(enroll_entry(), sequencing, 3).validate(),
            Err(AuthorizationError::Codec(CodecError::Malformed(
                "sequencing"
            ))),
            "{name}"
        );
    }
}

#[test]
fn authorization_kinds_above_child_anchor_claim_decode_as_unknown() {
    let signed = resigned(22, b"later").unwrap();
    assert_eq!(
        signed.proposal.entry,
        Entry::Unknown {
            kind: 22,
            bytes: b"later".to_vec(),
        }
    );
    assert_eq!(signed.proposal.entry.binding(), None);
}

fn child_anchor() -> Entry {
    Entry::ChildAnchor(ChildAnchor {
        space: SpaceId::from_bytes([0x5c; 16]),
        device_id: "device-c.desktop".to_string(),
        epoch: 1,
        handover_hash: [0x4e; 32],
    })
}

fn claim(anchor: SignedProposal) -> Entry {
    Entry::ChildAnchorClaim(ChildAnchorClaim {
        anchor: Box::new(anchor),
        charter: golden_charter(),
        records: vec![record(enroll_entry(), Sequencing::Empty, 1)],
    })
}

#[test]
fn a_child_anchor_is_device_signed_and_round_trips_with_empty_sequencing() {
    let entry = child_anchor();
    assert_eq!(entry.kind(), 20);
    assert!(entry.device_signed());
    let record = record(entry, Sequencing::Empty, 3);
    let bytes = record.encode();
    assert_eq!(AuthorizationRecord::decode(&bytes).unwrap(), record);
    let Entry::ChildAnchor(mut zero) = child_anchor() else {
        unreachable!();
    };
    zero.epoch = 0;
    let unsigned = Proposal {
        entry: Entry::ChildAnchor(zero),
        ..proposal(child_anchor(), 0).proposal
    };
    assert_eq!(
        crate::sign_device_proposal(&unsigned, &super::fixtures::device_key()),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "child anchor epoch"
        )))
    );
}

#[test]
fn a_child_anchor_claim_carries_its_proposal_and_never_enters_a_record() {
    let anchor = proposal(child_anchor(), 0);
    let carried = proposal(claim(anchor.clone()), 1);
    assert_eq!(carried.proposal.entry.kind(), 21);
    let decoded = SignedProposal::decode(&carried.encode()).unwrap();
    assert_eq!(decoded, carried);
    assert_eq!(decoded.sequenced(), &anchor);
    assert_eq!(anchor.sequenced(), &anchor);
    assert_ne!(carried.hash(), anchor.hash());

    // A record never holds a claim, so a claim's records never hold one either.
    let sealed = AuthorizationRecord {
        proposal: carried.clone(),
        ..record(enroll_entry(), Sequencing::Empty, 3)
    };
    assert_eq!(
        AuthorizationRecord::decode(&sealed.encode()),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "nested child anchor claim"
        )))
    );
    // A claim carries a child anchor and nothing else, and no claim inside another.
    let inner = carried.encode();
    let mut writer = Writer::default();
    writer.bytes_u32(&inner);
    writer.bytes_u32(&golden_charter().encode());
    writer.u16(0);
    let mut nested = Writer::default();
    nested.u8(PROPOSAL_VERSION);
    nested.raw(space().as_bytes());
    nested.raw(&golden_charter().hash());
    nested.raw(super::fixtures::device_key().public_key().as_bytes());
    nested.i64(GOLDEN_CREATED_AT_MS);
    nested.u8(21);
    nested.bytes_u32(writer.as_bytes());
    let signature = super::fixtures::device_key()
        .sign(crate::signing::DEVICE_PROPOSAL_DOMAIN, nested.as_bytes());
    nested.raw(&signature);
    assert_eq!(
        SignedProposal::decode(nested.as_bytes()),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "nested child anchor claim"
        )))
    );
    let unsigned = Proposal {
        entry: claim(proposal(enroll_entry(), 0)),
        ..carried.proposal.clone()
    };
    assert_eq!(
        crate::sign_device_proposal(&unsigned, &super::fixtures::device_key()),
        Err(AuthorizationError::Codec(CodecError::Malformed(
            "child anchor claim"
        )))
    );
}
