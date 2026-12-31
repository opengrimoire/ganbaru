//! The command that reads the usage and block history of the distraction blocker.

use ganbaru_distractions::statistics::{DistractionsStatistics, StatisticsRange, StatisticsScope};
use ganbaru_distractions_services::statistics;
use tauri::{AppHandle, Runtime};

/// Reads the statistics of `scope` over `range`, grouped by the current rules. `target` narrows them
/// to one block list rule: a host, a package name, or the identity of a desktop app rule.
#[tauri::command]
pub async fn distractions_load_statistics<R: Runtime>(
    app: AppHandle<R>,
    scope: StatisticsScope,
    range: StatisticsRange,
    target: Option<String>,
) -> Result<DistractionsStatistics, String> {
    statistics::load(
        &crate::vault::access(&app)?,
        scope,
        range,
        target.as_deref(),
    )
    .await
}
