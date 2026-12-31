use crate::signing::Digest32;
use crate::{
    AccessLevel, Capabilities, DeviceCertificate, PersonAccess, PersonAdmit, PersonDevice,
    PersonDeviceRemove, PersonRemoval, PersonRemove, SignedDeviceCertificate, SpaceMembership,
    SpaceParent, sign_device_certificate, tls_fingerprint,
};
use crate::{
    AdminKeyPair, AdminPublicKey, AuthorizationRecord, Cause, ChainLink, Change, ChangeAction,
    Charter, Companion, Content, DeviceKey, DeviceKeyPair, DeviceKind, DeviceRole,
    EncryptionKeyPair, EncryptionPublicKey, Enroll, Entry, Envelope, Field, GroupId, GroupValue,
    Handover, Header, Hlc, KeyEnvelope, KeyEpoch, LateResolution, LateRow, Operation,
    OperationKind, Proposal, RecoveryKey, RecoverySeed, RelayAccessKeyPair, Remove, ResolveLate,
    RowKey, ScopeKind, ScopeRoot, Sequencing, Server, ServerConfig, ServerMode, SetRole,
    SignedCertificate, SignedCharter, SignedProposal, SpaceId, SpaceKind, TableId, Value,
    WriterCertificate, WriterId, WriterKeyPair, WriterPublicKey, sign_certificate, sign_charter,
    sign_device_proposal, sign_proposal,
};
use ganbaru_contacts::PersonKeyPair;
use zeroize::Zeroizing;

pub const PERSON_SEED: [u8; 32] = [0x11; 32];
pub const WRITER_SEED: [u8; 32] = [0x22; 32];
pub const OTHER_WRITER_SEED: [u8; 32] = [0x33; 32];
pub const GOLDEN_VAULT_ID: &str = "vault-golden";
pub const GOLDEN_DEVICE_ID: &str = "device-a.desktop";
pub const GOLDEN_CREATED_AT_MS: i64 = 1_790_000_000_000;

pub fn person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&PERSON_SEED).unwrap()
}

pub fn writer_key() -> WriterKeyPair {
    WriterKeyPair::from_seed(&WRITER_SEED).unwrap()
}

pub fn other_writer_key() -> WriterKeyPair {
    WriterKeyPair::from_seed(&OTHER_WRITER_SEED).unwrap()
}

pub fn writer_id() -> WriterId {
    WriterId::for_public_key(&writer_key().public_key())
}

pub fn other_writer_id() -> WriterId {
    WriterId::for_public_key(&other_writer_key().public_key())
}

pub fn space() -> SpaceId {
    SpaceId::personal(GOLDEN_VAULT_ID)
}

pub fn certificate_for(key: &WriterPublicKey, predecessor: Option<WriterId>) -> SignedCertificate {
    let certificate = WriterCertificate {
        writer_key: *key,
        device_id: GOLDEN_DEVICE_ID.to_string(),
        device_key: device_key().public_key(),
        created_at_ms: GOLDEN_CREATED_AT_MS,
        predecessor,
    };
    sign_certificate(&certificate, &device_key()).unwrap()
}

pub fn header(clock_ms: u64, dependencies: Vec<(WriterId, u64)>) -> Header {
    Header {
        clock: Hlc::new(clock_ms, 0),
        manifest_version: 1,
        authorization_revision: 0,
        key_epoch: 0,
        group_continues: false,
        dependencies,
    }
}

pub fn genesis_operation() -> Operation {
    Operation {
        space: space(),
        writer: writer_id(),
        seq: 1,
        previous_hash: [0u8; 32],
        header: header(GOLDEN_CREATED_AT_MS as u64, Vec::new()),
        content: Content::Genesis(certificate_for(
            &writer_key().public_key(),
            Some(other_writer_id()),
        )),
    }
}

pub fn group(id: u8) -> GroupId {
    GroupId::new(id).unwrap()
}

pub fn row(key: &str) -> RowKey {
    RowKey::new(key).unwrap()
}

pub fn value(fields: Vec<Field>) -> Value {
    Value::new(fields).unwrap()
}

pub fn group_value(table: u16, id: u8, fields: Vec<Field>) -> GroupValue {
    GroupValue::new(TableId(table), group(id), value(fields))
}

