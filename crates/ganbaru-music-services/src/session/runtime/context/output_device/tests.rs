use super::super::test_pool;
use super::*;
use ganbaru_music::assignments::MusicAssignmentBehavior as Behavior;

const DESKTOP: Option<MusicOutputDevice> = Some(MusicOutputDevice::Desktop);
const PHONE: Option<MusicOutputDevice> = Some(MusicOutputDevice::Mobile);
const BEHAVIORS: [Behavior; 5] = [
    Behavior::Inherit,
    Behavior::PlayAutomatically,
    Behavior::PrepareSilently,
    Behavior::PauseMusic,
    Behavior::KeepCurrentMusic,
];

#[test]
fn the_chosen_device_applies_every_assignment() {
    for (local, chosen) in [
        (DESKTOP, MusicOutputDevice::Desktop),
        (PHONE, MusicOutputDevice::Mobile),
    ] {
        for behavior in BEHAVIORS {
            for playing in [false, true] {
                assert_eq!(
                    admit_output(local, chosen, behavior, playing),
                    OutputAdmission::Apply
                );
            }
        }
    }
}

#[test]
fn another_device_only_selects_a_playlist_and_only_while_it_plays_nothing() {
    for (local, chosen) in [
        (DESKTOP, MusicOutputDevice::Mobile),
        (PHONE, MusicOutputDevice::Desktop),
        (None, MusicOutputDevice::Desktop),
        (None, MusicOutputDevice::Mobile),
    ] {
        for behavior in BEHAVIORS {
            let selects = matches!(
                behavior,
                Behavior::PlayAutomatically | Behavior::PrepareSilently
            );
            assert_eq!(
                admit_output(local, chosen, behavior, false),
                if selects {
                    OutputAdmission::SelectOnly
                } else {
                    OutputAdmission::LeaveAlone
                },
                "{behavior:?}"
            );
            assert_eq!(
                admit_output(local, chosen, behavior, true),
                OutputAdmission::LeaveAlone,
                "{behavior:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_event_without_a_choice_plays_on_a_desktop() {
    let pool = test_pool().await;
    sqlx::query(
        "INSERT INTO calendar_events(id, start_time, end_time, music_output_device) VALUES
         ('unset', '2026-10-04T10:00:00Z', '2026-10-04T11:00:00Z', NULL),
         ('desktop', '2026-10-04T10:00:00Z', '2026-10-04T11:00:00Z', 'desktop'),
         ('phone', '2026-10-04T10:00:00Z', '2026-10-04T11:00:00Z', 'mobile')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    for (event, expected) in [
        ("unset", MusicOutputDevice::Desktop),
        ("missing", MusicOutputDevice::Desktop),
        ("desktop", MusicOutputDevice::Desktop),
        ("phone", MusicOutputDevice::Mobile),
    ] {
        assert_eq!(
            event_output_device(&mut connection, event).await.unwrap(),
            expected,
            "{event}"
        );
    }
}

#[tokio::test]
async fn a_selected_playlist_on_another_device_drops_the_soundscape() {
    let pool = test_pool().await;
    let mut connection = pool.acquire().await.unwrap();
    let assignment = || AssignmentRow {
        source: "event-override".into(),
        behavior: "play-automatically".into(),
        playlist_id: Some("playlist".into()),
        soundscape_behavior: "play-selected".into(),
        soundscape_preset_id: Some("rain".into()),
    };
    let selected = admit_assignment(&mut connection, "event", assignment(), PHONE, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(selected.behavior, "prepare-silently");
    assert_eq!(selected.playlist_id.as_deref(), Some("playlist"));
    assert_eq!(selected.soundscape_behavior, "inherit");
    assert_eq!(selected.soundscape_preset_id, None);

    let kept = admit_assignment(&mut connection, "event", assignment(), DESKTOP, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.behavior, "play-automatically");
    assert_eq!(kept.soundscape_preset_id.as_deref(), Some("rain"));
}
