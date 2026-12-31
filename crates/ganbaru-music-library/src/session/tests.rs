use super::models::*;
use super::policy::*;
use crate::{MusicItemAvailability, MusicListeningOutcome, MusicRepeatMode, MusicWeight};
use std::sync::Arc;

fn entry(index: usize) -> SessionQueueEntry {
    SessionQueueEntry {
        item_id: Some(format!("item-{index}")),
        membership_id: Some(format!("member-{index}")),
        source: SessionSource {
            kind: SourceKind::LocalFile,
            identity: format!("local:{index}"),
            original_input: String::new(),
            title: format!("Track {index}"),
            artist: None,
            album: None,
            path: Some(format!("/music/{index}.flac")),
            artwork_path: None,
            video_id: None,
            track_id: None,
            image_id: None,
            start_ms: None,
            end_ms: None,
        },
        backend: SessionBackend::NativeAudio,
        availability: MusicItemAvailability::Available,
        enabled: true,
        weight: MusicWeight::Normal,
        snoozed_until: None,
        snoozed_indefinitely: false,
        bound: true,
        phase_allowed: true,
        skip_ranges: Vec::new(),
        volume: None,
        rate: None,
    }
}

fn session(count: usize) -> SessionPolicy {
    let mut session = SessionPolicy::new("session".to_string(), 17);
    session.queue = Arc::new((0..count).map(entry).collect());
    session.order = PlaybackOrder::InOrder;
    session
}

#[cfg(desktop)]
#[test]
fn native_music_activation_failure_does_not_interrupt_playback_or_automatic_queue_progress() {
    for error in [
        super::policy::ContextFailure::Calendar("Calendar snapshot unavailable".into()),
        super::policy::ContextFailure::Soundscape("Background source unavailable".into()),
    ] {
        let mut state = session(2);
        state.initial(None, None, true, 100);
        state.apply(observe(&state, 1, SessionStatus::Playing, 10), 110);
        state.context_error = Some(error);
        let snapshot = state.projection(false, 111);
        assert_eq!(snapshot.status, SessionStatus::Playing);
        assert!(snapshot.error.is_some());
        let transition = state.apply(observe(&state, 2, SessionStatus::Ended, 100), 120);
        assert_eq!(state.current, Some(1));
        assert!(
            transition
                .effects
                .iter()
                .any(|effect| matches!(effect, SessionEffect::Load { autoplay: true, .. }))
        );
        assert!(state.projection(false, 121).error.is_some());
    }
}

fn observe(
    session: &SessionPolicy,
    sequence: u64,
    status: SessionStatus,
    position_ms: u64,
) -> SessionIntent {
    SessionIntent::Observe {
        observation: SessionObservation {
            session_id: session.session_id.clone(),
            generation: session.generation,
            sequence,
            source_identity: session.current_entry().unwrap().source.identity.clone(),
            status,
            position_ms,
            duration_ms: Some(60_000),
            error: None,
            ad: false,
        },
    }
}

#[test]
fn unknown_android_interruption_reasons_are_rejected_before_session_mutation() {
    let known: AndroidInterruption = serde_json::from_str("\"source-resolution-timeout\"").unwrap();
    assert!(known.message().contains("document resolution"));
    for value in [
        "\"service_stopped\"",
        "\"\"",
        "\"source-failed\"",
        "null",
        "{}",
        "1",
    ] {
        assert!(
            serde_json::from_str::<AndroidInterruption>(value).is_err(),
            "{value}"
        );
    }
}

#[test]
fn late_playing_observations_cannot_reverse_pause_or_open_a_silent_selection() {
    for initially_playing in [true, false] {
        let mut state = session(2);
        state.initial(Some("item-0"), None, initially_playing, 100);
        if initially_playing {
            state.apply(SessionIntent::Pause, 200);
        }
        let manual_revision = state.manual_revision;
        let transition = state.apply(observe(&state, 1, SessionStatus::Playing, 1000), 300);
        assert_eq!(state.status, SessionStatus::Paused);
        assert!(!state.autoplay_requested);
        assert!(transition.listening.is_empty());
        assert_eq!(
            transition.effects,
            vec![SessionEffect::Pause {
                generation: state.generation
            }]
        );
        assert_eq!(state.manual_revision, manual_revision);
    }
}

#[test]
fn late_completion_or_source_failure_prepares_the_next_item_without_reversing_pause() {
    for status in [SessionStatus::Ended, SessionStatus::Error] {
        let mut state = session(2);
        state.initial(Some("item-0"), None, true, 100);
        state.apply(observe(&state, 1, SessionStatus::Playing, 0), 150);
        state.apply(SessionIntent::Pause, 200);
        let transition = state.apply(observe(&state, 2, status, 60_000), 300);
        assert_eq!(state.current, Some(1));
        assert!(!state.autoplay_requested);
        assert_eq!(state.status, SessionStatus::Ready);
        assert!(matches!(
            transition.effects.as_slice(),
            [SessionEffect::Load {
                autoplay: false,
                ..
            }]
        ));
        assert_eq!(transition.listening.len(), 1);
        assert_eq!(
            transition.listening[0].outcome,
            if status == SessionStatus::Ended {
                MusicListeningOutcome::Completed
            } else {
                MusicListeningOutcome::Skipped
            }
        );
        let explicit = state.apply(SessionIntent::Play, 400);
        assert!(state.autoplay_requested);
        assert!(matches!(
            explicit.effects.as_slice(),
            [SessionEffect::Play { .. }]
        ));
    }
}

