//! Malformed sync control frames and relay requests and answers: truncation at every length, trailing values, oversized and
//! empty length prefixes, unknown kinds, hostile field values, deep nesting, and seeded byte
//! mutation, none of which may panic or reach a message that skipped validation.

use super::*;
use serde_json::Value;

/// Seeded xorshift64, so a failing mutation replays without a random number crate.
struct XorShift(u64);

impl XorShift {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value below `bound`, which must not be zero.
    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }
}

const MUTATIONS_PER_MESSAGE: usize = 300;
/// JSON structure and literal bytes a mutation writes over a frame byte.
const REPLACEMENTS: &[u8] = b"{}[]\",:0-9e\\ ntf";
/// JSON structure and number bytes a mutation inserts into a frame.
const INSERTIONS: &[u8] = b"{}[]\",:01-e\\";

/// The text form of a signed device removal proposal, which a valid `SyncPropose` carries.
fn signed_proposal() -> String {
    let admin = ganbaru_sync_contracts::AdminKeyPair::from_seed(&[5; 32]).expect("admin");
    let proposal = ganbaru_sync_contracts::sign_proposal(
        &ganbaru_sync_contracts::Proposal {
            space: ganbaru_sync_contracts::SpaceId::personal("vault-1"),
            charter: [7; 32],
            author: admin.public_key(),
            created_at_ms: 1,
            entry: ganbaru_sync_contracts::Entry::Remove(ganbaru_sync_contracts::Remove {
                device_id: "device-phone".to_string(),
            }),
        },
        &admin,
    )
    .expect("sign proposal");
    encode_sync_proposal(&proposal)
}

fn writer() -> String {
    "ab".repeat(16)
}

fn hash() -> String {
    "cd".repeat(32)
}

fn seqs() -> Vec<SyncSeq> {
    vec![SyncSeq {
        writer: writer(),
        seq: 3,
    }]
}

/// One valid message of every sync request and answer that names a space or carries remote
/// operations, records, or proposals.
fn sync_messages() -> Vec<ControlMessage> {
    let device_id = || "device-phone".to_string();
    let space_id = || SPACE.to_string();
    vec![
        ControlMessage::SyncHello {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            manifest_version: 1,
            stored: seqs(),
            probe: Some(SyncProbe {
                writer: writer(),
                seq: 3,
                hash: hash(),
            }),
            listening: vec!["192.168.1.20:43821".to_string()],
            build: None,
        },
        ControlMessage::SyncPush {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            ops: vec!["AAEC".to_string()],
        },
        ControlMessage::SyncPull {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            known: seqs(),
            max_bytes: 65_536,
        },
        ControlMessage::SyncWait {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            known: seqs(),
        },
        ControlMessage::SyncHashes {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            writer: writer(),
            from_seq: 1,
            limit: 16,
        },
        ControlMessage::SyncCheckpointGet {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            offset: 0,
        },
        ControlMessage::SyncCheckpointChunk {
            size: 3,
            digest: hash(),
            data: "AAEC".to_string(),
        },
        ControlMessage::SyncPropose {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            proposal: signed_proposal(),
        },
        ControlMessage::SyncChildEnroll {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            proposal: signed_proposal(),
        },
        ControlMessage::SyncAdoptedChildren {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
        },
        ControlMessage::SyncProposed {
            revision: Some(4),
            rejection: None,
        },
        ControlMessage::SyncForward {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            settled: vec![SyncSettledProposal {
                proposal: hash(),
                rejection: 1,
            }],
        },
        ControlMessage::SyncRecords {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            cursor: vec![0; SYNC_RECORD_CLASSES],
            max_bytes: 65_536,
        },
        ControlMessage::SyncRecordGet {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            hashes: vec![hash()],
            writers: vec![writer()],
        },
        ControlMessage::SyncRecordPush {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            records: vec!["AAEC".to_string()],
        },
        ControlMessage::SyncLogHead {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
        },
        ControlMessage::SyncLogHeadIs {
            revision: 4,
            entry_hash: hash(),
        },
        ControlMessage::SyncSpaces {
            protocol_version: PROTOCOL_VERSION,
            device_id: device_id(),
            spaces: vec![SyncSpaceHead {
                space_id: space_id(),
                digest: Some("0f".repeat(SPACE_DIGEST_BYTES)),
            }],
        },
        ControlMessage::SyncSpaceList {
            spaces: vec![SyncSpaceHead {
                space_id: space_id(),
                digest: None,
            }],
        },
        ControlMessage::SyncAdoptedChildList {
            children: vec![SyncAdoptedChild {
                space_id: space_id(),
                charter_digest: hash(),
            }],
        },
        ControlMessage::SyncForkEvidence {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            writer: writer(),
            evidence: vec!["AAEC".to_string(), "AAED".to_string()],
        },
        ControlMessage::SyncWriterHead {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            writer: writer(),
        },
        ControlMessage::SyncAssetQuery {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            assets: vec![asset(16)],
        },
        ControlMessage::SyncAssetGet {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            asset: asset(16),
            offset: 0,
        },
        ControlMessage::SyncAssetPut {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id(),
            device_id: device_id(),
            asset: asset(16),
            offset: 0,
            data: "AAEC".to_string(),
        },
        ControlMessage::SyncOps {
            ops: vec!["AAEC".to_string()],
            more: true,
        },
        ControlMessage::SyncRecordPage {
            records: vec!["AAEC".to_string()],
            cursor: vec![0; SYNC_RECORD_CLASSES],
            more: false,
        },
        ControlMessage::SyncRecordFound {
            records: vec!["AAEC".to_string()],
        },
        ControlMessage::AnchorCompanionStart {
            protocol_version: PROTOCOL_VERSION,
        },
        ControlMessage::AnchorCompanion {
            outcome: anchor::CompanionOutcome::Serves {
                port: 43_824,
                certificate_fingerprint: hash(),
            },
        },
    ]
}

