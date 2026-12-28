//! A [`Host`] on a platform without Focus surfaces, a player, a blocker, or a network port.

#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

mod platform;
mod support;

use ganbaru_host::Host;
use ganbaru_vault::quiescence::RunningTerminals;
use support::{DATABASE_URL, TemporaryDevice};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_without_optional_abilities_runs_and_exits() {
    let device = TemporaryDevice::new();
    let host = Host::new(platform::platform(&device));
    host.recover().expect("nothing was interrupted");
    host.clear_distraction_enforcement()
        .expect("no blocker left files");
    host.start();
    host.start_timers();
    assert!(host.focus().is_none());
    assert!(host.music().is_none());
    assert!(host.distractions().is_none());

    host.person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault");
    host.quick_notes_trash_changed();
    host.follow_notes_history("2020-01-01T00:00:00.000Z");
    host.wake_timers();
    host.begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services")
        .finish()
        .expect("resume the services");
    host.vault().connect().await.expect("open the vault again");

    let mut tabs_closed = false;
    host.finish_before_exit(|| tabs_closed = true).await;
    host.release();
    assert!(tabs_closed);
}