#[test]
fn native_music_repeat_one_applies_to_automatic_end_but_not_explicit_next() {
    let mut state = session(3);
    state.repeat_mode = MusicRepeatMode::One;
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 0), 100);
    let ended = state.apply(observe(&state, 2, SessionStatus::Ended, 60_000), 200);
    assert_eq!(state.current, Some(0));
    assert_eq!(ended.listening[0].outcome, MusicListeningOutcome::Completed);
    state.apply(SessionIntent::Next, 300);
    assert_eq!(state.current, Some(1));
}

#[test]
fn native_music_ignores_late_source_session_and_sequence_observations() {
    let mut state = session(2);
    state.initial(Some("item-0"), None, true, 100);
    let stale = observe(&state, 10, SessionStatus::Ended, 60_000);
    state.apply(SessionIntent::Next, 200);
    assert!(!state.apply(stale, 300).changed);
    state.apply(observe(&state, 4, SessionStatus::Playing, 1_000), 400);
    assert!(
        !state
            .apply(observe(&state, 3, SessionStatus::Paused, 0), 500)
            .changed
    );
    assert_eq!(state.position_ms, 1_000);
}

#[test]
fn native_service_loss_keeps_the_selection_without_skipping_or_changing_manual_ownership() {
    let mut state = session(3);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 12_000), 200);
    state.manual_revision = 4;
    let old = state.clone();
    let lost = state.interrupt_backend();
    assert_eq!(state.current, old.current);
    assert_eq!(state.position_ms, 12_000);
    assert_eq!(state.manual_revision, 4);
    assert_eq!(state.status, SessionStatus::Paused);
    assert_eq!(state.issue, Some(SessionIssue::Interrupted));
    assert!(!state.autoplay_requested);
    assert!(state.failed.is_empty());
    assert!(lost.effects.is_empty());
    assert!(lost.listening.is_empty());
    let late = state.apply(observe(&old, 2, SessionStatus::Ended, 60_000), 300);
    assert!(!late.changed);
    assert_eq!(state.current, Some(0));
    assert_eq!(state.position_ms, 12_000);
}

#[test]
fn native_service_reconnection_reloads_the_same_position_before_explicit_play_and_fences_old_events()
 {
    let mut state = session(3);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 20, SessionStatus::Playing, 12_000), 200);
    state.interrupt_backend();
    let old = state.clone();
    let reload = state.reconnect_backend();
    assert!(
        matches!(&reload.effects[..], [SessionEffect::Load { source, position_ms: 12_000, autoplay: false, .. }] if source.identity == "local:0")
    );
    assert!(reload.listening.is_empty());
    assert_eq!(state.generation, old.generation + 1);
    assert_eq!(state.last_sequence, 0);
    assert_eq!(state.current, old.current);
    assert_eq!(state.manual_revision, old.manual_revision);
    assert!(state.issue.is_none());
    assert!(state.error.is_none());
    assert!(!state.autoplay_requested);
    assert!(
        !state
            .apply(observe(&old, 100, SessionStatus::Ended, 60_000), 300)
            .changed
    );
    let play = state.apply(SessionIntent::Play, 400);
    assert!(matches!(&play.effects[..], [SessionEffect::Play { .. }]));
    assert!(state.autoplay_requested);
    state.apply(observe(&state, 1, SessionStatus::Playing, 12_010), 500);
    assert_eq!(state.last_sequence, 1);
    assert_eq!(state.current, Some(0));
}

#[test]
fn native_music_failed_sources_do_not_repeat_or_count_late_failures_twice() {
    let mut state = session(2);
    state.repeat_mode = MusicRepeatMode::One;
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 500), 150);
    let failure = observe(&state, 2, SessionStatus::Error, 500);
    let first = state.apply(failure.clone(), 200);
    assert_eq!(state.current, Some(1));
    assert!(state.failed.contains(&0));
    assert_eq!(first.listening[0].outcome, MusicListeningOutcome::Skipped);
    let late = state.apply(failure, 201);
    assert!(!late.changed);
    assert!(late.listening.is_empty());
    let final_failure = state.apply(observe(&state, 1, SessionStatus::Error, 0), 300);
    assert!(state.eligible(300).is_empty());
    assert_eq!(state.issue, Some(SessionIssue::NoEligibleItems));
    // A decoder that fails before playing contributes no invented listening evidence.
    assert!(final_failure.listening.is_empty());
    let generation = state.generation;
    let retry = state.apply(SessionIntent::Play, 400);
    assert_eq!(state.current, Some(1));
    assert!(state.generation > generation);
    assert!(!state.failed.contains(&1));
    assert!(
        retry
            .effects
            .iter()
            .any(|effect| matches!(effect, SessionEffect::Load { autoplay: true, .. }))
    );
}