/// Base64url text of a 32-byte relay key filled with `byte`; relay frames check its form only.
fn relay_key(byte: u8) -> String {
    relay::encode_relay_bytes(&[byte; ganbaru_sync_contracts::keys::PUBLIC_KEY_BYTES])
}

/// Base64url text of a relay signature.
fn relay_signature() -> String {
    relay::encode_relay_bytes(&[6; ganbaru_sync_contracts::keys::SIGNATURE_BYTES])
}

fn proposal_proof() -> relay::RelayAdminProof {
    relay::RelayAdminProof {
        signer: relay_key(1),
        signature: relay_signature(),
    }
}

/// Base64url text of a relay checkpoint locator, secret, or digest filled with `byte`.
fn checkpoint_text(byte: u8) -> String {
    relay::encode_relay_bytes(&[byte; relay::RELAY_CHECKPOINT_LOCATOR_BYTES])
}

/// Hex text of a relay asset id.
fn relay_asset() -> String {
    "ef".repeat(ganbaru_sync_contracts::relay::RELAY_ASSET_ID_BYTES)
}

/// One valid value of every request a device sends to a relay, which a relay reads from
/// strangers.
fn relay_requests() -> Vec<relay::RelayRequest> {
    use relay::{RelayAdminAction, RelayRequest, RelaySetupToken};
    let token = || RelaySetupToken::from_bytes([9; relay::RELAY_SETUP_TOKEN_BYTES]);
    let admin = |action| RelayRequest::Admin {
        action,
        counter: 2,
        signer: relay_key(2),
        signature: relay_signature(),
    };
    vec![
        RelayRequest::Hello {
            protocol_version: relay::RELAY_PROTOCOL_VERSION,
            space: SPACE.to_string(),
        },
        RelayRequest::Auth {
            epoch: 1,
            signature: relay_signature(),
        },
        RelayRequest::Claim {
            token: token(),
            epoch: 1,
            access_key: relay_key(1),
            admins: vec![relay_key(2)],
            counter: 1,
            signer: relay_key(2),
            signature: relay_signature(),
        },
        RelayRequest::ClaimAuthorized {
            claimant: SPACE.to_string(),
            claimant_signer: relay_key(4),
            claimant_signature: relay_signature(),
            epoch: 1,
            access_key: relay_key(1),
            admins: vec![relay_key(2)],
            counter: 1,
            signer: relay_key(2),
            signature: relay_signature(),
        },
        admin(RelayAdminAction::AddKey { key: relay_key(3) }),
        admin(RelayAdminAction::RemoveKey { key: relay_key(3) }),
        admin(RelayAdminAction::Wipe),
        admin(RelayAdminAction::RemoveSpace),
        admin(RelayAdminAction::RelayEpochRepair {
            epoch: 2,
            access_key: relay_key(1),
            direction: relay::RelayRepairDirection::Lower,
            entry: Some("AAEC".to_string()),
            revoked_through: 1,
        }),
        admin(RelayAdminAction::EpochRead { epoch: 2 }),
        admin(RelayAdminAction::HoldEpochs { term: 1 }),
        RelayRequest::State,
        RelayRequest::Push {
            records: vec!["AAEC".to_string()],
        },
        RelayRequest::Pull { have: seqs() },
        RelayRequest::Wait {
            have: seqs(),
            authorization_after: 4,
            proposals_after: Some(5),
        },
        RelayRequest::ProposalDeposit {
            proof: Some(proposal_proof()),
            records: vec!["AAEC".to_string()],
        },
        RelayRequest::ProposalPull {
            proof: proposal_proof(),
            after: 4,
            handled: vec![1, 3],
        },
        RelayRequest::HeadPut {
            proof: proposal_proof(),
            record: "AAEC".to_string(),
        },
        RelayRequest::HeadGet {
            id: checkpoint_text(5),
        },
        RelayRequest::AuthorizationPush {
            signer: relay_key(1),
            signature: relay::encode_relay_bytes(&[2; 64]),
            records: vec!["AAEC".to_string()],
        },
        RelayRequest::AuthorizationPull { after: 4 },
        RelayRequest::Epochs { after: 0 },
        RelayRequest::RegisterEpoch {
            epoch: 2,
            access_key: relay_key(1),
            entry: "AAEC".to_string(),
            signature: relay_signature(),
        },
        RelayRequest::AssetQuery {
            assets: vec![relay_asset()],
        },
        RelayRequest::AssetPut {
            chunk: "AAEC".to_string(),
        },
        RelayRequest::AssetGet {
            asset: relay_asset(),
            index: 0,
        },
        RelayRequest::MailboxHello {
            protocol_version: relay::RELAY_PROTOCOL_VERSION,
            mailbox: "a1".repeat(ganbaru_sync_contracts::mailbox::MAILBOX_ID_BYTES),
        },
        RelayRequest::MailboxCreate {
            token: token(),
            owner_key: relay_key(4),
            signature: relay_signature(),
        },
        RelayRequest::MailboxDeposit {
            message: "AAEC".to_string(),
        },
        RelayRequest::MailboxAuth {
            signature: relay_signature(),
        },
        RelayRequest::MailboxPoll { after: 0 },
        RelayRequest::MailboxAck { through: 3 },
        RelayRequest::MailboxRemove,
        RelayRequest::CheckpointOffer {
            locator: checkpoint_text(1),
            secret_digest: checkpoint_text(2),
            size: 3,
            digest: checkpoint_text(3),
        },
        RelayRequest::CheckpointPut {
            locator: checkpoint_text(1),
            offset: 0,
            data: "AAEC".to_string(),
        },
        RelayRequest::CheckpointHello {
            protocol_version: relay::RELAY_PROTOCOL_VERSION,
            locator: checkpoint_text(1),
            secret: checkpoint_text(2),
        },
        RelayRequest::CheckpointGet { offset: 0 },
    ]
}

