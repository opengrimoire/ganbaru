//! Golden control frames freeze the JSON that the current sync network protocol writes, one message
//! per line. A mismatch means a kind or field was renamed, which a peer of the same protocol
//! version cannot read. Set `GANBARU_SYNC_NETWORK_BLESS_FIXTURES=1` only when bumping
//! [`PROTOCOL_VERSION`] or adding a message deliberately.

use super::*;
use std::path::PathBuf;

const BLESS_VARIABLE: &str = "GANBARU_SYNC_NETWORK_BLESS_FIXTURES";
const WRITER: &str = "101112131415161718191a1b1c1d1e1f";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/protocol/tests/control-frames.jsonl")
}

fn seq(seq: u64) -> SyncSeq {
    SyncSeq {
        writer: WRITER.to_string(),
        seq,
    }
}

/// One message of each shape the fixture covers: plain fields, optional fields, nested lists,
/// and a kind without fields.
fn golden_messages() -> Vec<ControlMessage> {
    vec![
        ControlMessage::SyncHello {
            protocol_version: PROTOCOL_VERSION,
            space_id: SPACE.to_string(),
            device_id: "device-phone".to_string(),
            manifest_version: 1,
            stored: vec![seq(4)],
            probe: None,
            listening: vec!["192.168.1.20:47100".to_string()],
            build: None,
        },
        ControlMessage::SyncPull {
            protocol_version: PROTOCOL_VERSION,
            space_id: SPACE.to_string(),
            device_id: "device-phone".to_string(),
            known: vec![seq(2)],
            max_bytes: 65_536,
        },
        ControlMessage::SyncOps {
            ops: vec!["R0JTTw".to_string()],
            more: false,
        },
        ControlMessage::SyncHashList {
            hashes: vec!["00".repeat(32)],
        },
        ControlMessage::ActivationComplete {
            protocol_version: PROTOCOL_VERSION,
            vault_id: "vault-1".to_string(),
            device_id: "device-phone".to_string(),
            transfer_id: "transfer-1".to_string(),
        },
        ControlMessage::ResumeAt { offset: 4096 },
        ControlMessage::ChatApprovalResolved,
        ControlMessage::AnchorCompanionStart {
            protocol_version: PROTOCOL_VERSION,
        },
        ControlMessage::AnchorCompanion {
            outcome: anchor::CompanionOutcome::Serves {
                port: 43_824,
                certificate_fingerprint: "ab".repeat(32),
            },
        },
        ControlMessage::AnchorCompanion {
            outcome: anchor::CompanionOutcome::Refused {
                reason: anchor::CompanionReason::PortTaken,
            },
        },
    ]
}

fn encoded_lines() -> String {
    golden_messages()
        .iter()
        .map(|message| serde_json::to_string(message).expect("encode control message") + "\n")
        .collect()
}

#[test]
fn control_frames_match_their_golden_encodings() {
    let encoded = encoded_lines();
    if std::env::var_os(BLESS_VARIABLE).is_some() {
        std::fs::write(fixture_path(), &encoded).expect("write control fixture");
    }
    let expected = std::fs::read_to_string(fixture_path()).expect("read control fixture");
    assert_eq!(encoded, expected, "control frame encoding changed");
}

#[test]
fn golden_control_frames_decode_to_the_same_messages() {
    let expected = std::fs::read_to_string(fixture_path()).expect("read control fixture");
    let decoded: Vec<ControlMessage> = expected
        .lines()
        .map(|line| serde_json::from_str(line).expect("decode control fixture"))
        .collect();
    assert_eq!(decoded, golden_messages());
    for message in &decoded {
        assert_eq!(message.validate(), Ok(()), "{message:?}");
    }
}

#[test]
fn retired_control_kinds_never_decode() {
    for kind in RETIRED_CONTROL_KINDS {
        let frame = format!(r#"{{"kind":"{kind}"}}"#);
        assert!(
            serde_json::from_str::<ControlMessage>(&frame).is_err(),
            "{kind}"
        );
    }
    for message in golden_messages() {
        let value = serde_json::to_value(&message).expect("encode control message");
        let kind = value["kind"].as_str().expect("tagged control message");
        assert!(!RETIRED_CONTROL_KINDS.contains(&kind), "{kind}");
    }
}
