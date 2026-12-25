use super::*;
use serde_json::{Value, json};

fn parse<M: Message>(value: Value) -> Result<M, ProtocolError> {
    M::parse(value.to_string().as_bytes())
}

fn state(changes: Value) -> Value {
    let mut value = json!({
        "type": "state", "session": "music-1", "generation": 3, "sequence": 9,
        "videoId": "dQw4w9WgXcQ", "status": "playing", "positionMs": 1_000,
        "durationMs": null, "title": "Song", "channel": null, "ad": false,
    });
    for (key, change) in changes.as_object().unwrap() {
        value[key] = change.clone();
    }
    value
}

#[test]
fn messages_keep_their_exact_wire_shape() {
    let load = Command::Load {
        session: "music-1".into(),
        generation: 2,
        video_id: VideoId::try_from("dQw4w9WgXcQ".to_string()).unwrap(),
        position_ms: 5,
        autoplay: true,
        volume: 0.5,
        muted: false,
        rate: 1.0,
    };
    assert_eq!(
        serde_json::from_slice::<Value>(&load.to_line().unwrap()).unwrap(),
        json!({
            "type": "load", "session": "music-1", "generation": 2, "videoId": "dQw4w9WgXcQ",
            "positionMs": 5, "autoplay": true, "volume": 0.5, "muted": false, "rate": 1.0,
        })
    );
    let read = Command::ReadPlaylist {
        request_id: 4,
        playlist_id: PlaylistId::try_from("PL_a-1".to_string()).unwrap(),
    };
    assert_eq!(
        serde_json::from_slice::<Value>(&read.to_json().unwrap()).unwrap(),
        json!({"type": "read_playlist", "requestId": 4, "playlistId": "PL_a-1"})
    );
    for (answer, wire) in [
        (ConnectAnswer::Welcome, json!({"type": "welcome"})),
        (
            ConnectAnswer::Rejected {
                reason: Rejection::Busy,
            },
            json!({"type": "rejected", "reason": "busy"}),
        ),
        (
            ConnectAnswer::PlayerUnavailable,
            json!({"type": "player_unavailable"}),
        ),
    ] {
        assert_eq!(serde_json::to_value(answer).unwrap(), wire);
    }
    let ConnectRequest::PlayerConnect {
        protocol,
        extension_version,
    } = parse(json!({"type": "player_connect", "protocol": 1, "extensionVersion": "0.1.5"}))
        .unwrap();
    assert_eq!((protocol, extension_version.as_str()), (1, "0.1.5"));
}

#[test]
fn every_report_of_the_contract_parses() {
    for report in [
        state(json!({})),
        state(json!({"status": "unavailable", "ad": true, "durationMs": 7})),
        state(json!({"status": "refused"})),
        json!({"type": "attention", "session": "s", "generation": 1, "reason": "hidden"}),
        json!({"type": "attention", "session": "s", "generation": 1, "reason": "click"}),
        json!({"type": "attention", "session": "s", "generation": 1, "reason": "access"}),
        json!({"type": "closed", "session": "s", "generation": 1}),
        json!({"type": "resumed", "session": "s", "generation": 1}),
        json!({"type": "playlist", "requestId": 1, "title": null, "total": null, "videos": [
            {"videoId": "dQw4w9WgXcQ", "title": null, "channel": "C", "durationMs": 1}
        ]}),
        json!({"type": "playlist_failed", "requestId": 1, "reason": "access"}),
        json!({"type": "playlist_failed", "requestId": 1, "reason": "not_found"}),
    ] {
        parse::<Report>(report.clone()).unwrap_or_else(|error| panic!("{report}: {error}"));
    }
}

#[test]
fn unknown_shapes_and_fields_out_of_range_are_refused() {
    let video = json!({"videoId": "dQw4w9WgXcQ"});
    for report in [
        json!({"type": "hello"}),
        json!({"type": "closed", "session": "s", "generation": 1, "extra": true}),
        state(json!({"videoId": "short"})),
        state(json!({"videoId": "dQw4w9WgXc/"})),
        state(json!({"positionMs": -1})),
        state(json!({"positionMs": 1.5})),
        state(json!({"sequence": 1_u64 << 53})),
        state(json!({"title": "x".repeat(501)})),
        state(json!({"status": "buffering"})),
        state(json!({"session": ""})),
        state(json!({"session": "a b"})),
        json!({"type": "playlist", "requestId": 1, "title": null, "total": 201,
            "videos": vec![video; 201]}),
    ] {
        assert!(parse::<Report>(report.clone()).is_err(), "{report}");
    }
    for command in [
        json!({"type": "settings", "session": "s", "generation": 1, "volume": 1.1, "muted": false, "rate": 1.0}),
        json!({"type": "settings", "session": "s", "generation": 1, "volume": 1.0, "muted": false, "rate": 0.2}),
        json!({"type": "read_playlist", "requestId": 1, "playlistId": "P"}),
    ] {
        assert!(parse::<Command>(command.clone()).is_err(), "{command}");
    }
}

#[test]
fn text_is_measured_the_way_the_extension_cuts_it() {
    // One such character takes two of the units that JavaScript counts.
    assert!(PageText::try_from("🎵".repeat(250)).is_ok());
    assert!(PageText::try_from("🎵".repeat(251)).is_err());
}

#[test]
fn an_invalid_message_is_never_written() {
    let settings = Command::Settings {
        session: "s".into(),
        generation: 1,
        volume: f64::NAN,
        muted: false,
        rate: 1.0,
    };
    assert_eq!(settings.to_line(), Err(ProtocolError::OutOfRange("volume")));
}

#[test]
fn the_token_stays_out_of_debug_text_and_compares_whole() {
    let token = Token::random().unwrap();
    assert_ne!(token, Token::random().unwrap());
    assert_eq!(token, token.clone());
    let secret = String::from(token.clone());
    let hello = Hello::Hello {
        token,
        protocol: PROTOCOL,
        extension_version: "0.1.5".into(),
    };
    assert!(!format!("{hello:?}").contains(&secret));
    assert!(
        String::from_utf8(hello.to_line().unwrap())
            .unwrap()
            .contains(&secret)
    );
}

#[test]
fn lines_are_split_across_reads_and_bounded() {
    let mut buffer = LineBuffer::for_message::<Command>();
    buffer.extend(b"one\ntw");
    assert_eq!(buffer.next_line(), Ok(Some(b"one".to_vec())));
    assert_eq!(buffer.next_line(), Ok(None));
    buffer.extend(b"o\n\n");
    assert_eq!(buffer.next_line(), Ok(Some(b"two".to_vec())));
    assert_eq!(buffer.next_line(), Ok(Some(Vec::new())));
    buffer.extend(&vec![b'x'; MAX_EXTENSION_MESSAGE_BYTES]);
    assert_eq!(buffer.next_line(), Ok(None));
    buffer.extend(b"x");
    assert_eq!(buffer.next_line(), Err(ProtocolError::TooLarge));
}