/// One valid value of every answer a relay sends, which a device reads from an untrusted relay.
fn relay_responses() -> Vec<relay::RelayResponse> {
    use relay::{
        RelayAssetOutcome, RelayDepositOutcome, RelayEpochEntry, RelayMailboxEntry,
        RelayPushOutcome, RelayResponse, RelayWriterRange,
    };
    vec![
        RelayResponse::Welcome {
            protocol_version: relay::RELAY_PROTOCOL_VERSION,
        },
        RelayResponse::Authenticated {
            epoch: 1,
            current_epoch: 2,
            stale: true,
            server_version: Some("1.4.0-beta.2".to_string()),
        },
        RelayResponse::Claimed { epoch: 1 },
        RelayResponse::AdminApplied { counter: 2 },
        RelayResponse::State {
            current_epoch: 1,
            entry_digest: Some(checkpoint_text(4)),
            writers: vec![RelayWriterRange {
                writer: writer(),
                floor: 1,
                next: 4,
            }],
            stored_bytes: 10,
            quota_bytes: 100,
            admins: vec![relay_key(2)],
            admin_counter: 2,
            epoch_holder: Some(Box::new(relay::RelayEpochHolder {
                key: relay_key(2),
                term: 1,
            })),
        },
        RelayResponse::EpochState {
            current_epoch: 2,
            entry: Some("AAEC".to_string()),
            admins: vec![relay_key(2)],
            admin_counter: 2,
            epoch_holder: None,
        },
        RelayResponse::Pushed {
            outcomes: vec![RelayPushOutcome::Stored, RelayPushOutcome::Gap],
        },
        RelayResponse::Records {
            records: vec!["AAEC".to_string()],
            behind_floor: seqs(),
            more: false,
        },
        RelayResponse::Waited { ready: true },
        RelayResponse::Epochs {
            current_epoch: 2,
            entries: vec![RelayEpochEntry {
                epoch: 2,
                entry: "AAEC".to_string(),
            }],
            more: false,
        },
        RelayResponse::EpochRegistered { epoch: 2 },
        RelayResponse::AssetPresence {
            assets: vec![relay_asset()],
        },
        RelayResponse::AssetStored {
            outcome: RelayAssetOutcome::SlotTaken,
        },
        RelayResponse::AssetChunk {
            chunk: "AAEC".to_string(),
        },
        RelayResponse::MailboxCreated,
        RelayResponse::MailboxDeposited {
            outcome: RelayDepositOutcome::Duplicate,
        },
        RelayResponse::MailboxAuthenticated,
        RelayResponse::MailboxMessages {
            messages: vec![RelayMailboxEntry {
                seq: 1,
                message: "AAEC".to_string(),
                stored_at_ms: 0,
            }],
            more: true,
        },
        RelayResponse::MailboxAcknowledged { through: 1 },
        RelayResponse::MailboxRemoved,
        RelayResponse::CheckpointOffered,
        RelayResponse::CheckpointStored { complete: true },
        RelayResponse::CheckpointOpened {
            size: 3,
            digest: checkpoint_text(3),
        },
        RelayResponse::CheckpointChunk {
            data: "AAEC".to_string(),
        },
        RelayResponse::AuthorizationStored,
        RelayResponse::AuthorizationRecords {
            page: relay::RelayAuthorizationPage {
                records: vec!["AAEC".to_string()],
                cursor: 2,
                head: 3,
                count: 3,
                more: true,
            },
        },
        RelayResponse::HeadStored,
        RelayResponse::Head {
            record: "AAEC".to_string(),
        },
        RelayResponse::ProposalsStored,
        RelayResponse::Proposals {
            page: relay::RelayProposalPage {
                proposals: vec![relay::RelayProposalEntry {
                    position: 2,
                    record: "AAEC".to_string(),
                }],
                count: 3,
                more: true,
            },
        },
        RelayResponse::stale_admin_counter(2),
        RelayResponse::refused(relay::RelayRefusalCode::Busy, "relay is busy"),
        RelayResponse::version_refused(
            &relay::check_relay_version(relay::RELAY_PROTOCOL_VERSION + 1).unwrap_err(),
        ),
    ]
}

