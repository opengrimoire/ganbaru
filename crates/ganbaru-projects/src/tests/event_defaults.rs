use super::*;
use crate::event_defaults::{load_event_defaults, save_event_defaults};
use crate::structure_commands::delete_group;
use ganbaru_music::assignments::{
    MusicActivityPhase, MusicAssignmentBehavior, MusicAssignmentOwnerKind,
    MusicAssignmentProvenanceKind, MusicContextAssignmentDraft, MusicSoundscapeBehavior,
    load_assignments,
};

fn defaults(group_id: Option<&str>, name: Option<&str>) -> EventDefaultsSave {
    EventDefaultsSave {
        group_id: group_id.map(str::to_string),
        default_event_name: name.map(str::to_string),
        default_event_time_mode: "timed".to_string(),
        default_event_duration_minutes: Some(45),
        default_pomodoro_mode: "preset".to_string(),
        default_pomodoro_preset_key: Some("adaptive".to_string()),
        default_pomodoro_focus_minutes: None,
        default_pomodoro_short_break_minutes: None,
        default_pomodoro_long_break_minutes: None,
        default_pomodoro_long_break_after_focus_count: None,
        default_idle_settings_source: "global".to_string(),
        default_idle_pause_enabled: true,
        default_idle_threshold_minutes: 5,
        music_assignments: None,
        music_assignments_updated_at: None,
    }
}

fn paused_focus_music() -> Vec<MusicContextAssignmentDraft> {
    vec![MusicContextAssignmentDraft {
        phase: MusicActivityPhase::Focus,
        behavior: MusicAssignmentBehavior::PauseMusic,
        playlist_id: None,
        soundscape_preset_id: None,
        soundscape_behavior: MusicSoundscapeBehavior::Inherit,
        provenance_kind: MusicAssignmentProvenanceKind::Explicit,
        provenance_id: None,
    }]
}

async fn default_music_count(pool: &SqlitePool, owner_id: &str) -> usize {
    load_assignments(pool, MusicAssignmentOwnerKind::EventDefault, owner_id)
        .await
        .unwrap()
        .len()
}

#[test]
fn groups_and_events_without_a_project_keep_separate_defaults() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        assert!(load_event_defaults(&pool).await.unwrap().is_empty());

        save_event_defaults(&pool, defaults(Some("group-a"), Some("Class")))
            .await
            .unwrap();
        save_event_defaults(&pool, defaults(None, Some("Errand")))
            .await
            .unwrap();
        let replaced = save_event_defaults(&pool, defaults(Some("group-a"), Some("Lecture")))
            .await
            .unwrap();
        assert_eq!(replaced.event_defaults.len(), 1);

        let rows = load_event_defaults(&pool).await.unwrap();
        let names: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.default_event_name.as_deref()))
            .collect();
        assert_eq!(
            names,
            [("group-a", Some("Lecture")), ("no-project", Some("Errand"))]
        );
    });
}

#[test]
fn event_defaults_refuse_unknown_groups_the_reserved_id_and_invalid_values() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        assert_eq!(
            save_event_defaults(&pool, defaults(Some("group-missing"), None))
                .await
                .err()
                .as_deref(),
            Some("project group not found")
        );
        assert!(
            save_event_defaults(&pool, defaults(Some("no-project"), None))
                .await
                .is_err()
        );
        let mut endless = defaults(None, None);
        endless.default_event_duration_minutes = Some(0);
        assert!(save_event_defaults(&pool, endless).await.is_err());
        let mut unstamped = defaults(None, None);
        unstamped.music_assignments = Some(paused_focus_music());
        assert!(save_event_defaults(&pool, unstamped).await.is_err());
        assert!(load_event_defaults(&pool).await.unwrap().is_empty());
    });
}

#[test]
fn deleting_a_group_removes_its_defaults_and_music_and_nothing_else() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        for group_id in [Some("group-a"), None] {
            let mut save = defaults(group_id, None);
            save.music_assignments = Some(paused_focus_music());
            save.music_assignments_updated_at = Some(1_700_000_000_000);
            save_event_defaults(&pool, save).await.unwrap();
        }
        assert_eq!(default_music_count(&pool, "group-a").await, 1);

        delete_group(&pool, "group-a".to_string()).await.unwrap();

        assert_eq!(default_music_count(&pool, "group-a").await, 0);
        assert_eq!(default_music_count(&pool, "no-project").await, 1);
        let remaining: Vec<String> = sqlx::query_scalar("SELECT id FROM event_defaults")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(remaining, ["no-project"]);
    });
}
