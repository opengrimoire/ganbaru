use super::*;
use ganbaru_pomodoro::NoFocusPhases;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::test_support::{TestDirectory, activate_test_vault};
use ganbaru_vault::write_fence::VaultWriteFence;
use tokio::runtime::Handle;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vault_pause_refuses_background_output_until_the_vault_resumes() {
    let device = TestDirectory::new("music-owner");
    activate_test_vault(
        device.path(),
        &device.path().join("vault"),
        "music-vault",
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
    let playback = RecordingPlayback::default();
    let service = start(vault, Arc::new(NoFocusPhases), &playback);

    let idle = service.snapshot().await.expect("read the session");
    assert_eq!(idle.current_source, None);
    let allowed = service
        .background_output_guard()
        .expect("output is allowed while the vault is active");
    assert!(allowed());

    service
        .stop_for_vault_replacement()
        .await
        .expect("pause Music");
    assert!(
        !allowed(),
        "a guard of the paused vault still allows output"
    );
    assert!(service.background_output_guard().is_err());
    pools.close_all().await.expect("close the vault");

    service
        .resume_after_vault_replacement()
        .expect("resume Music");
    let resumed = service.snapshot().await.expect("read the session again");
    assert_eq!(resumed.current_source, None);
    assert!(service.background_output_guard().is_ok());
    assert!(
        matches!(playback.effects().as_slice(), [SessionEffect::Stop { .. }]),
        "the pause stops the player once, and nothing plays by itself: {:?}",
        playback.effects()
    );

    service.stop().await.expect("stop Music");
    assert!(
        service.snapshot().await.is_err(),
        "a stopped owner answers nothing"
    );
}