#[test]
fn a_relay_version_refusal_must_name_the_relay_window() {
    let named = relay::RelayResponse::version_refused(
        &relay::check_relay_version(relay::RELAY_PROTOCOL_VERSION + 1).unwrap_err(),
    );
    assert_eq!(named.validate(), Ok(()));
    let mut object = object_of(&named);
    assert!(object.remove("supported").is_some());
    let body = serde_json::to_vec(&object).unwrap();
    assert!(read_body::<relay::RelayResponse>(&body).is_err());
    let unnamed = relay::RelayResponse::refused(relay::RelayRefusalCode::Version, "old relay");
    assert!(unnamed.validate().is_err());
}

/// A frame type the harness reads: it validates, compares, and prints in assertion messages.
trait Harnessed: Frame + Clone + std::fmt::Debug + PartialEq {}

impl<T: Frame + Clone + std::fmt::Debug + PartialEq> Harnessed for T {}

thread_local! {
    /// One runtime per test thread, so the many reads of a pass do not each build one.
    static RUNTIME: tokio::runtime::Runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("test runtime");
}

/// Reads `frame` as a whole frame of type `T` from a byte slice, under the control bound.
fn read_bytes<T: Frame>(frame: &[u8]) -> Result<T, String> {
    RUNTIME.with(|runtime| runtime.block_on(read_frame(&mut &frame[..], MAX_CONTROL_BYTES)))
}