#[test]
fn native_music_executes_skip_and_membership_end_without_frontend_polling() {
    let mut state = session(2);
    Arc::make_mut(&mut state.queue)[0].source.start_ms = Some(1_000);
    Arc::make_mut(&mut state.queue)[0].source.end_ms = Some(30_000);
    Arc::make_mut(&mut state.queue)[0].skip_ranges = vec![SessionSkipRange {
        start_ms: 10_000,
        end_ms: 15_000,
    }];
    state.initial(Some("item-0"), None, true, 100);
    assert_eq!(state.position_ms, 1_000);
    let skipped = state.apply(observe(&state, 1, SessionStatus::Playing, 12_000), 200);
    assert!(skipped.effects.iter().any(|effect| matches!(
        effect,
        SessionEffect::Seek {
            position_ms: 15_000,
            ..
        }
    )));
    let repeated = state.apply(observe(&state, 2, SessionStatus::Playing, 12_000), 201);
    assert!(repeated.effects.is_empty());
    let completed = state.apply(observe(&state, 3, SessionStatus::Playing, 30_000), 300);
    assert_eq!(state.current, Some(1));
    assert_eq!(
        completed.listening[0].outcome,
        MusicListeningOutcome::Completed
    );
}

fn skip(start_ms: u64, end_ms: u64) -> SessionSkipRange {
    SessionSkipRange { start_ms, end_ms }
}

#[test]
fn native_music_starts_past_a_skipped_intro_and_joins_touching_parts() {
    let mut state = session(2);
    Arc::make_mut(&mut state.queue)[0].skip_ranges = vec![skip(0, 5_000), skip(5_000, 8_000)];
    let started = state.initial(Some("item-0"), None, true, 100);
    assert_eq!(state.position_ms, 8_000);
    assert!(started.effects.iter().any(|effect| matches!(
        effect,
        SessionEffect::Load {
            position_ms: 8_000,
            ..
        }
    )));
    let playing = state.apply(observe(&state, 1, SessionStatus::Playing, 8_000), 200);
    assert!(playing.effects.is_empty());
}

/// Plays the first track of 200 seconds, of which 60 to 90 and everything from 180 seconds are skipped.
fn playing_with_skips(position_ms: u64) -> SessionPolicy {
    let mut state = session(2);
    Arc::make_mut(&mut state.queue)[0].skip_ranges =
        vec![skip(60_000, 90_000), skip(180_000, SKIP_TO_END_MS)];
    state.initial(Some("item-0"), None, true, 100);
    let SessionIntent::Observe { mut observation } =
        observe(&state, 1, SessionStatus::Playing, position_ms)
    else {
        unreachable!("observe builds an observation");
    };
    observation.duration_ms = Some(200_000);
    state.apply(SessionIntent::Observe { observation }, 200);
    state
}

#[test]
fn a_seek_into_a_skipped_part_goes_to_the_nearest_position_that_plays() {
    for (target, expected) in [
        (59_900, 59_900),
        (60_000, 59_000),
        (70_000, 59_000),
        (80_000, 90_000),
        (90_000, 90_000),
        (195_000, 179_000),
    ] {
        let mut state = playing_with_skips(10_000);
        let sought = state.apply(
            SessionIntent::Seek {
                position_ms: target,
            },
            300,
        );
        assert_eq!(state.position_ms, expected, "seek to {target}");
        assert!(sought.effects.iter().any(|effect| matches!(
            effect,
            SessionEffect::Seek { position_ms, .. } if *position_ms == expected
        )));
        assert_eq!(state.current, Some(0));
    }
}

#[test]
fn a_relative_seek_counts_only_the_time_that_plays() {
    for (from, delta_ms, expected) in [
        (58_000, 5_000, 93_000),
        (93_000, -5_000, 58_000),
        (20_000, 10_000, 30_000),
        (5_000, -10_000, 0),
        (175_000, 10_000, 179_000),
        (179_500, 10_000, 179_500),
    ] {
        let mut state = playing_with_skips(from);
        state.apply(SessionIntent::SeekBy { delta_ms }, 300);
        assert_eq!(state.position_ms, expected, "{delta_ms} from {from}");
    }
}

#[test]
fn a_seek_ignores_skips_that_leave_nothing_to_play() {
    let mut state = session(1);
    Arc::make_mut(&mut state.queue)[0].skip_ranges = vec![skip(0, SKIP_TO_END_MS)];
    state.initial(Some("item-0"), None, true, 100);
    state.apply(
        SessionIntent::Seek {
            position_ms: 70_000,
        },
        200,
    );
    assert_eq!(state.position_ms, 70_000);
}

