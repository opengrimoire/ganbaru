use super::*;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::test_support::{TestDirectory, activate_test_vault};
use ganbaru_vault::write_fence::VaultWriteFence;
use tokio::runtime::Handle;

const EVENT_ID: &str = "focus-event";

mod control;

async fn wait_until(service: &FocusService, what: &str, mut reached: impl AsyncFnMut() -> bool) {
    let waited = tokio::time::timeout(Duration::from_secs(20), async {
        while !reached().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if waited.is_err() {
        let state = current(service).await;
        panic!("the owner did not reach {what} and stays in {state:?}");
    }
}

async fn current(service: &FocusService) -> Option<(FocusMode, Option<FocusPhase>)> {
    let snapshot = service.snapshot().await.ok()?.snapshot?;
    Some((
        snapshot.mode.kind(),
        snapshot.segment.as_ref().map(|segment| segment.phase),
    ))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_present_user_focuses_until_the_break_and_a_vault_pause_revokes_every_effect() {
    let device = TestDirectory::new("focus-owner");
    activate_test_vault(
        device.path(),
        &device.path().join("vault"),
        "focus-vault",
        "device",
    )
    .expect("activate the test vault");
    let pools = DatabaseState::default();
    let vault = VaultAccess::new(
        device.path(),
        pools.clone(),
        VaultWriteFence::default(),
        Handle::current(),
    );
    let pool = vault.connect().await.expect("open the test vault");
    let clock = FocusClock::default();
    let now_ms = chrono::Utc::now().timestamp_millis();
    seed_short_rhythm_event(&pool, EVENT_ID, now_ms)
        .await
        .expect("seed the event");
    drop(pool);

    let surroundings = RecordingSurroundings::default();
    let service = start(vault, &surroundings, clock.clone());
    let focus = Some((FocusMode::Running, Some(FocusPhase::Focus)));
    let short_break = Some((FocusMode::Running, Some(FocusPhase::ShortBreak)));
    wait_until(&service, "the focus phase", async || {
        current(&service).await == focus
    })
    .await;
    wait_until(&service, "music and rules of the focus phase", async || {
        let received = surroundings.received();
        !received.music.is_empty() && !received.rules.is_empty()
    })
    .await;

    pass(&clock, Duration::from_secs(60)).await;
    wait_until(&service, "the break", async || {
        current(&service).await == short_break
    })
    .await;
    wait_until(&service, "the break screen", async || {
        matches!(
            surroundings.received().surfaces.last(),
            Some(Some(FocusSurface::Break { .. }))
        )
    })
    .await;

    service
        .stop_for_vault_replacement()
        .await
        .expect("pause Focus");
    let paused = surroundings.received();
    assert_eq!(paused.surfaces.last(), Some(&None));
    assert_eq!(
        paused.music.last().map(|effect| effect.valid_until_ms),
        Some(0)
    );
    pools.close_all().await.expect("close the vault");

    service
        .resume_after_vault_replacement()
        .expect("resume Focus");
    // Desktop recovery closes the interrupted run, and the present user starts a new one.
    wait_until(&service, "a new focus phase after the pause", async || {
        current(&service).await == focus
    })
    .await;

    service.stop().await.expect("stop Focus");
    assert_eq!(surroundings.received().surfaces.last(), Some(&None));
    assert!(
        service.snapshot().await.is_err(),
        "a stopped owner answers nothing"
    );
}