/// Frames `body` with its own length and reads it as `T`.
fn read_body<T: Frame>(body: &[u8]) -> Result<T, String> {
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(body);
    read_bytes(&frame)
}

/// Writes `message` as a frame and reads it back.
fn round_trip<T: Frame>(message: &T) -> Result<T, String> {
    RUNTIME.with(|runtime| {
        runtime.block_on(async {
            let mut frame = Vec::new();
            write_frame(&mut frame, message).await?;
            read_frame(&mut frame.as_slice(), MAX_CONTROL_BYTES).await
        })
    })
}

/// Asserts that an accepted frame decoded to a message that validates and that encodes back to
/// the same message.
fn assert_accepted_is_valid<T: Harnessed>(message: &T) {
    assert_eq!(message.validate(), Ok(()));
    let body = serde_json::to_vec(message).unwrap();
    assert_eq!(read_body::<T>(&body).as_ref(), Ok(message));
}

fn check_valid_and_round_trips<T: Harnessed>(messages: Vec<T>) {
    let refused: Vec<_> = messages
        .iter()
        .filter_map(|message| message.validate().err().map(|error| (message, error)))
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
    for message in messages {
        assert_eq!(round_trip(&message), Ok(message));
    }
}

#[test]
fn every_frame_is_valid_and_round_trips() {
    check_valid_and_round_trips(sync_messages());
    check_valid_and_round_trips(relay_requests());
    check_valid_and_round_trips(relay_responses());
    for message in sync_messages() {
        assert_eq!(frame_round_trip(&message), Ok(message));
    }
}

fn check_truncation_and_trailing<T: Harnessed>(messages: Vec<T>) {
    for message in messages {
        let body = serde_json::to_vec(&message).unwrap();
        for length in 0..body.len() {
            assert!(
                read_body::<T>(&body[..length]).is_err(),
                "{message:?} at {length}"
            );
        }
        for tail in [&b"{}"[..], b"0", b"x", b",", b"\0"] {
            let mut trailing = body.clone();
            trailing.extend_from_slice(tail);
            assert!(
                read_body::<T>(&trailing).is_err(),
                "{message:?} with {tail:?}"
            );
        }
        // The length prefix delimits a frame, so JSON whitespace after the value carries
        // nothing and is accepted as the JSON grammar allows.
        let mut spaced = body.clone();
        spaced.extend_from_slice(b" \n");
        assert_eq!(read_body::<T>(&spaced), Ok(message));
    }
}

#[test]
fn frames_refuse_truncation_at_every_length_and_trailing_values() {
    check_truncation_and_trailing(sync_messages());
    check_truncation_and_trailing(relay_requests());
    check_truncation_and_trailing(relay_responses());
}

#[test]
fn length_prefixes_out_of_bounds_are_refused_before_the_body_is_allocated() {
    let message = &sync_messages()[1];
    let body = serde_json::to_vec(message).unwrap();
    for length in [0, MAX_CONTROL_BYTES as u32 + 1, u32::MAX] {
        let mut frame = length.to_be_bytes().to_vec();
        frame.extend_from_slice(&body);
        let error = read_bytes::<ControlMessage>(&frame).unwrap_err();
        assert!(error.contains("has an invalid size"), "{length}: {error}");
    }
    // A prefix inside the bound that promises more than arrives is a read error.
    let mut short = (body.len() as u32 + 1).to_be_bytes().to_vec();
    short.extend_from_slice(&body);
    assert!(read_bytes::<ControlMessage>(&short).is_err());
    for length in 0..4 {
        let prefix = (body.len() as u32).to_be_bytes();
        assert!(read_bytes::<ControlMessage>(&prefix[..length]).is_err());
    }
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(&body);
    let limited = RUNTIME
        .with(|runtime| runtime.block_on(read_control_limited(&mut &frame[..], body.len() - 1)));
    assert!(limited.unwrap_err().contains("has an invalid size"));
}

