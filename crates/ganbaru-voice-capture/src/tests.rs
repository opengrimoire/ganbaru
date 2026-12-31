use super::*;

fn candidate(id: &str, pulse: bool, monitor: bool, is_default: bool) -> DeviceCandidate {
    DeviceCandidate {
        pulse,
        monitor,
        id: id.to_owned(),
        label: format!("{id} label"),
        is_default,
    }
}

fn input(id: &str, is_default: bool) -> VoiceInput {
    VoiceInput {
        id: id.to_owned(),
        label: id.to_owned(),
        is_default,
    }
}

#[test]
fn pulse_microphones_replace_their_pipewire_duplicates() {
    let candidates = [
        candidate("alsa_input.analog", false, false, false),
        candidate("alsa_input.analog", true, false, false),
        candidate("bluez_input.headset", true, false, false),
    ];
    assert_eq!(select_inputs(&candidates), vec![1, 2]);
}

#[test]
fn other_providers_are_offered_when_pulse_lists_no_microphone() {
    let candidates = [
        candidate("alsa_output.analog.monitor", true, true, false),
        candidate("alsa_input.analog", false, false, false),
    ];
    assert_eq!(select_inputs(&candidates), vec![1]);
}

#[test]
fn speaker_monitors_and_repeated_ids_are_not_offered() {
    let candidates = [
        candidate("mic", true, false, false),
        candidate("speaker.monitor", true, true, true),
        candidate("mic", true, false, false),
    ];
    assert_eq!(select_inputs(&candidates), vec![0]);
}

#[test]
fn the_default_microphone_comes_first_and_the_rest_keep_their_order() {
    let candidates = [
        candidate("usb", true, false, false),
        candidate("headset", true, false, false),
        candidate("built-in", true, false, true),
    ];
    assert_eq!(select_inputs(&candidates), vec![2, 0, 1]);
}

#[test]
fn a_requested_microphone_wins_while_it_exists() {
    let inputs = [input("built-in", true), input("usb", false)];
    assert_eq!(resolve_input(&inputs, Some("usb")), Some(1));
    assert_eq!(resolve_input(&inputs, Some("unplugged")), Some(0));
    assert_eq!(resolve_input(&inputs, None), Some(0));
}

#[test]
fn without_a_default_the_first_microphone_records() {
    let inputs = [input("usb", false), input("headset", false)];
    assert_eq!(resolve_input(&inputs, None), Some(0));
    assert_eq!(resolve_input(&[], Some("usb")), None);
}

#[test]
fn device_ids_prefer_server_names_over_labels() {
    assert_eq!(
        device_id(Some("alsa_input.x"), Some("node"), "Mic"),
        "alsa_input.x"
    );
    assert_eq!(device_id(Some("  "), Some("node"), "Mic"), "node");
    assert_eq!(device_id(None, None, "Mic"), "Mic");
}

#[test]
fn rms_level_measures_full_scale_and_silence() {
    assert_eq!(rms_level([]), 0.0);
    assert_eq!(rms_level([0, 0, 0]), 0.0);
    assert!((rms_level([i16::MIN, i16::MIN]) - 1.0).abs() < f32::EPSILON);
    let half = rms_level([16_384, -16_384]);
    assert!((half - 0.5).abs() < 1e-6, "{half}");
}

#[test]
fn capture_events_serialize_for_the_webview() {
    let level = serde_json::to_value(CaptureEvent::Level {
        level: 0.5,
        bytes: 42,
    })
    .expect("serializes");
    assert_eq!(
        level,
        serde_json::json!({ "kind": "level", "level": 0.5, "bytes": 42 })
    );
    let failed = serde_json::to_value(CaptureEvent::Failed).expect("serializes");
    assert_eq!(failed, serde_json::json!({ "kind": "failed" }));
    let input = serde_json::to_value(input("usb", true)).expect("serializes");
    assert_eq!(
        input,
        serde_json::json!({ "id": "usb", "label": "usb", "isDefault": true })
    );
}

#[test]
fn a_browser_name_finds_the_microphone_of_windows() {
    let inputs = [
        input("Microphone (USB Audio)", false),
        input("Microphone (USB Audio) 2", false),
        input("Headset (Buds)", true),
    ];
    let find = |name| input_named(&inputs, name);
    assert_eq!(find("Headset (Buds)"), Some(2));
    assert_eq!(find("Microphone (USB Audio) (046d:0825)"), Some(0));
    assert_eq!(find("Microphone (USB Audio) 2"), Some(1));
    assert_eq!(find("Microphone (USB Audio) 3"), None);
    assert_eq!(find("Microphone"), None);
}

#[test]
fn a_refused_permission_differs_from_other_errors() {
    assert!(is_access_denied("Access is denied. (0x80070005)"));
    assert!(!is_access_denied("The device is in use. (0x8889000A)"));
}