#[test]
fn native_music_completes_a_track_when_a_skipped_part_reaches_its_end() {
    // The first end is one shown second short of the 100 second track, the second has no known length.
    for (range, duration_ms) in [
        (skip(90_000, 99_400), Some(100_000)),
        (skip(90_000, SKIP_TO_END_MS), Some(100_000)),
        (skip(90_000, SKIP_TO_END_MS), None),
    ] {
        let mut state = session(2);
        Arc::make_mut(&mut state.queue)[0].skip_ranges = vec![range];
        state.initial(Some("item-0"), None, true, 100);
        let SessionIntent::Observe { mut observation } =
            observe(&state, 1, SessionStatus::Playing, 90_100)
        else {
            unreachable!("observe builds an observation");
        };
        observation.duration_ms = duration_ms;
        let completed = state.apply(SessionIntent::Observe { observation }, 200);
        assert_eq!(state.current, Some(1));
        assert!(
            completed
                .listening
                .iter()
                .any(|update| update.outcome == MusicListeningOutcome::Completed)
        );
    }
}

#[test]
fn native_music_snooze_expiry_and_explicit_selection_keep_disabled_protection() {
    let mut state = session(2);
    Arc::make_mut(&mut state.queue)[0].snoozed_until = Some(500);
    assert_eq!(state.eligible(100), vec![1]);
    assert_eq!(state.eligible(500), vec![0, 1]);
    state.initial(Some("item-0"), None, true, 100);
    assert_eq!(state.current, Some(0));
    Arc::make_mut(&mut state.queue)[0].enabled = false;
    assert_eq!(state.skip_reason(0, true, 100), Some(SkipReason::Disabled));
}

#[test]
fn native_music_shuffle_pass_never_repeats_and_respects_repeat_off() {
    let mut state = session(5);
    state.order = PlaybackOrder::Shuffle;
    state.initial(None, None, true, 100);
    let mut seen = std::collections::HashSet::from([state.current.unwrap()]);
    for _ in 0..4 {
        state.apply(SessionIntent::Next, 200);
        assert!(seen.insert(state.current.unwrap()));
    }
    state.apply(SessionIntent::Next, 300);
    assert_eq!(state.status, SessionStatus::Paused);
    assert_eq!(seen.len(), 5);
}

#[test]
fn a_shuffle_pass_starts_with_the_tracks_not_heard_for_longest() {
    let mut firsts = std::collections::HashSet::new();
    for seed in 1..40 {
        let mut state = session(8);
        state.random_state = seed * 7_919;
        state.order = PlaybackOrder::Shuffle;
        // Tracks 0 and 1 never played, and the others played in order.
        state.heard = Arc::new(
            (2..8)
                .map(|index| (format!("item-{index}"), index))
                .collect(),
        );
        state.initial(None, None, true, 100);
        let mut played = vec![state.current.unwrap()];
        for _ in 0..7 {
            state.apply(SessionIntent::Next, 200);
            played.push(state.current.unwrap());
        }
        firsts.insert(played[0]);
        played[..4].sort_unstable();
        played[4..].sort_unstable();
        assert_eq!(played, [0, 1, 2, 3, 4, 5, 6, 7]);
    }
    assert_eq!(firsts.len(), 4, "the order inside a half stays random");
}

#[test]
fn a_shuffled_queue_that_keeps_starting_over_reaches_every_track() {
    let mut heard = Arc::default();
    let mut plays = [0_u32; 20];
    for start in 0..60 {
        let mut state = session(20);
        state.random_state = start * 104_729 + 1;
        state.order = PlaybackOrder::Shuffle;
        state.heard = heard;
        let now = 1_000 + start as i64 * 100;
        state.initial(None, None, true, now);
        state.apply(observe(&state, 1, SessionStatus::Playing, 10), now + 1);
        plays[state.current.unwrap()] += 1;
        heard = state.heard;
    }
    assert!(
        plays.iter().all(|count| (2..=5).contains(count)),
        "{plays:?}"
    );
}

#[test]
fn native_music_mix_matches_shared_selection_fixtures() {
    #[derive(serde::Deserialize)]
    struct Fixture {
        weights: Vec<MusicWeight>,
        recent: Vec<usize>,
        draw: f64,
        expected: usize,
    }
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/client/src/lib/music/music-queue-policy-fixtures.json"
    )))
    .unwrap();
    for fixture in fixtures {
        let mut state = session(fixture.weights.len());
        for (entry, weight) in Arc::make_mut(&mut state.queue)
            .iter_mut()
            .zip(fixture.weights)
        {
            entry.weight = weight;
        }
        let recent: Vec<_> = fixture
            .recent
            .into_iter()
            .map(|index| state.queue[index].source.identity.clone())
            .collect();
        assert_eq!(
            select_mix(&state.queue, &state.eligible(100), &recent, fixture.draw),
            Some(fixture.expected)
        );
    }
}

#[test]
fn native_music_preserves_browser_selection_when_its_host_is_unavailable() {
    let mut state = session(3);
    Arc::make_mut(&mut state.queue)[1].backend = SessionBackend::Browser;
    state.initial(Some("item-0"), None, true, 100);
    state.apply(SessionIntent::Next, 200);
    assert_eq!(state.current, Some(1));
    assert_eq!(state.status, SessionStatus::Paused);
    assert_eq!(state.issue, Some(SessionIssue::BrowserHostUnavailable));
    state.apply(SessionIntent::BrowserHost { available: true }, 300);
    assert_eq!(state.current, Some(1));
    assert_eq!(state.status, SessionStatus::Ready);
}