/// The JSON object of `message` with its tag under `kind`.
fn object_of<T: Harnessed>(message: &T) -> serde_json::Map<String, Value> {
    match serde_json::to_value(message).unwrap() {
        Value::Object(object) => object,
        other => panic!("{message:?} encodes as {other}"),
    }
}

fn check_unknown_kinds_and_missing_fields<T: Harnessed>(messages: Vec<T>) {
    for message in messages {
        let object = object_of(&message);
        let kind = object["kind"].as_str().unwrap().to_string();
        for unknown in [format!("{kind}V2"), String::new(), kind.to_uppercase()] {
            let mut renamed = object.clone();
            renamed.insert("kind".to_string(), Value::String(unknown));
            assert!(read_body::<T>(&serde_json::to_vec(&renamed).unwrap()).is_err());
        }
        let mut no_kind = object.clone();
        no_kind.remove("kind");
        assert!(read_body::<T>(&serde_json::to_vec(&no_kind).unwrap()).is_err());
        let fields: Vec<String> = object
            .keys()
            .filter(|key| *key != "kind")
            .cloned()
            .collect();
        for field in fields {
            let mut missing = object.clone();
            missing.remove(&field);
            if let Ok(decoded) = read_body::<T>(&serde_json::to_vec(&missing).unwrap()) {
                // Only an optional field may be left out, and it decodes as absent.
                assert_accepted_is_valid(&decoded);
            }
        }
    }
}

#[test]
fn unknown_kinds_and_missing_fields_are_refused() {
    check_unknown_kinds_and_missing_fields(sync_messages());
    check_unknown_kinds_and_missing_fields(relay_requests());
    check_unknown_kinds_and_missing_fields(relay_responses());
}

/// A string value that marks where a hostile value's raw text goes in an encoded frame.
const HOSTILE_MARKER: &str = "hostile-value-marker";

/// Raw JSON text a hostile peer could send in place of any field. Some of it, such as an
/// overflowing float or a lone surrogate, is not a `Value`, so it is spliced in as text.
fn hostile_values() -> Vec<String> {
    let mut values: Vec<String> = [
        "null",
        "true",
        "-1",
        "0",
        "18446744073709551615",
        "18446744073709551616",
        "-9223372036854775809",
        "1e999",
        "0.5",
        "\"\"",
        "\"\\u0000\"",
        "\"\\ud800\"",
        "[]",
        "{}",
        "[null]",
        "[\"\"]",
    ]
    .iter()
    .map(|text| text.to_string())
    .collect();
    values.push(format!("\"{}\"", "f".repeat(70_000)));
    values.push(format!(
        "[{}]",
        vec![format!("\"{SPACE}\""); 5_000].join(",")
    ));
    values
}

fn check_hostile_values<T: Harnessed>(messages: Vec<T>) {
    let marker = format!("\"{HOSTILE_MARKER}\"");
    for message in messages {
        let object = object_of(&message);
        for field in object.keys().filter(|key| *key != "kind") {
            let mut changed = object.clone();
            changed.insert(field.clone(), Value::String(HOSTILE_MARKER.to_string()));
            let text = serde_json::to_string(&changed).unwrap();
            for hostile in hostile_values() {
                let body = text.replacen(&marker, &hostile, 1);
                if let Ok(decoded) = read_body::<T>(body.as_bytes()) {
                    assert_accepted_is_valid(&decoded);
                }
            }
        }
    }
}

#[test]
fn hostile_field_values_are_refused_or_validated() {
    check_hostile_values(sync_messages());
    check_hostile_values(relay_requests());
    check_hostile_values(relay_responses());
}

fn check_deep_nesting<T: Harnessed>(messages: Vec<T>) {
    let depth = 100_000;
    let nested = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    for message in messages {
        let text = serde_json::to_string(&message).unwrap();
        let deep = text.replacen("\"device-phone\"", &nested, 1);
        let deep = if deep == text {
            // An unknown field is otherwise ignored, so only the depth can refuse it.
            format!("{},\"extra\":{nested}}}", &text[..text.len() - 1])
        } else {
            deep
        };
        assert!(read_body::<T>(deep.as_bytes()).is_err(), "{message:?}");
    }
}

