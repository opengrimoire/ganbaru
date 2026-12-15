//! A pass that finds nothing to do commits nothing, so the commit hook does not wake the service
//! into another pass.

use super::*;
use std::time::Duration;

/// Whether a commit signaled `commits` since its last wait, which a stored permit shows.
async fn signaled(commits: &tokio::sync::Notify) -> bool {
    tokio::time::timeout(Duration::from_millis(50), commits.notified())
        .await
        .is_ok()
}

#[test]
fn an_idle_coordinator_pass_commits_nothing() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.pass().await;
        signaled(&pair.coordinator.commits).await;
        for _ in 0..3 {
            pair.coordinator.pass().await;
            assert!(
                !signaled(&pair.coordinator.commits).await,
                "an idle coordinator pass committed and would wake the service again"
            );
        }
    });
}

#[test]
fn an_idle_member_pass_commits_nothing() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        // The first pass pushes what the last settling pass wrote, and the second records the
        // anchor mark the hub reports for it.
        for _ in 0..2 {
            pair.member.pass().await;
        }
        signaled(&pair.member.commits).await;
        for _ in 0..3 {
            pair.member.pass().await;
            assert!(
                !signaled(&pair.member.commits).await,
                "an idle member pass committed and would wake the service again"
            );
        }
    });
}

/// Waits until `device` finished `passes` passes of its running service.
async fn passes_finished(device: &Device, passes: u64) {
    let mut done = device.runtime.passes_done.subscribe();
    done.wait_for(|done| *done >= passes)
        .await
        .expect("the service keeps running");
}

#[test]
fn a_backgrounded_service_parks_until_the_app_returns() {
    block_on(|| async {
        let device = Device::new("parked", Arc::new(NoDialer)).await;
        crate::service::start(
            &device.host,
            &device.runtime,
            &crate::service::ServiceStart {
                commits: device.commits.clone(),
                spawner: tokio::runtime::Handle::current(),
            },
        )
        .expect("start the service");
        passes_finished(&device, 1).await;
        // The first pass commits, and the pass that commit wakes ends the startup work.
        tokio::time::sleep(Duration::from_secs(2)).await;

        device.runtime.set_foreground(false);
        let parked_at = device.runtime.passes_started.load(Ordering::SeqCst);
        // The paused clock skips the hour; passes that do run fail fast on it but still count. A local commit made in
        // the background wakes the service, which then sets its waits on the paused clock.
        tokio::time::pause();
        device.commits.notify_one();
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
        tokio::time::resume();
        let background_passes = device.runtime.passes_started.load(Ordering::SeqCst) - parked_at;
        println!("sync passes in a background hour: {background_passes}");
        assert_eq!(background_passes, 0, "a backgrounded service ran passes");

        device.runtime.set_foreground(true);
        device.runtime.sync_now();
        tokio::time::timeout(
            Duration::from_secs(10),
            passes_finished(&device, parked_at + 1),
        )
        .await
        .expect("returning to the app runs a pass at once");
    });
}

#[test]
fn an_idle_pass_reuses_the_status_counts_and_a_local_edit_reads_them_again() {
    block_on(|| async {
        // A count no read of this vault returns, so showing it proves the pass read nothing.
        const MARKED: usize = 777;
        let pair = Pair::enrolled().await;
        let device = &pair.coordinator;
        device.pass().await;
        device.pass().await;
        device
            .state
            .lock()
            .await
            .counts
            .as_mut()
            .expect("a pass keeps its counts")
            .status
            .pending_captures = MARKED;
        device.pass().await;
        assert_eq!(device.status().pending_local_changes, MARKED);

        device.add_project("edited", 0).await;
        device.pass().await;
        assert_ne!(
            device.status().pending_local_changes,
            MARKED,
            "a local edit reads the counts again"
        );
    });
}