#[test]
fn native_music_review_restore_uses_its_native_checkpoint_once() {
    let mut state = session(2);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 8_000), 200);
    state.apply(SessionIntent::SuspendReview, 300);
    let checkpoint_id = state.review_checkpoint_id.clone().unwrap();
    state.queue = Arc::new(vec![entry(99)]);
    state.current = Some(0);
    state.apply(
        SessionIntent::RestoreReview {
            checkpoint_id: checkpoint_id.clone(),
        },
        400,
    );
    assert_eq!(
        state.current_entry().unwrap().item_id.as_deref(),
        Some("item-0")
    );
    assert_eq!(state.position_ms, 8_000);
    assert!(
        !state
            .apply(SessionIntent::RestoreReview { checkpoint_id }, 500)
            .changed
    );
}

#[test]
fn native_music_membership_settings_and_manual_adjustment_follow_the_selected_item() {
    let mut state = session(2);
    Arc::make_mut(&mut state.queue)[0].volume = Some(0.3);
    Arc::make_mut(&mut state.queue)[0].rate = Some(1.5);
    state.initial(Some("item-0"), None, true, 100);
    assert_eq!(state.projection(false, 100).volume, 0.3);
    assert_eq!(state.projection(false, 100).rate, 1.5);
    state.apply(SessionIntent::Volume { volume: 0.6 }, 200);
    assert_eq!(state.projection(false, 200).volume, 0.6);
    state.apply(SessionIntent::Next, 300);
    assert_eq!(state.projection(false, 300).volume, 0.6);
    assert_eq!(state.projection(false, 300).rate, 1.0);
}

#[test]
fn native_music_refresh_remaps_history_and_advances_newly_snoozed_current_item() {
    let mut state = session(3);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(SessionIntent::Next, 200);
    state.apply(observe(&state, 1, SessionStatus::Playing, 400), 300);
    let mut reordered = state.clone();
    Arc::make_mut(&mut reordered.queue).swap(0, 2);
    reordered.reconcile_queue(&state, 300);
    assert_eq!(reordered.history, vec![2]);
    assert_eq!(reordered.current, Some(1));
    let mut snoozed = reordered.clone();
    Arc::make_mut(&mut snoozed.queue)[1].snoozed_until = Some(1_000);
    let transition = snoozed.reconcile_queue(&reordered, 400);
    assert_eq!(snoozed.current, Some(2));
    assert_eq!(
        transition.listening[0].outcome,
        MusicListeningOutcome::Skipped
    );
    assert_eq!(transition.listening[0].item_id, "item-1");
}

#[test]
fn stopping_after_a_backend_interruption_projects_no_stale_issue_or_error() {
    let mut state = session(3);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 12_000), 200);
    state.interrupt_backend();
    assert!(state.projection(false, 250).issue.is_some());
    let stopped = state.apply(SessionIntent::Stop, 300);
    assert!(matches!(&stopped.effects[..], [SessionEffect::Stop { .. }]));
    let projection = state.projection(false, 300);
    assert_eq!(projection.status, SessionStatus::Idle);
    assert!(projection.issue.is_none());
    assert!(projection.error.is_none());
    assert!(!state.autoplay_requested);
}

/// Turns queue entries into YouTube videos, which play in the browser tab.
fn use_tab(state: &mut SessionPolicy, indexes: &[usize]) {
    for index in indexes {
        let entry = &mut Arc::make_mut(&mut state.queue)[*index];
        entry.backend = SessionBackend::YoutubeTab;
        entry.source.kind = SourceKind::YoutubeVideo;
        entry.source.path = None;
        entry.source.identity = format!("youtube:{index}");
        entry.source.video_id = Some(format!("video-{index:05}"));
    }
}

fn set_player(state: &mut SessionPolicy, player: TabPlayer) -> Transition {
    state.apply(
        SessionIntent::TabPlayer {
            service: TabService::Youtube,
            player,
        },
        500,
    )
}

const UNAVAILABLE_PLAYERS: [(TabPlayer, SessionIssue); 5] = [
    (TabPlayer::AccessNeeded, SessionIssue::YoutubeAccessNeeded),
    (TabPlayer::Waiting, SessionIssue::YoutubePlayerUnavailable),
    (TabPlayer::Outdated, SessionIssue::YoutubeExtensionOutdated),
    (TabPlayer::Attention, SessionIssue::YoutubeAttention),
    (TabPlayer::Cooldown, SessionIssue::YoutubePlayerUnresponsive),
];

#[test]
fn youtube_entries_are_eligible_only_while_the_tab_player_is_connected() {
    let mut state = session(2);
    use_tab(&mut state, &[1]);
    assert_eq!(state.eligible(100), vec![0]);
    assert_eq!(
        state.skip_reason(1, true, 100),
        Some(SkipReason::YoutubePlayerUnavailable)
    );
    set_player(&mut state, TabPlayer::Connected);
    assert_eq!(state.eligible(100), vec![0, 1]);
    state.apply(SessionIntent::Online { online: false }, 100);
    assert_eq!(state.skip_reason(1, true, 100), Some(SkipReason::Offline));
}

