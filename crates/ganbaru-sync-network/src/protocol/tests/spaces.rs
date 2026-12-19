//! The space handshake and the space id every other sync request names.

use super::*;

fn space_head(index: usize, digest: Option<&str>) -> SyncSpaceHead {
    SyncSpaceHead {
        space_id: format!("{index:032x}"),
        digest: digest.map(str::to_string),
    }
}

fn sync_spaces(spaces: Vec<SyncSpaceHead>) -> ControlMessage {
    ControlMessage::SyncSpaces {
        protocol_version: PROTOCOL_VERSION,
        device_id: "device-phone".to_string(),
        spaces,
    }
}

#[test]
fn space_handshake_round_trips_and_names_its_device_without_a_space() {
    let digest = "0f".repeat(SPACE_DIGEST_BYTES);
    let heads = vec![space_head(1, Some(&digest)), space_head(2, None)];
    let request = sync_spaces(heads.clone());
    assert_eq!(frame_round_trip(&request), Ok(request.clone()));
    assert_eq!(request.sync_device(), Some("device-phone"));
    assert_eq!(request.sync_peer(), None);
    assert!(!request.is_record_exchange());
    let answer = ControlMessage::SyncSpaceList { spaces: heads };
    assert_eq!(frame_round_trip(&answer), Ok(answer.clone()));
    assert_eq!(answer.sync_device(), None);
    // A device in no space names none, and is answered with none.
    assert_eq!(sync_spaces(Vec::new()).validate(), Ok(()));
    assert_eq!(
        ControlMessage::SyncSpaceList { spaces: Vec::new() }.validate(),
        Ok(())
    );
    let mut previous = sync_spaces(Vec::new());
    if let ControlMessage::SyncSpaces {
        protocol_version, ..
    } = &mut previous
    {
        *protocol_version -= 1;
    }
    assert_eq!(
        previous.validate(),
        Err(format!(
            "sync network protocol version {} is not {PROTOCOL_VERSION}; the other side needs an update",
            PROTOCOL_VERSION - 1
        ))
    );
}

#[test]
fn space_handshake_refuses_oversized_repeated_and_malformed_lists() {
    let full: Vec<_> = (0..MAX_SYNC_SPACES)
        .map(|index| space_head(index, None))
        .collect();
    assert_eq!(sync_spaces(full.clone()).validate(), Ok(()));
    let mut oversized = full;
    oversized.push(space_head(MAX_SYNC_SPACES, None));
    for message in [
        sync_spaces(oversized.clone()),
        ControlMessage::SyncSpaceList { spaces: oversized },
    ] {
        assert_eq!(
            message.validate(),
            Err("sync space list is too long".to_string())
        );
    }
    for unordered in [
        vec![space_head(2, None), space_head(1, None)],
        vec![space_head(1, None), space_head(1, None)],
    ] {
        assert_eq!(
            sync_spaces(unordered).validate(),
            Err("sync space list is not in ascending order".to_string())
        );
    }
    for space_id in [
        String::new(),
        "0".repeat(31),
        "0".repeat(33),
        "A".repeat(32),
        "g".repeat(32),
        "vault-abcdefghijklmnopqrstuv".to_string(),
    ] {
        let head = SyncSpaceHead {
            space_id,
            digest: None,
        };
        assert_eq!(
            sync_spaces(vec![head]).validate(),
            Err("sync space id is invalid".to_string())
        );
    }
    for digest in [
        String::new(),
        "0".repeat(SPACE_DIGEST_BYTES * 2 - 1),
        "0".repeat(SPACE_DIGEST_BYTES * 2 + 1),
        "F".repeat(SPACE_DIGEST_BYTES * 2),
    ] {
        assert_eq!(
            sync_spaces(vec![space_head(1, Some(&digest))]).validate(),
            Err("sync space digest is invalid".to_string())
        );
    }
}

#[test]
fn sync_requests_refuse_a_space_that_is_not_a_space_id() {
    let hello = |space_id: &str| ControlMessage::SyncHello {
        protocol_version: PROTOCOL_VERSION,
        space_id: space_id.to_string(),
        device_id: "device-phone".to_string(),
        manifest_version: 1,
        stored: Vec::new(),
        probe: None,
        listening: Vec::new(),
        build: None,
    };
    assert_eq!(hello(SPACE).validate(), Ok(()));
    assert_eq!(hello(SPACE).sync_peer(), Some((SPACE, "device-phone")));
    assert_eq!(hello(SPACE).sync_device(), Some("device-phone"));
    let uppercase = SPACE.to_uppercase();
    for space_id in ["", "vault-1", &SPACE[1..], uppercase.as_str()] {
        assert_eq!(
            hello(space_id).validate(),
            Err("sync space id is invalid".to_string())
        );
    }
}

#[test]
fn space_handshake_frames_refuse_truncation_and_trailing_bytes() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("test runtime");
    let request = sync_spaces(vec![space_head(1, None)]);
    let body = serde_json::to_vec(&request).expect("encode handshake");
    let read = |body: &[u8]| {
        runtime.block_on(async {
            let mut frame = Vec::new();
            frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
            frame.extend_from_slice(body);
            read_control(&mut frame.as_slice()).await
        })
    };
    assert_eq!(read(&body), Ok(request));
    let mut trailing = body.clone();
    trailing.extend_from_slice(b"{}");
    assert!(read(&trailing).is_err());
    for length in 1..body.len() {
        assert!(read(&body[..length]).is_err(), "length {length}");
    }
}
