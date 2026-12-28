//! Composes Chat for the app and manages its contexts.

use crate::chat::context::{AgentRuns, ChatHost};
use tauri::{AppHandle, Manager};

#[cfg(desktop)]
mod browser;
#[cfg(desktop)]
mod events;
#[cfg(desktop)]
mod prompts;

/// Builds the Chat contexts and manages each of them for the commands. Runs during setup, after
/// device pairing is loaded and before anything that applies synced rows.
///
/// # Errors
///
/// Fails when a folder of the app cannot be resolved.
pub(super) fn compose(app: &AppHandle) -> Result<(), String> {
    let runs = AgentRuns::new(ChatHost {
        vault: crate::vault::access(app)?,
        person: crate::people::local_person(app)?,
        preferences: crate::vault::preference_service(app)?,
        focus: crate::focus_phase::of(app),
        #[cfg(desktop)]
        directories: directories(app)?,
        #[cfg(desktop)]
        drivers: std::sync::Arc::new(ganbaru_chat_providers::ProviderDriverRegistry),
        #[cfg(desktop)]
        events: std::sync::Arc::new(events::AppEvents(app.clone())),
        #[cfg(desktop)]
        prompts: std::sync::Arc::new(prompts::AppPrompts(app.clone())),
        #[cfg(desktop)]
        browser: std::sync::Arc::new(browser::AppBrowser(app.clone())),
        #[cfg(mobile)]
        remote_live_work: Some(crate::sync::chat_live::remote_live_work(
            crate::peers::handles::sync(app),
        )),
    });
    app.manage(runs.store().clone());
    #[cfg(desktop)]
    {
        app.manage(runs.providers().clone());
        app.manage(runs.workspaces().clone());
    }
    app.manage(runs);
    Ok(())
}

#[cfg(desktop)]
fn directories(app: &AppHandle) -> Result<crate::chat::context::ChatDirectories, String> {
    let paths = app.path();
    Ok(crate::chat::context::ChatDirectories {
        cache: paths
            .app_cache_dir()
            .map_err(|error| format!("find app cache directory: {error}"))?,
        local_data: paths
            .app_local_data_dir()
            .map_err(|error| format!("find app local data directory: {error}"))?,
        documents: paths.document_dir().ok(),
    })
}