#[test]
fn a_youtube_entry_without_a_video_identifier_is_an_invalid_source() {
    let mut state = session(1);
    use_tab(&mut state, &[0]);
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    for video_id in [None, Some(""), Some("short"), Some("elevenchars!")] {
        Arc::make_mut(&mut state.queue)[0].source.video_id = video_id.map(str::to_string);
        assert_eq!(
            state.skip_reason(0, true, 100),
            Some(SkipReason::InvalidSource),
            "{video_id:?}"
        );
    }
}

#[test]
fn losing_the_tab_player_moves_playback_to_the_next_local_entry() {
    for (player, _) in UNAVAILABLE_PLAYERS {
        for playing in [false, true] {
            let mut state = session(4);
            use_tab(&mut state, &[0, 1, 3]);
            state.tab_players = TabPlayers::same(TabPlayer::Connected);
            state.initial(Some("item-0"), None, true, 100);
            if playing {
                state.apply(observe(&state, 1, SessionStatus::Playing, 1_000), 200);
            }
            let transition = set_player(&mut state, player);
            assert_eq!(state.current, Some(2), "{player:?}");
            assert_eq!(state.status, SessionStatus::Loading);
            assert!(matches!(
                transition.effects.as_slice(),
                [SessionEffect::Load {
                    autoplay: true,
                    backend: SessionBackend::NativeAudio,
                    ..
                }]
            ));
            assert!(transition.listening.is_empty());
            assert!(state.failed.is_empty());
        }
    }
}

#[test]
fn losing_the_tab_player_without_a_local_entry_stops_on_the_entry_with_a_reason() {
    for (player, issue) in UNAVAILABLE_PLAYERS {
        let mut state = session(2);
        use_tab(&mut state, &[0, 1]);
        state.tab_players = TabPlayers::same(TabPlayer::Connected);
        state.initial(Some("item-0"), None, true, 100);
        state.apply(observe(&state, 1, SessionStatus::Playing, 1_000), 200);
        let transition = set_player(&mut state, player);
        assert_eq!(state.current, Some(0));
        assert_eq!(state.status, SessionStatus::Paused);
        assert_eq!(state.issue, Some(issue));
        // Only a tab that waits for the user keeps the request to play.
        let waits = matches!(player, TabPlayer::Attention | TabPlayer::AccessNeeded);
        assert_eq!(state.autoplay_requested, waits);
        assert_eq!(transition.effects.is_empty(), waits);
    }
}

#[test]
fn losing_the_tab_player_while_paused_keeps_the_entry() {
    for (player, issue) in UNAVAILABLE_PLAYERS {
        let mut state = session(2);
        use_tab(&mut state, &[0]);
        state.tab_players = TabPlayers::same(TabPlayer::Connected);
        state.initial(Some("item-0"), None, true, 100);
        state.apply(SessionIntent::Pause, 200);
        let transition = set_player(&mut state, player);
        assert_eq!(state.current, Some(0));
        assert_eq!(state.issue, Some(issue));
        assert!(transition.effects.is_empty());
        set_player(&mut state, TabPlayer::Connected);
        assert_eq!(state.issue, None);
        assert_eq!(state.status, SessionStatus::Paused);
    }
}

#[test]
fn a_tab_that_starts_after_attention_plays_the_entry_that_waited() {
    for (player, issue) in [
        (TabPlayer::Attention, SessionIssue::YoutubeAttention),
        (TabPlayer::AccessNeeded, SessionIssue::YoutubeAccessNeeded),
    ] {
        let mut state = session(1);
        use_tab(&mut state, &[0]);
        state.tab_players = TabPlayers::same(TabPlayer::Connected);
        state.initial(Some("item-0"), None, true, 100);
        set_player(&mut state, player);
        let retry = state.apply(SessionIntent::Play, 200);
        assert!(matches!(
            retry.effects.as_slice(),
            [SessionEffect::Play { .. }]
        ));
        assert_eq!(state.status, SessionStatus::Paused);
        assert_eq!(state.issue, Some(issue));

        set_player(&mut state, TabPlayer::Connected);
        let transition = state.apply(observe(&state, 1, SessionStatus::Playing, 0), 300);
        assert_eq!(state.status, SessionStatus::Playing);
        assert_eq!(state.issue, None);
        assert!(transition.effects.is_empty());
    }
}

#[test]
fn choosing_a_youtube_entry_without_a_player_keeps_the_current_playback() {
    let mut state = session(2);
    use_tab(&mut state, &[1]);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 1_000), 200);
    let transition = state.apply(SessionIntent::Select { index: 1 }, 300);
    assert!(transition.changed);
    assert!(transition.effects.is_empty());
    assert_eq!(state.current, Some(0));
    assert_eq!(state.status, SessionStatus::Playing);
    assert_eq!(state.issue, Some(SessionIssue::YoutubePlayerUnavailable));
}

