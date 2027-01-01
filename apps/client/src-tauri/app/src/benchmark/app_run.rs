//! No-click start of measured release app runs.
//!
//! [`ganbaru_host::app_run`] holds the gates of a run and its request and report files. This
//! module adds the marker plugin whose init script tells the frontend to load the driver at all,
//! and the two commands of that driver.
//!
//! An app run never selects the benchmark database and never writes fixtures: the driver only
//! makes the store calls a click or shortcut makes, and reports phase marks through
//! [`benchmark_app_run_report`].

use ganbaru_host::app_run::{self, AppRunPlan, ClaimedAppRun};
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::Manager;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};

/// Global the marker plugin defines for the frontend.
const MARKER_SCRIPT: &str = "window.__GANBARU_BENCHMARK_APP_RUN__ = true;";

/// The run this process claimed, set once.
static CLAIMED_RUN: OnceLock<ClaimedAppRun> = OnceLock::new();

/// Adds the marker plugin to `builder` when this process was started for an app run, and returns
/// `builder` unchanged otherwise, so a normal launch registers nothing.
pub(crate) fn with_request_marker<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
) -> tauri::Builder<R> {
    if app_run::is_asked_for() {
        builder.plugin(marker_plugin())
    } else {
        builder
    }
}

fn marker_plugin<R: tauri::Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("benchmark-app-run")
        .js_init_script(MARKER_SCRIPT)
        .build()
}

fn config_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

/// Claims the app run request of this process and returns its plan. Refuses unless every gate of
/// [`app_run`] holds; a refused or accepted request file is deleted either way.
#[tauri::command]
pub(crate) fn benchmark_app_run_claim(app: tauri::AppHandle) -> Result<AppRunPlan, String> {
    let config_dir = config_dir(&app)?;
    let run = app_run::claim(&config_dir, || {
        ganbaru_vault::active_vault_id_in(&config_dir)
    })?;
    let plan = run.plan().clone();
    CLAIMED_RUN
        .set(run)
        .map_err(|_| "this process already claimed an app run".to_string())?;
    Ok(plan)
}

/// Writes the driver's latest report, a JSON value, for the script to read. Refused unless this
/// process claimed an app run.
#[tauri::command]
pub(crate) fn benchmark_app_run_report(
    app: tauri::AppHandle,
    report: String,
) -> Result<(), String> {
    CLAIMED_RUN
        .get()
        .ok_or("this process has not claimed an app run")?
        .write_report(&config_dir(&app)?, &report)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_measurement_vault_id_matches_the_seeded_vault_builder() {
        assert_eq!(
            ganbaru_host::app_run::MEASUREMENT_VAULT_ID,
            crate::benchmark::seeded_vault::SEEDED_VAULT_ID
        );
    }
}
