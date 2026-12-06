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