/// A create of a tag, a write of a note, and a tombstone with a redirect.
pub fn changes_operation(previous_hash: Digest32) -> Operation {
    Operation {
        space: space(),
        writer: writer_id(),
        seq: 2,
        previous_hash,
        header: header(
            GOLDEN_CREATED_AT_MS as u64 + 1_000,
            vec![(other_writer_id(), 7)],
        ),
        content: Content::Changes(vec![
            Change {
                table: TableId(1),
                row: row("tag-work"),
                action: ChangeAction::Create,
                groups: vec![
                    group_value(1, 0, vec![Field::Text("2026-10-08T12:00:00.000Z".into())]),
                    group_value(1, 1, vec![Field::Text("Work".into())]),
                    group_value(1, 2, vec![Field::Text("a0".into())]),
                    group_value(1, 3, vec![Field::Text("2026-10-08T12:00:00.000Z".into())]),
                ],
                replaced_by: None,
                cause: None,
            },
            Change {
                table: TableId(2),
                row: row("note-1"),
                action: ChangeAction::Write,
                groups: vec![
                    group_value(2, 2, vec![Field::Blob(vec![0, 1, 2, 3, 255])]),
                    group_value(
                        2,
                        5,
                        vec![Field::Integer(0), Field::Integer(1), Field::Null],
                    ),
                ],
                replaced_by: None,
                cause: None,
            },
            Change {
                table: TableId(1),
                row: row("tag-work-duplicate"),
                action: ChangeAction::Tombstone,
                groups: Vec::new(),
                replaced_by: Some(row("tag-work")),
                cause: None,
            },
        ]),
    }
}

/// A tombstone naming its cause beside one without a successor.
pub fn cause_operation(previous_hash: Digest32) -> Operation {
    Operation {
        space: space(),
        writer: writer_id(),
        seq: 2,
        previous_hash,
        header: header(GOLDEN_CREATED_AT_MS as u64 + 1_000, Vec::new()),
        content: Content::Changes(vec![
            Change {
                table: TableId(60_000),
                row: row("parent-1"),
                action: ChangeAction::Tombstone,
                groups: Vec::new(),
                replaced_by: None,
                cause: None,
            },
            Change {
                table: TableId(60_001),
                row: row("child-1"),
                action: ChangeAction::Tombstone,
                groups: Vec::new(),
                replaced_by: None,
                cause: Some(Cause {
                    table: TableId(60_000),
                    row: row("parent-1"),
                }),
            },
        ]),
    }
}

/// The cause golden operation, sealed after the golden genesis.
pub fn golden_cause() -> (Operation, Vec<u8>) {
    let key = writer_key();
    let genesis = genesis_operation().seal(&key).unwrap();
    let operation = cause_operation(genesis.hash());
    let sealed = operation.seal(&key).unwrap();
    (operation, sealed.into_bytes())
}

/// The cause operation marked as continuing its apply group.
pub fn golden_group() -> (Operation, Vec<u8>) {
    let key = writer_key();
    let genesis = genesis_operation().seal(&key).unwrap();
    let mut operation = cause_operation(genesis.hash());
    operation.header.group_continues = true;
    let sealed = operation.seal(&key).unwrap();
    (operation, sealed.into_bytes())
}

pub fn acknowledgement_operation(previous_hash: Digest32) -> Operation {
    Operation {
        space: space(),
        writer: writer_id(),
        seq: 3,
        previous_hash,
        header: header(
            GOLDEN_CREATED_AT_MS as u64 + 3_000,
            vec![(other_writer_id(), 42)],
        ),
        content: Content::Acknowledgement,
    }
}

/// The three golden operations as a chain: genesis, changes, acknowledgement.
pub fn golden_chain() -> Vec<(Operation, Vec<u8>)> {
    let key = writer_key();
    let genesis = genesis_operation();
    let genesis_sealed = genesis.seal(&key).unwrap();
    let changes = changes_operation(genesis_sealed.hash());
    let changes_sealed = changes.seal(&key).unwrap();
    let acknowledgement = acknowledgement_operation(changes_sealed.hash());
    let acknowledgement_sealed = acknowledgement.seal(&key).unwrap();
    vec![
        (genesis, genesis_sealed.into_bytes()),
        (changes, changes_sealed.into_bytes()),
        (acknowledgement, acknowledgement_sealed.into_bytes()),
    ]
}

