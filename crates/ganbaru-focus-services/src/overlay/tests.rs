use super::*;

#[test]
fn native_completion_dismissal_requires_the_retained_generation_run_and_segment() {
    let mut scope = CompletionScope {
        vault_generation: 3,
        run_id: "run".into(),
        segment_id: "segment".into(),
    };
    assert!(scope.matches_retained(3, Some("run"), Some("segment")));
    assert!(!scope.matches_retained(4, Some("run"), Some("segment")));
    assert!(!scope.matches_retained(3, Some("other-run"), Some("segment")));
    assert!(!scope.matches_retained(3, Some("run"), Some("other-segment")));
    assert!(!scope.matches_retained(3, None, Some("segment")));
    assert!(!scope.matches_retained(3, Some("run"), None));
    scope.vault_generation = 0;
    assert!(!scope.matches_retained(0, Some("run"), Some("segment")));
    scope.vault_generation = 3;
    scope.segment_id.clear();
    assert!(!scope.matches_retained(3, Some("run"), Some("")));
    scope.segment_id = "x".repeat(129);
    assert!(!scope.matches_retained(3, Some("run"), Some(&scope.segment_id)));
}

#[test]
fn overlay_lifecycle_shut_down_is_terminal() {
    let mut lifecycle = OverlayLifecycle::<()>::Closed;
    assert!(lifecycle.close(false).is_none());
    assert!(matches!(lifecycle, OverlayLifecycle::Closed));
    assert!(lifecycle.session().is_none());

    assert!(lifecycle.close(true).is_none());
    assert!(matches!(lifecycle, OverlayLifecycle::ShutDown));
    assert!(lifecycle.close(false).is_none());
    assert!(matches!(lifecycle, OverlayLifecycle::ShutDown));
    assert!(lifecycle.session_mut().is_none());
}

#[test]
fn pomodoro_overlay_visual_states_have_expected_backgrounds() {
    assert_eq!(
        OverlayVisualState::from_id("idle")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0xA3,
            green: 0x37,
            blue: 0x28,
        }
    );
    assert_eq!(
        OverlayVisualState::from_id("break_countdown")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0x03,
            green: 0x5B,
            blue: 0x33,
        }
    );
    assert_eq!(
        OverlayVisualState::from_id("break_finished")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0xEE,
            green: 0xBA,
            blue: 0x04,
        }
    );
    assert_eq!(
        OverlayVisualState::from_id("event_finished")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0x0E,
            green: 0x74,
            blue: 0x90,
        }
    );
    assert_eq!(
        OverlayVisualState::from_id("day_complete")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0xEE,
            green: 0xBA,
            blue: 0x04,
        }
    );
    assert_eq!(
        OverlayVisualState::from_id("workweek_complete")
            .unwrap()
            .background_color(),
        OverlayColor {
            red: 0x1D,
            green: 0x4E,
            blue: 0xD8,
        }
    );
}

#[test]
fn pomodoro_completion_kinds_map_to_visual_states() {
    assert_eq!(
        completion_visual_state_from_kind("event").unwrap(),
        OverlayVisualState::EventFinished
    );
    assert_eq!(
        completion_visual_state_from_kind("day").unwrap(),
        OverlayVisualState::DayComplete
    );
    assert_eq!(
        completion_visual_state_from_kind("workweek").unwrap(),
        OverlayVisualState::WorkweekComplete
    );
    assert!(completion_visual_state_from_kind("unknown").is_err());
}

#[test]
fn break_end_esc_presses_accepts_supported_values_and_disabled() {
    assert_eq!(normalize_break_end_esc_presses(None), None);
    assert_eq!(normalize_break_end_esc_presses(Some(1)), Some(1));
    assert_eq!(normalize_break_end_esc_presses(Some(3)), Some(3));
    assert_eq!(normalize_break_end_esc_presses(Some(10)), Some(10));
    assert_eq!(normalize_break_end_esc_presses(Some(20)), Some(20));
    assert_eq!(normalize_break_end_esc_presses(Some(50)), Some(50));
    assert_eq!(normalize_break_end_esc_presses(Some(2)), Some(10));
}

#[test]
fn break_extension_limit_accepts_supported_values_and_disabled() {
    assert_eq!(normalize_break_extension_limit(None), None);
    assert_eq!(normalize_break_extension_limit(Some(1)), Some(1));
    assert_eq!(normalize_break_extension_limit(Some(3)), Some(3));
    assert_eq!(normalize_break_extension_limit(Some(5)), Some(5));
    assert_eq!(normalize_break_extension_limit(Some(10)), Some(10));
    assert_eq!(normalize_break_extension_limit(Some(15)), Some(15));
    assert_eq!(normalize_break_extension_limit(Some(2)), Some(3));
}