#[test]
fn deeply_nested_values_are_refused_without_exhausting_the_stack() {
    check_deep_nesting(sync_messages());
    check_deep_nesting(relay_requests());
    check_deep_nesting(relay_responses());
}

fn check_mutations<T: Harnessed>(messages: Vec<T>, random: &mut XorShift) {
    for message in messages {
        let body = serde_json::to_vec(&message).unwrap();
        for _ in 0..MUTATIONS_PER_MESSAGE {
            let mut mutated = body.clone();
            match random.below(4) {
                0 => {
                    let index = random.below(mutated.len());
                    mutated[index] ^= 1 << random.below(8);
                }
                1 => {
                    let index = random.below(mutated.len());
                    mutated[index] = REPLACEMENTS[random.below(REPLACEMENTS.len())];
                }
                2 => {
                    let index = random.below(mutated.len() + 1);
                    mutated.insert(index, INSERTIONS[random.below(INSERTIONS.len())]);
                }
                _ => {
                    let index = random.below(mutated.len());
                    mutated.remove(index);
                }
            }
            if let Ok(decoded) = read_body::<T>(&mutated) {
                assert_accepted_is_valid(&decoded);
            }
        }
    }
}

#[test]
fn mutated_frames_never_panic_and_never_skip_validation() {
    check_mutations(sync_messages(), &mut XorShift::new(0x4a0d_0001));
    check_mutations(relay_requests(), &mut XorShift::new(0x4a0d_0002));
    check_mutations(relay_responses(), &mut XorShift::new(0x4a0d_0003));
}

#[test]
fn a_served_frame_of_another_version_names_the_side_that_needs_an_update() {
    let message = sync_messages()
        .into_iter()
        .find(|message| object_of(message).contains_key("protocol_version"))
        .expect("a sync message with a protocol version");
    let read = |object: &serde_json::Map<String, Value>| {
        let body = serde_json::to_vec(object).unwrap();
        let mut frame = (body.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&body);
        RUNTIME.with(|runtime| {
            runtime.block_on(read_served_control(&mut &frame[..], MAX_CONTROL_BYTES))
        })
    };
    assert_eq!(read(&object_of(&message)), Ok(message.clone()));

    // A newer device may send a kind this build does not know; its version still tells.
    let mut newer = object_of(&message);
    newer.insert(
        "protocol_version".to_string(),
        Value::from(PROTOCOL_VERSION + 1),
    );
    newer.insert("kind".to_string(), Value::from("ArrivesInALaterVersion"));
    let error = read(&newer).unwrap_err();
    assert!(matches!(error, ControlReadError::Version(_)), "{error}");
    assert_eq!(
        error.code(),
        crate::protocol::anchor::SERVER_NEEDS_UPDATE_CODE
    );

    let mut older = object_of(&message);
    older.insert(
        "protocol_version".to_string(),
        Value::from(PROTOCOL_VERSION - 1),
    );
    let error = read(&older).unwrap_err();
    assert_eq!(
        error.code(),
        crate::protocol::anchor::DEVICE_NEEDS_UPDATE_CODE
    );
    assert!(
        error
            .to_string()
            .contains(&format!("version {} is not", PROTOCOL_VERSION - 1))
    );

    let mut unknown = object_of(&message);
    unknown.insert("kind".to_string(), Value::from("ArrivesInALaterVersion"));
    assert_eq!(read(&unknown).unwrap_err().code(), MALFORMED_CONTROL_CODE);
}

#[test]
fn a_version_refusal_is_read_from_the_error_text_of_the_answer() {
    use crate::protocol::anchor::{DEVICE_NEEDS_UPDATE_CODE, SERVER_NEEDS_UPDATE_CODE};
    use ganbaru_sync_contracts::OlderSide;
    assert_eq!(
        version_refusal(&format!("sync hello: {DEVICE_NEEDS_UPDATE_CODE}: too old")),
        Some(OlderSide::Local)
    );
    assert_eq!(
        version_refusal(&format!("{SERVER_NEEDS_UPDATE_CODE}: too old")),
        Some(OlderSide::Remote)
    );
    assert_eq!(
        version_refusal(&format!(
            "{MALFORMED_CONTROL_CODE}: device_needs_update later"
        )),
        None
    );
}