#[test]
fn a_shuffle_pass_plays_youtube_entries_once_the_player_connects() {
    let mut state = session(6);
    use_tab(&mut state, &[1, 3, 5]);
    state.order = PlaybackOrder::Shuffle;
    state.initial(None, None, true, 100);
    let mut played = vec![state.current.unwrap()];
    state.apply(SessionIntent::Next, 200);
    played.push(state.current.unwrap());
    assert!(played.iter().all(|index| index % 2 == 0), "{played:?}");
    set_player(&mut state, TabPlayer::Connected);
    for _ in 0..4 {
        state.apply(SessionIntent::Next, 300);
        played.push(state.current.unwrap());
    }
    played.sort_unstable();
    assert_eq!(played, vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_queue_that_only_waits_for_the_player_names_it_as_the_reason() {
    let mut state = session(2);
    use_tab(&mut state, &[0, 1]);
    state.initial(None, None, true, 100);
    assert_eq!(state.current, None);
    assert_eq!(state.issue, Some(SessionIssue::YoutubePlayerUnavailable));

    let mut ending = session(2);
    use_tab(&mut ending, &[1]);
    ending.initial(None, None, true, 100);
    ending.apply(observe(&ending, 1, SessionStatus::Ended, 60_000), 200);
    assert_eq!(ending.status, SessionStatus::Ended);
    assert_eq!(ending.issue, Some(SessionIssue::YoutubePlayerUnavailable));
}

#[test]
fn an_advertisement_is_projected_and_never_ends_or_skips_the_entry() {
    let mut state = session(2);
    use_tab(&mut state, &[0]);
    {
        let entry = &mut Arc::make_mut(&mut state.queue)[0];
        entry.source.end_ms = Some(500);
    }
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    state.initial(Some("item-0"), None, true, 100);
    let SessionIntent::Observe { mut observation } =
        observe(&state, 1, SessionStatus::Playing, 1_000)
    else {
        unreachable!()
    };
    observation.ad = true;
    let transition = state.apply(SessionIntent::Observe { observation }, 200);
    assert!(state.projection(false, 200).ad);
    assert_eq!(
        state.projection(false, 200).tab_players.youtube,
        TabPlayer::Connected
    );
    assert_eq!(state.current, Some(0));
    assert!(transition.effects.is_empty());
    state.apply(observe(&state, 2, SessionStatus::Playing, 1_000), 300);
    assert_eq!(state.current, Some(1));
    assert!(!state.projection(false, 300).ad);
}

#[test]
fn a_review_checkpoint_keeps_the_current_player_and_network_state() {
    let mut state = session(1);
    use_tab(&mut state, &[0]);
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 1_000), 200);
    state.apply(SessionIntent::SuspendReview, 300);
    let checkpoint_id = state.review_checkpoint_id.clone().unwrap();
    set_player(&mut state, TabPlayer::Waiting);
    state.apply(SessionIntent::Online { online: false }, 400);
    state.apply(SessionIntent::RestoreReview { checkpoint_id }, 500);
    assert_eq!(state.tab_players.youtube, TabPlayer::Waiting);
    assert!(!state.online);
    assert_eq!(state.status, SessionStatus::Paused);
    assert_eq!(state.issue, Some(SessionIssue::YoutubePlayerUnavailable));
}

#[test]
fn a_start_that_needs_a_browser_is_refused_without_touching_the_current_playback() {
    let mut playing = session(1);
    playing.initial(None, None, true, 100);
    playing.apply(observe(&playing, 1, SessionStatus::Playing, 10), 110);
    playing.tab_players = TabPlayers::same(TabPlayer::Waiting);
    for (tabs, explicit, refused) in [
        (vec![1], Some("item-1"), true),
        (vec![1], Some("item-0"), false),
        (vec![1], None, false),
        (vec![0, 1], None, true),
    ] {
        let mut next = session(2);
        use_tab(&mut next, &tabs);
        next.tab_players = TabPlayers::same(TabPlayer::Waiting);
        next.initial(explicit, None, true, 120);
        assert_eq!(
            next.start_waits_for_tab_player(explicit, 120),
            refused.then_some(SessionIssue::YoutubePlayerUnavailable),
            "{tabs:?} {explicit:?}"
        );
    }
    let revision = playing.revision;
    let transition = playing.refuse_start(SessionIssue::YoutubePlayerUnavailable);
    assert!(transition.effects.is_empty() && transition.listening.is_empty());
    assert!(playing.revision > revision);
    assert_eq!(playing.status, SessionStatus::Playing);
    assert_eq!(playing.issue, Some(SessionIssue::YoutubePlayerUnavailable));
}

#[test]
fn a_name_learned_while_a_video_plays_does_not_restart_it() {
    let mut state = session(2);
    use_tab(&mut state, &[0, 1]);
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 12_000), 200);
    let mut named = state.clone();
    Arc::make_mut(&mut named.queue)[0].source.title = "Learned name".to_string();
    let transition = named.reconcile_queue(&state, 200);
    assert_eq!(named.current, state.current);
    assert_eq!(named.generation, state.generation);
    assert_eq!(named.position_ms, state.position_ms);
    assert_eq!(named.status, SessionStatus::Playing);
    assert!(
        transition
            .effects
            .iter()
            .all(|effect| matches!(effect, SessionEffect::Settings { .. }))
    );
}

