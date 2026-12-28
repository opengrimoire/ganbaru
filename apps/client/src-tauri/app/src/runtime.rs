//! Platform composition roots that register plugins, managed state, and command handlers.

#[cfg(target_os = "android")]
mod android_keystore;
#[cfg(target_os = "android")]
mod android_sync;
#[cfg(desktop)]
mod desktop;
// Desktop test builds also compile the mobile root so its handler paths stay type-checked.
#[cfg(any(mobile, all(test, desktop)))]
#[cfg_attr(not(mobile), allow(dead_code))]
mod mobile;

mod chat_host;
#[cfg(any(desktop, target_os = "android"))]
mod distractions_host;
mod domain_events;
mod focus_host;
mod job_timers;
#[cfg(not(target_os = "ios"))]
mod music_host;
pub(crate) mod peers_host;
pub(crate) mod sync_domains;
mod vault_participants;

use crate::db::DatabaseState;
use tauri::AppHandle;

#[cfg(desktop)]
pub use desktop::run;
#[cfg(mobile)]
pub use mobile::run;

/// Native Focus caches its presentation preferences and calendar plan.
fn listen_for_preference_changes(app: &AppHandle) {
    let listener = app.clone();
    let preferences = match crate::vault::preference_service(app) {
        Ok(preferences) => preferences,
        Err(error) => return eprintln!("listen for preference changes: {error}"),
    };
    preferences.on_change(move |effects| {
        if effects.focus {
            crate::pomodoro::invalidate_calendar(&listener);
        }
    });
}

/// The process pool registry, ready to open vaults. Every process entry, with or without a
/// window, takes the registry from here before it opens a vault.
pub(crate) fn vault_pools() -> &'static DatabaseState {
    crate::db::settle_opened_vaults_with(std::sync::Arc::new(|pool| {
        Box::pin(async move { settle_music_refreshes(&pool).await })
    }));
    crate::db::vault_pools()
}

/// Settles Music refreshes a previous process left queued or running. Local refreshes run
/// only on desktop.
#[cfg(desktop)]
async fn settle_music_refreshes(pool: &sqlx::SqlitePool) -> Result<(), String> {
    let settled_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?
        .as_millis();
    let settled_at = i64::try_from(settled_at)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?;
    ganbaru_music_library::local_refresh::settle_interrupted(pool, settled_at)
        .await
        .map_err(|error| format!("settle interrupted music refreshes: {error}"))
}

/// Local Music refreshes do not run on mobile, so there is nothing to settle.
#[cfg(mobile)]
async fn settle_music_refreshes(_pool: &sqlx::SqlitePool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests;
