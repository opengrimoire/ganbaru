use super::shortcut_watcher::watched_record;
use super::*;
use std::path::PathBuf;

#[test]
fn overlay_state_starts_closed_and_reports_shutdown() {
    let overlays = PomodoroOverlayState::default();
    assert!(!overlays.is_active());
    assert!(!overlays.is_shut_down());
    overlays.lock_state().close(true);
    assert!(!overlays.is_active());
    assert!(overlays.is_shut_down());
}

#[test]
fn watcher_accepts_only_an_absolute_restore_record_path() {
    let record = "/home/user/.config/ganbaru/gnome-shortcuts-restore.json";
    assert_eq!(watched_record(record.into()), Some(PathBuf::from(record)));
    assert_eq!(watched_record("gnome-shortcuts-restore.json".into()), None);
    assert_eq!(watched_record("/home/user/.config/other.json".into()), None);
    assert_eq!(watched_record("".into()), None);
}
