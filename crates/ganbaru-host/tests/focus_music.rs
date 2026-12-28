//! Focus, Music, and the distraction blocker run by a [`Host`] on a test clock, without windows,
//! sound, or a player.

#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

mod platform;
mod support;

use ganbaru_focus_services::FocusClock;
use ganbaru_focus_services::test_support::{RecordingSurroundings, pass, seed_short_rhythm_event};
use ganbaru_host::{DistractionsPlatform, FocusPlatform, Host, HostPlatform, MusicPlatform};
use ganbaru_music_services::session::models::SessionEffect;
use ganbaru_music_services::test_support::{RecordingPlayback, SilentSurroundings};
use ganbaru_pomodoro::{FocusMode, FocusPhase};
use ganbaru_vault::quiescence::RunningTerminals;
use std::sync::Arc;
use std::time::Duration;
use support::{DATABASE_URL, TemporaryDevice};
use tokio::runtime::Handle;

const WAIT_LIMIT: Duration = Duration::from_secs(20);

async fn current(host: &Host) -> Option<(FocusMode, Option<FocusPhase>)> {
    let snapshot = host.focus()?.snapshot().await.ok()?.snapshot?;
    Some((
        snapshot.mode.kind(),
        snapshot.segment.as_ref().map(|segment| segment.phase),
    ))
}

async fn wait_for_phase(host: &Host, phase: FocusPhase) {
    let running = Some((FocusMode::Running, Some(phase)));
    let waited = tokio::time::timeout(WAIT_LIMIT, async {
        while current(host).await != running {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if waited.is_err() {
        panic!("{phase:?} did not start: {:?}", current(host).await);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phase_runs_through_a_vault_transition_with_music_and_blocking_beside_it() {
    let idle_tasks = Handle::current().metrics().num_alive_tasks();
    let device = TemporaryDevice::new();
    let (screens, clock) = (RecordingSurroundings::default(), FocusClock::default());
    let playback = RecordingPlayback::default();
    let host = Host::new(HostPlatform {
        focus: Some(FocusPlatform {
            surroundings: Arc::new(screens.clone()),
            clock: clock.clone(),
        }),
        music: Some(MusicPlatform {
            backend: Arc::new(playback.clone()),
            primary_window: "main".to_string(),
            surroundings: Arc::new(SilentSurroundings),
        }),
        distractions: Some(DistractionsPlatform {
            closed_app: Box::new(|_notice| panic!("a vault without rules closes no app")),
        }),
        ..platform::platform(&device)
    });
    assert!(host.focus().is_none(), "nothing runs before the start");
    let pool = host
        .person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault");
    seed_short_rhythm_event(&pool, "focus-event", chrono::Utc::now().timestamp_millis())
        .await
        .expect("seed the event");
    host.start();

    wait_for_phase(&host, FocusPhase::Focus).await;
    pass(&clock, Duration::from_secs(60)).await;
    wait_for_phase(&host, FocusPhase::ShortBreak).await;

    let transition = host
        .begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services");
    assert!(
        host.focus().expect("Focus").snapshot().await.is_err() || current(&host).await.is_none(),
        "no phase runs while the vault is closed"
    );
    assert!(
        host.music()
            .expect("Music")
            .background_output_guard()
            .is_err(),
        "nothing may sound while the vault is closed"
    );
    assert_eq!(screens.received().surfaces.last(), Some(&None));
    drop(pool);
    transition.finish().expect("resume the services");

    // Recovery closes the interrupted run, and the present person gets a new one.
    wait_for_phase(&host, FocusPhase::Focus).await;
    let music = host.music().expect("Music");
    assert!(music.background_output_guard().is_ok());
    assert!(
        matches!(playback.effects().as_slice(), [SessionEffect::Stop { .. }]),
        "the pause silences the player once: {:?}",
        playback.effects()
    );

    assert!(
        host.stop(Duration::from_secs(5))
            .await
            .expect("stop the host"),
        "every service ended by itself"
    );
    let left = tokio::time::timeout(Duration::from_secs(5), async {
        while Handle::current().metrics().num_alive_tasks() > idle_tasks {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        left.is_ok(),
        "{} tasks outlive the host",
        Handle::current().metrics().num_alive_tasks()
    );
}