/// Full verification as a replica performs it: envelope, signature, and payload.
pub fn fully_verifies(bytes: &[u8], key: &WriterPublicKey) -> bool {
    let Ok(envelope) = Envelope::decode(bytes) else {
        return false;
    };
    if envelope.kind == OperationKind::Genesis.as_u8() {
        return envelope.genesis().is_ok();
    }
    envelope.verify(key) && envelope.operation().is_ok()
}

pub const DEVICE_SEED: [u8; 32] = [0x44; 32];
pub const ADMIN_SEED: [u8; 32] = [0x55; 32];
pub const RECOVERY_SEED: [u8; 32] = [0x66; 32];
pub const ENROLLED_DEVICE_ID: &str = "device-b.phone";
pub const NEXT_ANCHOR_DEVICE_ID: &str = "device-c.desktop";
pub const GOLDEN_SCOPE_ROOT_KEY: &str = "project-golden";

pub fn device_key() -> DeviceKeyPair {
    DeviceKeyPair::from_seed(&DEVICE_SEED).unwrap()
}

pub fn admin_key() -> AdminKeyPair {
    AdminKeyPair::from_seed(&ADMIN_SEED).unwrap()
}

pub fn recovery_seed() -> RecoverySeed {
    RecoverySeed::from_bytes(RECOVERY_SEED)
}

pub fn golden_charter() -> SignedCharter {
    let charter = Charter {
        space: space(),
        founder: person().public_key(),
        kind: SpaceKind::Personal,
        anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
        anchor_device_key: device_key().public_key(),
        anchor_tls_fingerprint: [0xa1; 32],
        anchor_admin_key: admin_key().public_key(),
        recovery_admin_key: recovery_seed().recovery_admin_key().unwrap().public_key(),
        discovery_key: [0xd1; 32],
        created_at_ms: GOLDEN_CREATED_AT_MS,
    };
    sign_charter(&charter, &person()).unwrap()
}

/// A shared space carved out of the golden personal space at a project, founded by the golden
/// person with the golden anchor.
pub fn golden_shared_charter() -> SignedCharter {
    let mut charter = golden_charter().charter;
    charter.kind = SpaceKind::Shared {
        parent: space(),
        root: ScopeRoot {
            kind: ScopeKind::Project,
            key: RowKey::new(GOLDEN_SCOPE_ROOT_KEY).unwrap(),
        },
    };
    charter.space = charter.shared_space_id().unwrap();
    sign_charter(&charter, &person()).unwrap()
}

/// A proposal signed by the golden admin key, or for a device-signed entry by the golden anchor
/// device key.
pub fn proposal(entry: Entry, created_at_offset_ms: i64) -> SignedProposal {
    let device_signed = entry.device_signed();
    let author = if device_signed {
        AdminPublicKey::from_bytes(*device_key().public_key().as_bytes())
    } else {
        admin_key().public_key()
    };
    let proposal = Proposal {
        space: space(),
        charter: golden_charter().hash(),
        author,
        created_at_ms: GOLDEN_CREATED_AT_MS + created_at_offset_ms,
        entry,
    };
    if device_signed {
        sign_device_proposal(&proposal, &device_key()).unwrap()
    } else {
        sign_proposal(&proposal, &admin_key()).unwrap()
    }
}

/// A fixed X25519 public key derived from `seed`.
pub fn encryption_key(seed: u8) -> EncryptionPublicKey {
    EncryptionKeyPair::from_secret(Zeroizing::new([seed; 32]))
        .unwrap()
        .public_key()
}

/// A key envelope with fixed bytes addressed to `recipient`. Its contents do not open; it
/// freezes the encoding only.
pub fn fixed_envelope(recipient: &EncryptionPublicKey, fill: u8) -> KeyEnvelope {
    KeyEnvelope {
        recipient: recipient.key_id(),
        encapsulated: [fill; 32],
        sealed: [fill.wrapping_add(1); 48],
    }
}

/// The golden key epoch 2 entry: a chain link and envelopes to two device keys and the recovery
/// key, ascending by key id.
pub fn golden_key_epoch() -> KeyEpoch {
    let mut envelopes: Vec<KeyEnvelope> = [0x71, 0x72, 0x73]
        .iter()
        .map(|seed| fixed_envelope(&encryption_key(*seed), *seed))
        .collect();
    envelopes.sort_by_key(|envelope| envelope.recipient);
    KeyEpoch {
        key_epoch: 2,
        wrapped_previous: Some(ChainLink {
            nonce: [0x74; 24],
            sealed: [0x75; 48],
        }),
        envelopes,
        relay_access_key: RelayAccessKeyPair::from_seed(&[0x76; 32])
            .unwrap()
            .public_key(),
    }
}

