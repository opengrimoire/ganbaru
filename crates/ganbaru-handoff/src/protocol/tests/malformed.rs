//! Malformed sync control frames: truncation at every length, trailing values, oversized and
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
    ]
}

/// Reads `frame` as a whole control frame from a byte slice.
fn read_bytes(frame: &[u8]) -> Result<ControlMessage, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("test runtime");
    runtime.block_on(async { read_control(&mut &frame[..]).await })
}

/// Frames `body` with its own length and reads it.
fn read_body(body: &[u8]) -> Result<ControlMessage, String> {
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(body);
    read_bytes(&frame)
}

/// Asserts that an accepted frame decoded to a message that validates and that encodes back to
/// the same message.
fn assert_accepted_is_valid(message: &ControlMessage) {
    assert_eq!(message.validate(), Ok(()));
    let body = serde_json::to_vec(message).unwrap();
    assert_eq!(read_body(&body).as_ref(), Ok(message));
}

#[test]
fn every_sync_message_is_valid_and_round_trips() {
    let refused: Vec<_> = sync_messages()
        .into_iter()
        .filter_map(|message| message.validate().err().map(|error| (message, error)))
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
    for message in sync_messages() {
        assert_eq!(frame_round_trip(&message), Ok(message));
    }
}

#[test]
fn sync_frames_refuse_truncation_at_every_length_and_trailing_values() {
    for message in sync_messages() {
        let body = serde_json::to_vec(&message).unwrap();
        for length in 0..body.len() {
            assert!(
                read_body(&body[..length]).is_err(),
                "{message:?} at {length}"
            );
        }
        for tail in [&b"{}"[..], b"0", b"x", b",", b"\0"] {
            let mut trailing = body.clone();
            trailing.extend_from_slice(tail);
            assert!(read_body(&trailing).is_err(), "{message:?} with {tail:?}");
        }
        // The length prefix delimits a frame, so JSON whitespace after the value carries
        // nothing and is accepted as the JSON grammar allows.
        let mut spaced = body.clone();
        spaced.extend_from_slice(b" \n");
        assert_eq!(read_body(&spaced), Ok(message));
    }
}

#[test]
fn length_prefixes_out_of_bounds_are_refused_before_the_body_is_allocated() {
    let message = &sync_messages()[1];
    let body = serde_json::to_vec(message).unwrap();
    for length in [0, MAX_CONTROL_BYTES as u32 + 1, u32::MAX] {
        let mut frame = length.to_be_bytes().to_vec();
        frame.extend_from_slice(&body);
        let error = read_bytes(&frame).unwrap_err();
        assert!(error.contains("has an invalid size"), "{length}: {error}");
    }
    // A prefix inside the bound that promises more than arrives is a read error.
    let mut short = (body.len() as u32 + 1).to_be_bytes().to_vec();
    short.extend_from_slice(&body);
    assert!(read_bytes(&short).is_err());
    for length in 0..4 {
        assert!(read_bytes(&(body.len() as u32).to_be_bytes()[..length]).is_err());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("test runtime");
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(&body);
    let limited = runtime.block_on(read_control_limited(&mut &frame[..], body.len() - 1));
    assert!(limited.unwrap_err().contains("has an invalid size"));
}

#[test]
fn unknown_kinds_and_missing_fields_are_refused() {
    for message in sync_messages() {
        let mut value = serde_json::to_value(&message).unwrap();
        let object = value.as_object_mut().unwrap();
        let kind = object["kind"].as_str().unwrap().to_string();
        for unknown in [format!("{kind}V2"), String::new(), kind.to_uppercase()] {
            let mut renamed = object.clone();
            renamed.insert("kind".to_string(), Value::String(unknown));
            assert!(read_body(&serde_json::to_vec(&renamed).unwrap()).is_err());
        }
        let mut no_kind = object.clone();
        no_kind.remove("kind");
        assert!(read_body(&serde_json::to_vec(&no_kind).unwrap()).is_err());
        let fields: Vec<String> = object
            .keys()
            .filter(|key| *key != "kind")
            .cloned()
            .collect();
        for field in fields {
            let mut missing = object.clone();
            missing.remove(&field);
            if let Ok(decoded) = read_body(&serde_json::to_vec(&missing).unwrap()) {
                // Only an optional field may be left out, and it decodes as absent.
                assert_accepted_is_valid(&decoded);
            }
        }
    }
}

/// Field values a hostile peer could send in place of any field.
fn hostile_values() -> Vec<Value> {
    let mut values: Vec<Value> = [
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
    .map(|text| serde_json::from_str(text).unwrap_or(Value::Null))
    .collect();
    values.push(Value::String("f".repeat(70_000)));
    values.push(Value::Array(vec![Value::String(SPACE.to_string()); 5_000]));
    values
}

#[test]
fn hostile_field_values_are_refused_or_validated() {
    for message in sync_messages() {
        let value = serde_json::to_value(&message).unwrap();
        let object = value.as_object().unwrap();
        for field in object.keys().filter(|key| *key != "kind") {
            for hostile in hostile_values() {
                let mut changed = object.clone();
                changed.insert(field.clone(), hostile);
                if let Ok(decoded) = read_body(&serde_json::to_vec(&changed).unwrap()) {
                    assert_accepted_is_valid(&decoded);
                }
            }
        }
    }
}

#[test]
fn deeply_nested_values_are_refused_without_exhausting_the_stack() {
    for message in sync_messages() {
        let body = serde_json::to_vec(&message).unwrap();
        let text = String::from_utf8(body).unwrap();
        let depth = 100_000;
        let nested = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let deep = text.replacen("\"device-phone\"", &nested, 1);
        let deep = if deep == text {
            format!("{}\"{}\":{nested}}}", &text[..text.len() - 1], "extra")
        } else {
            deep
        };
        assert!(read_body(deep.as_bytes()).is_err());
    }
}

#[test]
fn mutated_sync_frames_never_panic_and_never_skip_validation() {
    let mut random = XorShift::new(0x4a0d_0001);
    for message in sync_messages() {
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
            if let Ok(decoded) = read_body(&mutated) {
                assert_accepted_is_valid(&decoded);
            }
        }
    }
}