fn use_spotify(state: &mut SessionPolicy, indexes: &[usize]) {
    for index in indexes {
        let entry = &mut Arc::make_mut(&mut state.queue)[*index];
        entry.backend = SessionBackend::SpotifyTab;
        entry.source.kind = SourceKind::SpotifyTrack;
        entry.source.track_id = Some(format!("track{index:017}"));
    }
}

#[test]
fn each_service_has_a_tab_player_of_its_own() {
    let mut state = session(3);
    use_tab(&mut state, &[0]);
    use_spotify(&mut state, &[1]);
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    state.initial(Some("item-2"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 1_000), 200);
    let transition = state.apply(
        SessionIntent::TabPlayer {
            service: TabService::Spotify,
            player: TabPlayer::AccessNeeded,
        },
        300,
    );
    assert!(transition.changed && transition.effects.is_empty());
    assert_eq!(state.status, SessionStatus::Playing);
    assert_eq!(state.issue, None);
    assert_eq!(state.eligible(300), vec![0, 2]);

    state.apply(SessionIntent::Select { index: 1 }, 400);
    assert_eq!(state.current, Some(2));
    assert_eq!(state.issue, Some(SessionIssue::SpotifyAccessNeeded));
    // News about the other tab does not answer what the Spotify entry needs.
    set_player(&mut state, TabPlayer::Waiting);
    set_player(&mut state, TabPlayer::Connected);
    assert_eq!(state.issue, Some(SessionIssue::SpotifyAccessNeeded));
}

#[test]
fn a_spotify_entry_needs_a_track_and_plays_at_its_own_speed() {
    let mut state = session(2);
    use_spotify(&mut state, &[0]);
    state.tab_players = TabPlayers::same(TabPlayer::Connected);
    state.rate = 1.5;
    state.initial(Some("item-0"), None, true, 100);
    assert_eq!(state.projection(false, 100).rate, 1.0);
    state.apply(SessionIntent::Next, 200);
    assert_eq!(state.projection(false, 200).rate, 1.5);
    for track_id in [None, Some("dQw4w9WgXcQ"), Some("track-00000000000000000")] {
        Arc::make_mut(&mut state.queue)[0].source.track_id = track_id.map(str::to_string);
        assert_eq!(
            state.skip_reason(0, true, 100),
            Some(SkipReason::InvalidSource),
            "{track_id:?}"
        );
    }
}

#[test]
fn a_queue_without_a_playable_entry_stops_the_player_instead_of_pausing_a_missing_source() {
    for autoplay in [true, false] {
        let mut state = session(1);
        std::sync::Arc::make_mut(&mut state.queue)[0].bound = false;
        let transition = state.initial(None, None, autoplay, 100);
        assert_eq!(state.current, None);
        assert_eq!(state.queue.len(), 1);
        assert_eq!(
            transition.effects,
            vec![SessionEffect::Stop {
                generation: state.generation
            }]
        );
    }
}

#[test]
fn changed_skip_ranges_reach_the_playing_track_without_a_reload() {
    let mut state = session(2);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(observe(&state, 1, SessionStatus::Playing, 12_000), 200);
    let (generation, queue_revision) = (state.generation, state.queue_revision);

    let changed = state.set_item_skip_ranges("item-0", &[skip(10_000, 15_000)]);
    assert!(changed.changed);
    assert!(changed.effects.is_empty());
    assert_eq!(state.position_ms, 12_000);
    assert_eq!(state.generation, generation);
    assert_eq!(state.queue_revision, queue_revision + 1);
    let skipped = state.apply(observe(&state, 2, SessionStatus::Playing, 12_000), 300);
    assert!(skipped.effects.iter().any(|effect| matches!(
        effect,
        SessionEffect::Seek {
            position_ms: 15_000,
            ..
        }
    )));

    assert!(
        !state
            .set_item_skip_ranges("item-0", &[skip(10_000, 15_000)])
            .changed
    );
    assert!(
        !state
            .set_item_skip_ranges("other", &[skip(10_000, 15_000)])
            .changed
    );
    assert!(state.set_item_skip_ranges("item-0", &[]).changed);
    assert!(state.queue[0].skip_ranges.is_empty());
}

#[test]
fn review_plays_the_whole_track_and_hands_changed_skip_ranges_to_the_restored_queue() {
    let mut state = session(2);
    state.initial(Some("item-0"), None, true, 100);
    state.apply(SessionIntent::SuspendReview, 200);
    let checkpoint_id = state.review_checkpoint_id.clone().unwrap();
    state.queue = Arc::new(vec![entry(0)]);
    state.current = Some(0);
    state.queue_revision += 1;
    let review_revision = state.queue_revision;

    assert!(state.holds_item("item-1"));
    let changed = state.set_item_skip_ranges("item-0", &[skip(10_000, 15_000)]);
    assert!(!changed.changed);
    assert!(state.queue[0].skip_ranges.is_empty());

    state.apply(SessionIntent::RestoreReview { checkpoint_id }, 300);
    assert_eq!(state.queue.len(), 2);
    assert_eq!(state.queue[0].skip_ranges, [skip(10_000, 15_000)]);
    assert!(
        state.queue_revision > review_revision,
        "subscribers must take the restored queue"
    );
}
