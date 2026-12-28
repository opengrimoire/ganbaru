//! What the Focus owner of a [`Host`] shows, for the tests that run one.

use ganbaru_host::Host;
use ganbaru_pomodoro::{FocusMode, FocusPhase};
use std::time::Duration;

const WAIT_LIMIT: Duration = Duration::from_secs(20);

/// The mode and phase of the running Focus session.
pub async fn current(host: &Host) -> Option<(FocusMode, Option<FocusPhase>)> {
    let snapshot = host.focus()?.snapshot().await.ok()?.snapshot?;
    Some((
        snapshot.mode.kind(),
        snapshot.segment.as_ref().map(|segment| segment.phase),
    ))
}

pub async fn wait_for_phase(host: &Host, phase: FocusPhase) {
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