/// One golden entry of every space key kind, with its sequencing.
pub fn golden_key_entries() -> Vec<(&'static str, Entry, Sequencing)> {
    let device_encryption_key = encryption_key(0x71);
    vec![
        (
            "authorization-device-key",
            Entry::DeviceKey(DeviceKey {
                device_id: GOLDEN_DEVICE_ID.to_string(),
                encryption_key: device_encryption_key,
                admin_key: None,
            }),
            Sequencing::DeviceKey {
                envelope: Some(fixed_envelope(&device_encryption_key, 0x77)),
            },
        ),
        (
            "authorization-key-epoch",
            Entry::KeyEpoch(golden_key_epoch()),
            Sequencing::Empty,
        ),
        (
            "authorization-recovery-key",
            Entry::RecoveryKey(RecoveryKey {
                encryption_key: encryption_key(0x73),
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-server-config",
            Entry::ServerConfig(ServerConfig {
                server: Some(Server {
                    mode: ServerMode::Relay,
                    endpoints: vec![
                        "relay.example.org:7443".to_string(),
                        "[2001:db8::1]:7443".to_string(),
                    ],
                    certificate_fingerprint: [0x78; 32],
                    companion: None,
                }),
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-server-companion",
            Entry::ServerConfig(ServerConfig {
                server: Some(companion_server()),
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-server-config-removed",
            Entry::ServerConfig(ServerConfig { server: None }),
            Sequencing::Empty,
        ),
    ]
}

/// An anchor that runs a companion under another address and certificate.
pub fn companion_server() -> Server {
    Server {
        mode: ServerMode::Anchor,
        endpoints: vec!["192.0.2.10:43823".to_string()],
        certificate_fingerprint: [0x79; 32],
        companion: Some(Companion {
            endpoints: vec!["share.example.org:43824".to_string()],
            certificate_fingerprint: [0x7a; 32],
            port: 43824,
        }),
    }
}

pub fn enroll_entry() -> Entry {
    Entry::Enroll(Enroll {
        device_id: ENROLLED_DEVICE_ID.to_string(),
        device_key: DeviceKeyPair::from_seed(&[0x45; 32]).unwrap().public_key(),
        tls_fingerprint: [0xb2; 32],
        label: "Ana's phone".to_string(),
        device_kind: DeviceKind::Mobile,
        role: DeviceRole::Member,
    })
}

/// One golden entry of every known kind, with its sequencing, in log order.
pub fn golden_entries() -> Vec<(&'static str, Entry, Sequencing)> {
    vec![
        ("authorization-enroll", enroll_entry(), Sequencing::Empty),
        (
            "authorization-set-role",
            Entry::SetRole(SetRole::Device {
                device_id: GOLDEN_DEVICE_ID.to_string(),
                role: DeviceRole::Admin(admin_key().public_key()),
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-set-recovery",
            Entry::SetRole(SetRole::Recovery {
                recovery_admin_key: AdminKeyPair::from_seed(&[0x56; 32]).unwrap().public_key(),
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-remove",
            Entry::Remove(Remove {
                device_id: ENROLLED_DEVICE_ID.to_string(),
            }),
            Sequencing::Removal {
                cutoffs: vec![(writer_id_for_index(1), 12), (writer_id_for_index(2), 3)],
                discovery_key: [0xd2; 32],
            },
        ),
        (
            "authorization-resolve-late",
            Entry::ResolveLate(ResolveLate {
                removal_revision: 4,
                rows: vec![
                    LateRow {
                        table: TableId(1),
                        row: row("tag-late"),
                        resolution: LateResolution::Restore,
                    },
                    LateRow {
                        table: TableId(2),
                        row: row("note-late"),
                        resolution: LateResolution::Discard,
                    },
                ],
            }),
            Sequencing::Empty,
        ),
    ]
}

pub const GUEST_PERSON_SEED: [u8; 32] = [0x12; 32];
pub const GUEST_DEVICE_ID: &str = "device-g.desktop";
/// End of the golden guest's access, a day after the golden creation time.
pub const GUEST_EXPIRES_AT_MS: i64 = GOLDEN_CREATED_AT_MS + 86_400_000;

/// A second person, admitted to the golden space as a guest.
pub fn guest_person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&GUEST_PERSON_SEED).unwrap()
}

/// The unsigned certificate of the golden guest's desktop.
pub fn guest_device_certificate() -> DeviceCertificate {
    DeviceCertificate {
        person_key: guest_person().public_key(),
        device_id: GUEST_DEVICE_ID.to_string(),
        device_key: DeviceKeyPair::from_seed(&[0x46; 32]).unwrap().public_key(),
        tls_fingerprint: tls_fingerprint(&golden_tls_certificate()),
        encryption_key: encryption_key(0x79),
        device_kind: DeviceKind::Desktop,
        issued_at_ms: GOLDEN_CREATED_AT_MS,
    }
}

/// The golden guest's desktop certificate, signed by the guest.
pub fn golden_device_certificate() -> SignedDeviceCertificate {
    sign_device_certificate(&guest_device_certificate(), &guest_person()).unwrap()
}

/// Reads a hex fixture from the vectors folder.
fn vector_bytes(name: &str) -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/tests/vectors")
        .join(format!("{name}.hex"));
    let text = std::fs::read_to_string(path).unwrap();
    let text = text.trim();
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
        .collect()
}

/// The golden guest desktop's DER TLS certificate, an ECDSA P-256 self-signed certificate. ECDSA
/// signatures are randomized, so the certificate and its proof are frozen as vectors.
pub fn golden_tls_certificate() -> Vec<u8> {
    vector_bytes("tls-certificate")
}

/// The golden guest desktop's person device entry with its frozen TLS proof.
pub fn golden_person_device() -> PersonDevice {
    PersonDevice {
        certificate: golden_device_certificate(),
        tls_certificate: golden_tls_certificate(),
        tls_signature: vector_bytes("tls-proof-signature"),
    }
}

/// A fresh ECDSA P-256 TLS identity: the DER self-signed certificate and its PKCS #8 key.
pub fn tls_identity() -> (Vec<u8>, Vec<u8>) {
    let key = rcgen::KeyPair::generate().unwrap();
    let params = rcgen::CertificateParams::new(vec!["ganbaru-device.local".to_string()]).unwrap();
    let certificate = params.self_signed(&key).unwrap().der().to_vec();
    (certificate, key.serialize_der())
}

/// One golden entry of every person and space kind, with its sequencing.
pub fn golden_person_entries() -> Vec<(&'static str, Entry, Sequencing)> {
    let guest = guest_person().public_key();
    vec![
        (
            "authorization-person-admit",
            Entry::PersonAdmit(PersonAdmit {
                person_key: guest,
                capabilities: AccessLevel::CanComment.capabilities(),
                expires_at_ms: Some(GUEST_EXPIRES_AT_MS),
            }),
            Sequencing::Person {
                inherited: false,
                removal: None,
                narrowing: None,
            },
        ),
        (
            "authorization-person-access",
            Entry::PersonAccess(PersonAccess {
                person_key: guest,
                capabilities: AccessLevel::CanEdit
                    .capabilities()
                    .union(Capabilities::INVITE),
                expires_at_ms: None,
            }),
            Sequencing::Person {
                inherited: true,
                removal: None,
                narrowing: None,
            },
        ),
        (
            "authorization-person-remove",
            Entry::PersonRemove(PersonRemove { person_key: guest }),
            Sequencing::Person {
                inherited: false,
                removal: Some(PersonRemoval {
                    cutoffs: vec![(writer_id_for_index(3), 7), (writer_id_for_index(4), 2)],
                    discovery_key: [0xd4; 32],
                }),
                narrowing: None,
            },
        ),
        (
            "authorization-person-device",
            Entry::PersonDevice(golden_person_device()),
            Sequencing::Empty,
        ),
        (
            "authorization-person-device-remove",
            Entry::PersonDeviceRemove(PersonDeviceRemove {
                person_key: guest,
                device_id: GUEST_DEVICE_ID.to_string(),
            }),
            Sequencing::Person {
                inherited: true,
                removal: Some(PersonRemoval {
                    cutoffs: vec![(writer_id_for_index(3), 7)],
                    discovery_key: [0xd5; 32],
                }),
                narrowing: None,
            },
        ),
        (
            "authorization-person-narrowing",
            Entry::PersonAccess(PersonAccess {
                person_key: guest,
                capabilities: AccessLevel::CanComment.capabilities(),
                expires_at_ms: None,
            }),
            Sequencing::Person {
                inherited: false,
                removal: None,
                narrowing: Some(vec![
                    (writer_id_for_index(3), 9),
                    (writer_id_for_index(4), 1),
                ]),
            },
        ),
        (
            "authorization-space-parent",
            Entry::SpaceParent(SpaceParent {
                parent: SpaceId::from_bytes([0x9a; 16]),
                membership: SpaceMembership::Inherit,
            }),
            Sequencing::Empty,
        ),
        (
            "authorization-space-close",
            Entry::SpaceClose,
            Sequencing::Empty,
        ),
        (
            "authorization-space-membership",
            Entry::SpaceMembership(SpaceMembership::Inherit),
            Sequencing::Empty,
        ),
    ]
}

pub fn writer_id_for_index(index: u16) -> WriterId {
    let mut bytes = [0u8; 16];
    bytes[14..].copy_from_slice(&index.to_be_bytes());
    WriterId::from_bytes(bytes)
}

pub fn authorization_operation(
    writer: WriterId,
    seq: u64,
    previous_hash: Digest32,
    record: AuthorizationRecord,
) -> Operation {
    let mut operation_header = header(
        GOLDEN_CREATED_AT_MS as u64 + 10_000 + record.revision * 1_000,
        Vec::new(),
    );
    operation_header.authorization_revision = record.revision - 1;
    Operation {
        space: space(),
        writer,
        seq,
        previous_hash,
        header: operation_header,
        content: Content::Authorization(Box::new(record)),
    }
}

/// The golden authorization log after the golden charter: one operation per known entry kind
/// sealed by the anchor's writer after its genesis, then a handover sealed by the next anchor's
/// writer after its own genesis. Each item is the vector name, the operation, its bytes, and the
/// sealing writer key.
pub fn golden_authorization_log() -> Vec<(&'static str, Operation, Vec<u8>, WriterPublicKey)> {
    let anchor = writer_key();
    let mut previous_operation = genesis_operation().seal(&anchor).unwrap().hash();
    let mut previous_entry = golden_charter().hash();
    let mut log = Vec::new();
    for (index, (name, entry, sequencing)) in golden_entries().into_iter().enumerate() {
        let revision = index as u64 + 1;
        let record = AuthorizationRecord {
            epoch: 0,
            revision,
            previous_entry_hash: previous_entry,
            anchor_device_id: GOLDEN_DEVICE_ID.to_string(),
            proposal: proposal(entry, revision as i64),
            sequencing,
        };
        previous_entry = record.hash();
        let operation =
            authorization_operation(writer_id(), revision + 1, previous_operation, record);
        let sealed = operation.seal(&anchor).unwrap();
        previous_operation = sealed.hash();
        log.push((name, operation, sealed.into_bytes(), anchor.public_key()));
    }

    let next = other_writer_key();
    let next_genesis = Operation {
        space: space(),
        writer: other_writer_id(),
        seq: 1,
        previous_hash: [0u8; 32],
        header: header(GOLDEN_CREATED_AT_MS as u64, Vec::new()),
        content: Content::Genesis(certificate_for(&next.public_key(), None)),
    };
    let revision = log.len() as u64 + 1;
    let record = AuthorizationRecord {
        epoch: 1,
        revision,
        previous_entry_hash: previous_entry,
        anchor_device_id: NEXT_ANCHOR_DEVICE_ID.to_string(),
        proposal: proposal(
            Entry::Handover(Handover {
                new_anchor_device_id: NEXT_ANCHOR_DEVICE_ID.to_string(),
                epoch: 1,
                continues_from_revision: revision - 1,
                continues_from_hash: previous_entry,
            }),
            revision as i64,
        ),
        sequencing: Sequencing::Handover {
            old_anchor_vector: Some(
                [(writer_id(), revision), (other_writer_id(), 1)]
                    .into_iter()
                    .collect(),
            ),
        },
    };
    let operation = authorization_operation(
        other_writer_id(),
        2,
        next_genesis.seal(&next).unwrap().hash(),
        record,
    );
    let sealed = operation.seal(&next).unwrap();
    log.push((
        "authorization-handover",
        operation,
        sealed.into_bytes(),
        next.public_key(),
    ));
    log
}

/// Deterministic xorshift generator for mutation and fuzz tests.
pub struct XorShift(u64);

impl XorShift {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }

    pub fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
}
