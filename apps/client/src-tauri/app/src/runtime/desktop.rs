use crate::system_command::{is_valid_relaunch_target, relaunch_target_path};
use crate::*;
use std::process::Stdio;
use std::sync::Arc;
use tauri::Manager;

#[cfg(target_os = "linux")]
mod main_window_reveal;

static PROCESS_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static MAIN_WINDOW_FRONTEND_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
const DELAYED_RELAUNCH_MS_ENV: &str = "GANBARU_DELAYED_RELAUNCH_MS";
const DELAYED_RELAUNCH_MAX_MS: u64 = 10 * 60 * 1000;
const MAIN_WINDOW_REVEAL_FALLBACK_MS: u64 = 15_000;
const EXIT_CLEANUP_IDLE: u8 = 0;
const EXIT_CLEANUP_RUNNING: u8 = 1;
const EXIT_CLEANUP_COMPLETE: u8 = 2;

struct DeferredExitCompletion {
    app: tauri::AppHandle,
    state: std::sync::Arc<std::sync::atomic::AtomicU8>,
    exit_code: i32,
}

impl Drop for DeferredExitCompletion {
    fn drop(&mut self) {
        self.state
            .store(EXIT_CLEANUP_COMPLETE, std::sync::atomic::Ordering::Release);
        self.app.exit(self.exit_code);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn raise_window_for_second_launch(app: &tauri::AppHandle) {
    if !MAIN_WINDOW_FRONTEND_READY.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    crate::app_windows::raise_app_window(app);
}

/// Shows the initialized main window. `background` is the RGB surface the page paints first; the
/// native window and WebView take it so no other color shows while the window maps or resizes.
///
/// Only the first page load shows and focuses the window. A page that reloads, or one that took
/// longer than the reveal fallback, finds it on screen already, and showing it again would hide a
/// WebView that is painting, which can leave the window on its last frame. A window the user closed
/// to the tray also stays there.
///
/// The page calls this once its first content is ready, so the timed work of the vault starts here.
#[tauri::command]
fn reveal_main_window(app: tauri::AppHandle, background: Option<[u8; 3]>) -> Result<(), String> {
    let revealed = show_revealed_main_window(&app, background);
    super::job_timers::start(&app);
    revealed
}

fn show_revealed_main_window(
    app: &tauri::AppHandle,
    background: Option<[u8; 3]>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window is unavailable".to_string())?;
    if let Some([red, green, blue]) = background
        && let Err(error) =
            window.set_background_color(Some(tauri::window::Color(red, green, blue, u8::MAX)))
    {
        eprintln!("failed to set the main window background: {error}");
    }
    if MAIN_WINDOW_FRONTEND_READY.load(Ordering::Acquire) || window.is_visible().unwrap_or(false) {
        MAIN_WINDOW_FRONTEND_READY.store(true, Ordering::Release);
        return Ok(());
    }
    show_initialized_main_window(app, &window)?;
    MAIN_WINDOW_FRONTEND_READY.store(true, Ordering::Release);
    window.set_focus().map_err(|error| error.to_string())
}

/// Shows the main window. On Linux a window configured to start maximized waits for the window
/// manager's maximize before its WebView appears, so the first frame paints at the final size.
fn show_initialized_main_window(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if app
        .config()
        .app
        .windows
        .iter()
        .any(|config| config.label == window.label() && config.maximized)
    {
        return main_window_reveal::show_after_initial_maximize(window);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    window.show().map_err(|error| error.to_string())
}

fn schedule_main_window_reveal_fallback(app: &tauri::AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(
            MAIN_WINDOW_REVEAL_FALLBACK_MS,
        ));
        if MAIN_WINDOW_FRONTEND_READY.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        eprintln!("frontend readiness timed out; revealing the main window");
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
}

#[tauri::command]
fn startup_elapsed_ms() -> u64 {
    PROCESS_START
        .get()
        .map(|start| start.elapsed().as_millis() as u64)
        .unwrap_or(0)
}

fn clear_distractions_enforcement_state_best_effort(app: &tauri::AppHandle, context: &str) {
    if let Err(error) = distractions::clear_distractions_enforcement_state(app) {
        eprintln!("failed to clear distraction enforcement state {context}: {error}");
    }
}

#[tauri::command]
fn toggle_devtools(window: tauri::WebviewWindow) -> Result<bool, String> {
    #[cfg(debug_assertions)]
    {
        if window.is_devtools_open() {
            window.close_devtools();
            Ok(false)
        } else {
            window.open_devtools();
            Ok(true)
        }
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = window;
        Err("DevTools are only available in development builds".to_string())
    }
}

#[tauri::command]
fn force_quit(
    app: tauri::AppHandle,
    overlays: tauri::State<'_, pomodoro::overlay::PomodoroOverlayState>,
) {
    if overlays.is_active() {
        overlays.focus(&app);
        return;
    }
    clear_distractions_enforcement_state_best_effort(&app, "before force quit");
    app.exit(0);
}

/// Move the database files (main, WAL, SHM) into a restorable rollback copy and
/// quit the app. Resets structured data without deleting the vault.
#[tauri::command]
async fn reset_database(app: tauri::AppHandle) -> Result<(), String> {
    let _transition = vault::quiescence::reserve_vault_transition()?;
    let writable_vault = vault::active_writable_vault_path(&app)?;
    distractions::runtime::stop_for_vault_replacement(&app).await?;
    distractions::clear_distractions_enforcement_state(&app)?;
    db::close_all_sqlite_pools(&app).await?;
    vault::rollbacks::move_database_to_rollback(writable_vault.as_ref(), chrono::Utc::now())?;

    app.exit(0);
    Ok(())
}

/// Request a fresh launch after completing native overlay cleanup.
#[tauri::command(async)]
fn restart_app(
    app: tauri::AppHandle,
    overlays: tauri::State<'_, pomodoro::overlay::PomodoroOverlayState>,
) {
    overlays.shutdown(&app);
    clear_distractions_enforcement_state_best_effort(&app, "before restart");
    app.request_restart();
}

/// Exit this process and let a short-lived helper reopen the app after a
/// fixed delay. The benchmark startup harness uses this so repeated launch
/// samples do not run as instant warm restarts.
#[tauri::command]
fn restart_app_after_delay(app: tauri::AppHandle, delay_ms: u64) -> Result<(), String> {
    spawn_delayed_relaunch_helper(delay_ms)?;
    clear_distractions_enforcement_state_best_effort(&app, "before delayed restart");
    app.exit(0);
    Ok(())
}

fn spawn_delayed_relaunch_helper(delay_ms: u64) -> Result<(), String> {
    let helper_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(helper_exe)
        .env(
            DELAYED_RELAUNCH_MS_ENV,
            delay_ms.min(DELAYED_RELAUNCH_MAX_MS).to_string(),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn parse_delayed_relaunch_ms(raw: &str) -> Option<u64> {
    raw.parse::<u64>()
        .ok()
        .map(|delay_ms| delay_ms.min(DELAYED_RELAUNCH_MAX_MS))
}

fn run_delayed_relaunch_helper_if_needed() -> bool {
    let Ok(delay_raw) = std::env::var(DELAYED_RELAUNCH_MS_ENV) else {
        return false;
    };
    let Some(delay_ms) = parse_delayed_relaunch_ms(&delay_raw) else {
        return false;
    };
    let Ok(helper_exe) = std::env::current_exe() else {
        return true;
    };
    let target = relaunch_target_path(&helper_exe);
    if !is_valid_relaunch_target(&target) {
        return true;
    }
    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
    let _ = std::process::Command::new(target)
        .env_remove(DELAYED_RELAUNCH_MS_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    true
}

/// Selects the operating-system credential store on the setup thread before any task opens an
/// entry. The keyring crate marks its store as selected before it finishes selecting it, so a
/// second thread opening an entry meanwhile fails with `NoDefaultStore`, and a failed selection
/// is never retried.
fn select_credential_store() {
    if let Err(error) = keyring::Entry::new(CREDENTIAL_STORE_SERVICE, CREDENTIAL_STORE_PROBE) {
        eprintln!("credential store is unavailable: {error}");
    }
}

/// Service and user of the entry that selects the credential store; it is never read or written.
const CREDENTIAL_STORE_SERVICE: &str = "com.ganbaru";
const CREDENTIAL_STORE_PROBE: &str = "store-selection";

pub fn run(context: tauri::Context<tauri::Wry>) {
    crate::chat::terminal::capture_launch_environment();
    crate::install_default_tls_crypto_provider();

    if run_delayed_relaunch_helper_if_needed() {
        return;
    }
    #[cfg(target_os = "linux")]
    if pomodoro::overlay::shortcut_watcher::run_if_requested() {
        return;
    }
    PROCESS_START.set(std::time::Instant::now()).ok();

    let app = benchmark::app_run::with_request_marker(tauri::Builder::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            raise_window_for_second_launch(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(navigation_guard::init())
        .manage(super::vault_pools().clone())
        .manage(updates::PendingUpdate::default())
        .manage(vault::write_fence::VaultWriteFence::default())
        .manage(Arc::<vault::preferences::PreferencesState>::default())
        .manage(ganbaru_peers::sync::lan::pairing::PairingManager::default())
        .manage(super::peers_host::events::SyncSubscribers::default())
        .manage(
            ganbaru_notes::transfers::notion_api_import::NotionApiImportCancellations::default(),
        )
        .manage(ganbaru_navigation::NavigationSessions::default())
        .manage(ganbaru_calendar::ics::PickedIcsFiles::default())
        .manage(sound_effects::AppSoundState::default())
        .manage(pomodoro::overlay::PomodoroOverlayState::default())
        .manage(music::player::MediaPlayerState::default())
        .manage(music::soundscape::SoundscapeEngineState::default())
        .manage(music::sync::RootRefreshScheduler::default())
        .manage(chat::preview::ChatBrowserManager::default())
        .plugin(tauri_plugin_dialog::init())
        .manage(file_drops::FileDrops::default())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let overlays = window.state::<pomodoro::overlay::PomodoroOverlayState>();
                if overlays.is_active() {
                    api.prevent_close();
                    overlays.focus(window);
                }
            }
            tauri::WindowEvent::Focused(true) if window.label() == "main" => {
                super::job_timers::wake(window.app_handle());
            }
            tauri::WindowEvent::Destroyed => {
                music::media_server::release_window_media(window);
                music::session::release_window_subscription(window.app_handle(), window.label());
                pomodoro::native_runtime::release_window_subscriptions(
                    window.app_handle(),
                    window.label(),
                );
            }
            _ => {}
        })
        // The `unstable` feature builds every page as a child webview, so file drops arrive as
        // webview events rather than window events.
        .on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                webview.state::<file_drops::FileDrops>().record(
                    webview.label(),
                    paths.clone(),
                    std::time::Instant::now(),
                );
            }
        })
        .invoke_handler(tauri::generate_handler![
            chat::commands::workspace::commands::projects_list_working_folders,
            chat::commands::workspace::commands::projects_list_working_folders_cached,
            chat::commands::workspace::commands::projects_add_external_working_folder,
            chat::commands::workspace::commands::projects_pick_working_folder,
            chat::commands::workspace::commands::projects_add_selected_working_folder,
            chat::commands::workspace::commands::projects_bind_selected_working_folder,
            chat::commands::workspace::commands::projects_rename_working_folder,
            chat::commands::workspace::commands::projects_locate_working_folder,
            chat::commands::workspace::commands::projects_decide_working_folder_trust,
            chat::commands::workspace::commands::projects_revoke_working_folder_trust,
            chat::commands::workspace::commands::projects_rebind_working_folder,
            chat::commands::workspace::commands::projects_unbind_working_folder,
            chat::commands::workspace::commands::projects_archive_working_folder,
            chat::commands::workspace::commands::projects_restore_working_folder,
            chat::commands::workspace::commands::projects_open_working_folder,
            chat::commands::workspace::commands::projects_remove_working_folder,
            chat::commands::workspace::commands::projects_recreate_managed_working_folder,
            chat::commands::workspace::commands::projects_remember_working_folder,
            chat::commands::workspace::commands::projects_last_working_folder,
            chat::commands::workspace::files::projects_list_working_folder_directory,
            chat::commands::workspace::files::projects_preview_working_folder_file,
            chat::commands::workspace::files::projects_save_working_folder_file,
            chat::commands::workspace::files::projects_save_working_folder_file_copy,
            chat::commands::workspace::files::projects_recreate_working_folder_file,
            chat::commands::workspace::files::projects_open_working_folder_file,
            chat::commands::workspace::observer::chat_watch_workspace,
            chat::commands::workspace::observer::chat_unwatch_workspace,
            chat::commands::execution_environment::chat_list_execution_environments,
            chat::commands::execution_environment::chat_create_worktree_environment,
            chat::commands::execution_environment::chat_read_thread_execution_environment,
            chat::commands::execution_environment::chat_remove_worktree_environment,
            chat::commands::review::chat_list_review_comments,
            chat::commands::review::chat_create_review_comment,
            chat::commands::review::chat_set_review_comment_resolved,
            chat::commands::review::chat_attach_review_comment,
            chat::commands::review::engine::chat_open_review,
            chat::commands::review::engine::chat_read_review_patches,
            chat::commands::review::engine::chat_apply_review_action,
            chat::commands::terminal_commands::chat_list_terminals,
            chat::commands::terminal_commands::chat_read_terminal_layout,
            chat::commands::terminal_commands::chat_save_terminal_panel_layout,
            chat::commands::terminal_commands::chat_terminal_acknowledge,
            chat::commands::terminal_commands::chat_terminal_attach,
            chat::commands::terminal_commands::chat_terminal_create,
            chat::commands::terminal_commands::chat_terminal_detach,
            chat::commands::terminal_commands::chat_terminal_snapshot,
            chat::commands::terminal_commands::chat_terminal_input,
            chat::commands::terminal_commands::chat_terminal_resize,
            chat::commands::terminal_commands::chat_terminal_close,
            chat::commands::checkpoint_commands::chat_run_checkpoint_cleanup,
            chat::commands::diagnostics_commands::chat_read_diagnostics,
            chat::commands::diagnostics_commands::chat_update_diagnostic_preferences,
            chat::commands::diagnostics_commands::chat_delete_diagnostics,
            chat::commands::diagnostics_commands::chat_export_redacted_diagnostics,
            chat::commands::diagnostics_commands::chat_stop_all_processes,
            chat::commands::diagnostics_commands::chat_list_processes,
            chat::commands::diagnostics_commands::chat_stop_process,
            chat::commands::diagnostics_commands::chat_rebuild_projections,
            chat::commands::restore_commands::chat_preview_checkpoint_restore,
            chat::commands::restore_commands::chat_execute_checkpoint_restore,
            chat::commands::settings_commands::chat_read_settings,
            chat::commands::settings_commands::chat_discover_default_providers,
            chat::commands::settings_commands::chat_set_last_selected_thread,
            chat::commands::settings_commands::chat_save_provider,
            chat::commands::settings_commands::chat_set_provider_enabled,
            chat::commands::settings_commands::chat_remove_provider,
            chat::commands::settings_commands::chat_test_provider,
            chat::commands::settings_commands::chat_confirm_provider_runtime,
            chat::commands::settings_commands::chat_probe_provider,
            chat::commands::acp_registry::chat_read_acp_registry,
            chat::commands::acp_registry::chat_read_acp_registry_icons,
            chat::commands::provider_updates::chat_check_provider_updates,
            chat::commands::provider_updates::chat_run_provider_update,
            chat::commands::settings_commands::chat_refresh_all_providers,
            chat::commands::settings_commands::chat_refresh_provider_models,
            chat::commands::settings_commands::chat_update_behavior,
            chat::commands::settings_commands::chat_update_panels,
            chat::commands::settings_commands::chat_set_working_folder_provider_preference,
            chat::commands::settings_commands::chat_remember_composer_selection,
            chat::commands::settings_commands::chat_replace_credential,
            chat::commands::settings_commands::chat_remove_credential,
            chat::commands::settings_commands::chat_pick_provider_executable,
            chat::commands::settings_commands::chat_pick_provider_home,
            chat::commands::provider_files::chat_read_provider_files,
            chat::commands::provider_files::chat_save_provider_file,
            chat::commands::channels::chat_list_channels,
            chat::commands::conflicts::chat_conflicts,
            chat::commands::conflicts::chat_resolve_conflict,
            chat::commands::provenance::chat_message_provenance,
            chat::commands::channels::chat_list_navigation_channels,
            chat::commands::channels::chat_search_reference_items,
            chat::commands::channels::chat_read_channel,
            chat::commands::channels::chat_read_local_participant_id,
            chat::commands::channels::chat_create_channel,
            chat::commands::channels::chat_update_channel_details,
            chat::commands::channels::chat_archive_channel,
            chat::commands::channels::chat_restore_channel,
            chat::commands::channels::chat_delete_channel,
            chat::commands::channels::chat_set_channel_read,
            chat::commands::organization::chat_list_agents,
            chat::commands::organization::chat_read_agent,
            chat::commands::usage_summaries::chat_read_agent_usage,
            chat::commands::organization::chat_create_agent,
            chat::commands::organization::chat_set_agent_policy,
            chat::commands::organization::chat_archive_agent,
            chat::commands::organization::chat_remove_custom_agent,
            chat::commands::organization::chat_restore_custom_agent,
            chat::commands::organization::access::chat_read_app_agent_settings,
            chat::commands::organization::access::chat_update_app_agent_settings,
            chat::commands::organization::access::chat_read_project_agent_settings,
            chat::commands::organization::access::chat_update_project_agent_settings,
            chat::commands::organization::access::chat_read_channel_agent_settings,
            chat::commands::organization::access::chat_update_channel_agent_settings,
            chat::commands::organization::access::chat_add_channel_agent,
            chat::commands::organization::access::chat_remove_channel_agent,
            chat::commands::organization::access::chat_read_channel_roster,
            chat::commands::organization::access::chat_list_assignment_targets,
            chat::commands::organization::access::chat_preview_channel_membership_removal,
            chat::commands::scratch::commands::chat_list_scratch_scopes,
            chat::commands::scratch::commands::chat_browse_scratch_generation,
            chat::commands::scratch::commands::chat_promote_scratch_file,
            chat::commands::scratch::commands::chat_preview_scratch_cleanup,
            chat::commands::scratch::commands::chat_cleanup_scratch,
            chat::commands::scratch::commands::chat_read_scratch_reclaim_report,
            chat::commands::organization::chat_read_project_primary_working_folder,
            chat::commands::organization::chat_set_project_primary_working_folder,
            chat::commands::organization::chat_post_message,
            chat::commands::organization::chat_schedule_message,
            chat::commands::organization::chat_confirm_schedule_proposal,
            chat::commands::organization::chat_dismiss_schedule_proposal,
            chat::commands::organization::chat_read_schedule_proposal_states,
            chat::commands::organization::chat_confirm_push_request,
            chat::commands::organization::chat_read_push_request_states,
            chat::commands::organization::chat_list_push_approvals,
            chat::commands::organization::chat_revoke_push_approval,
            chat::commands::organization::chat_list_remembered_approvals,
            chat::commands::organization::chat_revoke_remembered_approval,
            chat::commands::organization::chat_list_channel_notes,
            chat::commands::organization::chat_create_channel_note,
            chat::commands::organization::chat_update_channel_note,
            chat::commands::organization::chat_delete_channel_note,
            chat::commands::organization::chat_accept_note_proposal,
            chat::commands::organization::chat_dismiss_note_proposal,
            chat::commands::organization::chat_read_note_proposal_states,
            chat::commands::organization::chat_list_scheduled_messages,
            chat::commands::organization::chat_cancel_scheduled_message,
            chat::commands::organization::chat_retry_scheduled_message,
            chat::commands::organization::chat_update_scheduled_message,
            chat::commands::organization::chat_send_scheduled_message_now,
            chat::commands::quiet_periods::chat_read_quiet_periods,
            chat::commands::quiet_periods::chat_save_quiet_periods,
            chat::commands::quiet_periods::chat_read_quiet_state,
            chat::commands::organization::chat_read_channel_page,
            chat::commands::organization::direct::chat_read_direct_conversation_page,
            chat::commands::organization::direct::chat_post_direct_message,
            chat::commands::organization::direct::chat_schedule_direct_message,
            chat::commands::organization::direct::chat_list_scheduled_direct_messages,
            chat::commands::organization::direct::chat_set_direct_conversation_read,
            chat::commands::organization::message_edits::chat_edit_message,
            chat::commands::organization::message_edits::chat_delete_message,
            chat::commands::organization::reactions::chat_toggle_message_reaction,
            chat::commands::organization::people::chat_list_conversation_people,
            chat::commands::organization::notices::chat_list_personal_notices,
            chat::commands::organization::chat_read_reply_thread_page,
            chat::commands::organization::chat_search_messages,
            chat::commands::organization::chat_cancel_assignment,
            chat::commands::organization::chat_list_assignment_inputs,
            chat::commands::organization::chat_list_review_queue,
            chat::commands::organization::chat_edit_assignment_input,
            chat::commands::organization::chat_cancel_assignment_input,
            chat::commands::organization::chat_set_assignment_input_held,
            chat::commands::organization::chat_steer_assignment_input,
            chat::commands::organization::chat_reorder_assignment_inputs,
            chat::commands::organization::chat_review_assignment,
            chat::commands::organization::chat_retry_assignment,
            chat::commands::organization::chat_start_mentioned_assignment,
            chat::commands::organization::chat_recover_assignment_dispatch_jobs,
            chat::commands::threads::chat_list_thread_window,
            chat::commands::threads::chat_read_thread_shell,
            chat::commands::threads::chat_read_timeline_page,
            chat::commands::threads::chat_read_timeline_turn,
            chat::commands::threads::chat_read_timeline_since,
            chat::commands::threads::chat_read_activity_detail,
            chat::commands::threads::chat_fork_thread,
            chat::commands::threads::chat_open_external_url,
            chat::commands::threads::chat_rename_thread,
            chat::commands::threads::chat_set_thread_read,
            chat::commands::threads::chat_archive_thread,
            chat::commands::threads::chat_restore_thread,
            chat::commands::threads::chat_delete_thread_permanently,
            chat::commands::git::chat_git_status,
            chat::commands::git::chat_read_commit_draft_context,
            chat::commands::git::chat_read_change_request_draft_context,
            chat::commands::git::chat_git_stage,
            chat::commands::git::chat_git_unstage,
            chat::commands::git::chat_git_commit,
            chat::commands::git::chat_git_fetch,
            chat::commands::git::chat_git_pull,
            chat::commands::git::chat_git_push,
            chat::commands::git::chat_git_initialize,
            chat::commands::git::chat_git_clone,
            chat::commands::git::chat_git_discard,
            chat::commands::source_control::chat_discover_source_control,
            chat::commands::source_control::chat_list_hosted_change_requests,
            chat::commands::source_control::chat_create_hosted_change_request,
            chat::commands::source_control::chat_checkout_hosted_change_request,
            chat::commands::source_control::chat_configure_bitbucket_credential,
            chat::commands::source_control::chat_remove_bitbucket_credential,
            chat::preview::chat_browser_status,
            chat::preview::chat_browser_discover_servers,
            chat::preview::chat_browser_open,
            chat::preview::chat_browser_navigate,
            chat::preview::chat_browser_resize,
            chat::preview::chat_browser_set_visible,
            chat::preview::chat_browser_back,
            chat::preview::chat_browser_forward,
            chat::preview::chat_browser_refresh,
            chat::preview::chat_browser_screenshot,
            chat::preview::chat_browser_recording_start,
            chat::preview::chat_browser_recording_stop,
            chat::preview::chat_browser_close,
            chat::preview::model_access::chat_browser_model_origins,
            chat::preview::model_access::chat_browser_allow_model_origin,
            chat::preview::model_access::chat_browser_revoke_model_origin,
            chat::preview::approvals::chat_browser_pending_approval,
            chat::preview::approvals::chat_browser_resolve_approval,
            chat::preview::data_store::chat_browser_clear_data,
            chat::commands::drafts::chat_save_draft,
            chat::commands::drafts::chat_read_draft,
            chat::commands::drafts::chat_delete_draft,
            chat::commands::secrets::chat_provide_secret,
            chat::commands::secrets::chat_decline_secret,
            chat::commands::secrets::chat_list_secret_requests,
            chat::commands::attachment_commands::chat_import_image,
            chat::commands::interaction_commands::chat_pick_images,
            chat::commands::attachment_commands::chat_attachment_data_url,
            chat::commands::attachment_commands::chat_read_attachments,
            chat::commands::attachment_commands::chat_import_text_snippet,
            chat::commands::interaction_commands::chat_search_working_folder_paths,
            chat::commands::interaction_commands::chat_validate_working_folder_mentions,
            chat::commands::interaction_commands::chat_list_prompt_catalog,
            chat::commands::interaction_commands::chat_recover_interrupted_turns,
            chat::commands::interaction_commands::chat_read_interaction_state,
            chat::commands::interaction_commands::chat_compact_context,
            chat::commands::interaction_commands::chat_read_mcp_status,
            chat::commands::interaction_commands::chat_set_full_access_trust,
            chat::commands::interaction_commands::chat_has_full_access_trust,
            chat::commands::interaction_commands::chat_save_queued_followup,
            chat::commands::interaction_commands::chat_cancel_queued_followup,
            chat::commands::interaction_commands::chat_mark_queued_followup_dispatched,
            chat::commands::interaction_commands::chat_read_user_input_draft,
            chat::commands::interaction_commands::chat_save_user_input_draft,
            chat::commands::interaction_commands::chat_stop_session,
            chat::commands::send_commands::chat_send_turn,
            chat::commands::send_commands::chat_steer_turn,
            chat::commands::send_commands::chat_resolve_approval,
            chat::commands::send_commands::chat_resolve_user_input,
            notifications::desktop::show_event_notification,
            notifications::desktop::show_notes_notification,
            notifications::desktop::show_chat_notification,
            notifications::desktop::show_collaboration_notification,
            notifications::desktop::show_list_notification,
            tray::tray_set_unread_notifications,
            notifications::desktop::show_project_task_notification,
            notifications::desktop::show_quick_note_notification,
            notifications::desktop::show_benchmark_notification,
            pomodoro::overlay::dismiss_pomodoro_completion,
            music::music_pick_artwork_file,
            music::music_pick_and_read_interchange_file,
            music::music_artwork_data_url,
            music::music_artwork_asset_data_url,
            music::music_embedded_artwork_data_url,
            music::library::commands::music_library_start_local_refresh,
            music::library::commands::music_library_refresh_progress,
            music::library::commands::music_library_cancel_refresh,
            music::library::commands::music_link_read,
            music::library::commands::music_library_upsert_youtube_video,
            music::library::commands::music_library_youtube_duplicate_count,
            music::library::commands::music_library_apply_youtube_playlist_snapshot,
            music::library::commands::music_library_upsert_spotify_track,
            music::library::commands::music_library_spotify_duplicate_count,
            music::library::commands::music_library_apply_spotify_playlist_snapshot,
            music::library::commands::music_library_create_relink_plan,
            music::library::commands::music_library_relink_plan_entries,
            music::library::commands::music_library_apply_relink_plan,
            music::library::commands::music_library_cancel_relink_plan,
            music::library::commands::music_library_source_removal_impact,
            music::library::commands::music_library_remove_source,
            music::library::commands::music_library_create_playlist,
            music::library::commands::music_library_update_playlist,
            music::library::commands::music_library_reorder_playlists,
            music::library::commands::music_library_duplicate_playlist,
            music::library::commands::music_library_playlist_delete_impact,
            music::library::commands::music_library_delete_playlist,
            music::library::commands::music_library_set_review_state,
            music::library::commands::music_library_set_metadata_overrides,
            music::library::commands::music_library_set_item_signals,
            music::library::commands::music_library_upsert_memberships,
            music::library::commands::music_library_bulk_edit_memberships,
            music::library::commands::music_library_membership_matrix,
            music::library::commands::music_library_reorder_playlist,
            music::library::commands::music_library_playlist_playback_entries,
            music::library::commands::music_library_context_assignments,
            music::library::commands::music_library_bulk_set_review_state,
            music::library::commands::music_library_apply_review_selection,
            music::library::commands::music_library_bulk_snooze,
            music::library::commands::music_library_save_advanced_membership,
            music::library::commands::music_library_remove_memberships,
            music::library::commands::music_library_remove_snooze,
            music::library::commands::music_library_preview_transfer,
            music::library::commands::music_library_commit_transfer,
            music::library::commands::music_library_export_transfer,
            music::library::commands::music_library_item_window,
            music::library::commands::music_library_playlist_summaries,
            music::library::commands::music_library_source_summaries,
            music::library::commands::music_library_issues,
            music::library::commands::music_library_inspector_detail,
            music::library::commands::music_library_local_roots,
            music::library::commands::music_library_create_local_root,
            music::library::commands::music_library_preview_item_repair,
            music::library::commands::music_library_apply_item_repair,
            music::library::commands::music_library_undo_item_repair,
            music::library::commands::music_library_source_collections,
            music::library::commands::music_library_playlist_detail,
            music::library::commands::music_library_soundscapes,
            music::library::commands::music_library_soundscape_presets,
            music::library::commands::music_library_upsert_soundscape_preset,
            music::library::commands::music_library_remove_soundscape_preset,
            music::library::commands::music_library_set_soundscape_preset_level,
            music::library::commands::music_library_upsert_soundscape,
            music::library::commands::music_library_remove_soundscape,
            music::library::commands::music_library_soundscape_state,
            music::library::commands::music_library_update_soundscape_state,
            music::root_bindings::music_local_root_bindings,
            music::root_bindings::music_local_root_devices,
            music::root_bindings::music_set_local_root_binding,
            music::root_bindings::music_clear_local_root_binding,
            music::music_pick_media_folder,
            music::music_detect_default_folder,
            music::music_pick_root_binding_folder,
            music::music_pick_media_file,
            music::music_pick_soundscape_file,
            music::media_server::music_register_track_artwork,
            music::media_server::music_register_media_file,
            music::media_server::music_retain_hosted_media,
            music::music_reveal_local_file,
            music::session::runtime::music_session_start,
            music::session::runtime::music_session_command,
            music::session::runtime::music_session_snapshot,
            music::session::runtime::music_session_observe,
            music::session::runtime::music_session_host,
            music::session::runtime::music_session_subscribe,
            music::session::runtime::music_session_read_frame,
            music::session::runtime::music_session_acknowledge,
            music::session::runtime::music_session_unsubscribe,
            music::youtube::metadata::music_youtube_metadata,
            music::youtube::thumbnail::music_youtube_thumbnail,
            music::spotify::music_spotify_cover,
            music::spotify::short_link::music_spotify_short_link,
            music::youtube_tab::music_tab_read_playlist,
            music::youtube_tab::music_tab_read_song,
            music::youtube_tab::music_tab_cancel_read,
            music::youtube_tab::music_tab_show,
            music::player::media_player_probe,
            music::soundscape::music_soundscape_start,
            music::soundscape::music_soundscape_pause,
            music::soundscape::music_soundscape_resume,
            music::soundscape::music_soundscape_stop,
            music::soundscape::music_soundscape_set_preset_level,
            music::soundscape::music_soundscape_set_levels,
            music::soundscape::music_soundscape_recover,
            music::soundscape::music_soundscape_snapshot,
            force_quit,
            reset_database,
            benchmark::read_benchmark_state,
            benchmark::write_benchmark_state,
            benchmark::clear_benchmark_state,
            benchmark::prepare_benchmark_db,
            benchmark::teardown_benchmark_db,
            benchmark::select_database_target,
            benchmark::seed::benchmark_seed_pomodoro_history,
            benchmark::seed::benchmark_seed_dense_music_library,
            benchmark::seed::benchmark_seed_chat_timeline,
            benchmark::seed::benchmark_replay_chat_stream,
            benchmark::app_run::benchmark_app_run_claim,
            benchmark::app_run::benchmark_app_run_report,
            restart_app,
            updates::updater_install_context,
            updates::updates_check,
            updates::updates_install,
            updates::updates_install_package,
            restart_app_after_delay,
            toggle_devtools,
            benchmark::memory::memory_report,
            startup_elapsed_ms,
            reveal_main_window,
            crate::app_windows::app_window_open_tab,
            vault::vault_default_location,
            vault::vault_use_default,
            vault::vault_release_starter,
            vault::vault_active_info,
            vault::commands::vault_database_rollbacks,
            vault::commands::vault_restore_database_rollback,
            vault::commands::vault_dismiss_database_rollback,
            vault::vault_lock_status,
            sync::commands::lan::sync_create_pairing_invitation,
            #[cfg(target_os = "linux")]
            sync::commands::lan::sync_grant_network_access,
            #[cfg(target_os = "linux")]
            sync::commands::lan::sync_revoke_network_access,
            sync::commands::lan::sync_decode_pairing_qr,
            sync::commands::lan::sync_enroll,
            sync::commands::lan::sync_enrollment_code,
            sync::commands::lan::sync_suggested_device_name,
            sync::commands::lan::sync_pairing_status,
            sync::commands::lan::sync_leave,
            sync::commands::lan::sync_respond_enrollment,
            sync::commands::receiver::sync_request_snapshot,
            sync::commands::lan::sync_recover_local_copy,
            sync::commands::receiver::sync_device_status,
            sync::commands::receiver::sync_cancel_join,
            sync::commands::receiver::sync_pick_join_folder,
            sync::commands::receiver::sync_reset_join_folder,
            vault::vault_pick_create,
            vault::vault_pick_open,
            vault::vault_reveal_active,
            vault::vault_read_config,
            vault::vault_patch_config,
            vault::vault_pick_and_read_ics_import,
            vault::vault_pick_and_read_theme_json,
            vault::vault_pick_and_write_theme_json,
            vault::vault_pick_and_write_recovery_kit,
            vault::commands::vault_backup_to_file,
            vault::commands::vault_automatic_backup_status,
            vault::commands::vault_automatic_backup_configure,
            vault::commands::vault_automatic_backup_choose_folder,
            vault::commands::vault_automatic_backup_reset_folder,
            vault::commands::vault_automatic_backup_run_now,
            vault::commands::vault_inspect_backup,
            vault::commands::vault_restore_backup,
            calendar::reads::calendar_load_window,
            calendar::reads::calendar_load_native_window,
            calendar::reads::calendar_load_native_focus_window,
            calendar::reads::calendar_load_native_notification_window,
            calendar::reads::calendar_load_panel_event,
            calendar::reads::calendar_load_full_event,
            calendar::export::calendar_export_ics,
            calendar::events::preview::calendar_preview_edit,
            calendar::events::commit::calendar_commit_edit,
            pomodoro::native_runtime::calendar_edit::calendar_dismiss_delete_undo,
            calendar::import::calendar_bulk_import,
            calendar::import::calendar_import_picked_ics,
            calendar::calendars::calendar_list_calendars,
            calendar::calendars::calendar_find_imported_calendar,
            calendar::calendars::calendar_count_events,
            calendar::calendars::calendar_add_calendar,
            calendar::calendars::calendar_set_visibility,
            calendar::calendars::calendar_remove_calendar,
            calendar::conflicts::calendar_conflicts,
            calendar::conflicts::calendar_resolve_conflict,
            themes::themes_load_all,
            pomodoro::pomodoro_load_segments_for_events,
            pomodoro::focus_device_activity,
            pomodoro::native_runtime::focus_snapshot,
            pomodoro::native_runtime::focus_command,
            pomodoro::native_runtime::focus_idle_overlay_visible,
            pomodoro::native_runtime::focus_subscribe,
            pomodoro::native_runtime::focus_renew_subscription,
            pomodoro::native_runtime::focus_unsubscribe,
            pomodoro::native_runtime::focus_notification_copy,
            projects::workspace::projects_load_workspace,
            projects::workspace::projects_refresh_workspace,
            projects::workspace::projects_load_task_view,
            projects::workspace::projects_load_task_detail,
            projects::workspace::projects_load_optional_data,
            projects::structure_commands::projects_create_group,
            projects::structure_commands::projects_update_group,
            projects::structure_commands::projects_delete_group,
            projects::structure_commands::projects_save_event_defaults,
            projects::structure_commands::projects_set_group_collapsed,
            projects::structure_commands::projects_reorder_groups,
            projects::structure_commands::projects_reorder_group_projects,
            projects::project_commands::projects_create_project,
            projects::project_commands::projects_update_project,
            projects::project_commands::projects_set_project_lifecycle,
            projects::project_commands::projects_update_notes_settings,
            projects::project_commands::projects_delete_project,
            projects::structure_commands::projects_create_section,
            projects::structure_commands::projects_update_section,
            projects::structure_commands::projects_set_section_lifecycle,
            projects::structure_commands::projects_create_status,
            projects::structure_commands::projects_update_status,
            projects::structure_commands::projects_delete_status,
            projects::structure_commands::projects_create_priority,
            projects::structure_commands::projects_update_priority,
            projects::structure_commands::projects_delete_priority,
            projects::task_commands::projects_create_task,
            projects::task_commands::projects_create_checklist_item,
            projects::task_commands::projects_update_checklist_item,
            projects::task_commands::projects_delete_checklist_item,
            projects::structure_commands::projects_create_tag,
            projects::structure_commands::projects_update_tag,
            projects::structure_commands::projects_delete_tag,
            projects::relationship_commands::projects_link_task_tag,
            projects::relationship_commands::projects_unlink_task_tag,
            projects::relationship_commands::projects_add_task_person,
            projects::agents::projects_agents,
            projects::agents::projects_add_agent,
            projects::agents::projects_agent_removal_preview,
            projects::agents::projects_remove_agent,
            projects::task_agents::projects_task_agents,
            projects::relationship_commands::projects_remove_task_person,
            projects::custom_fields::projects_create_custom_field,
            projects::custom_fields::projects_update_custom_field,
            projects::custom_fields::projects_delete_custom_field,
            projects::custom_fields::projects_create_custom_field_option,
            projects::custom_fields::projects_update_custom_field_option,
            projects::custom_fields::projects_delete_custom_field_option,
            projects::custom_fields::projects_update_custom_field_value,
            projects::relationship_commands::projects_link_task_event,
            projects::relationship_commands::projects_unlink_task_event,
            projects::relationship_commands::projects_search_linkable_events,
            projects::conflicts::projects_conflicts,
            projects::conflicts::projects_resolve_conflict,
            notes::people_property::notes_people_candidates,
            notes::conflicts::notes_conflicts,
            notes::conflicts::notes_resolve_conflict,
            notes::conflicts::notes_change_block_text,
            notes::conflicts::notes_record_set_aside_edit,
            notes::conflicts::notes_merge_block_text,
            notes::conflicts::notes_preview_mismatched_value,
            notes::conflicts::notes_settle_mismatched_value,
            projects::relationship_commands::projects_create_task_dependency,
            projects::relationship_commands::projects_delete_task_dependency,
            projects::task_commands::projects_update_task,
            projects::task_commands::projects_list_upcoming_task_reminders,
            projects::task_bulk::projects_apply_task_bulk,
            projects::task_copy::projects_copy_task,
            projects::reorder::projects_reorder_item,
            projects::dependency_cascade::projects_preview_dependency_cascade,
            projects::dependency_cascade::projects_apply_dependency_cascade,
            projects::preferences::projects_upsert_view_preference,
            projects::views::projects_create_view,
            projects::views::projects_rename_view,
            projects::views::projects_reorder_views,
            projects::views::projects_delete_view,
            projects::emojis::projects_create_custom_emoji,
            projects::emojis::projects_delete_custom_emoji,
            navigation::navigation_search_open,
            navigation::navigation_search_update,
            navigation::navigation_search_query,
            navigation::navigation_search_close,
            navigation::navigation_filter_names,
            notes::notes_load_workspace_shell,
            notes::notes_count_project_pages,
            notes::notes_list_trashed_pages,
            notes::notes_list_archived_pages,
            notes::notes_list_sidebar_pages,
            notes::notes_list_folders,
            chat::commands::working_markdown::notes_list_working_markdown,
            chat::commands::working_markdown::notes_read_working_markdown,
            chat::commands::working_markdown::notes_save_working_markdown,
            chat::commands::working_markdown::notes_open_working_markdown,
            notes::notes_create_folder,
            notes::notes_update_folder,
            notes::notes_delete_folder,
            notes::notes_list_backlinks,
            notes::external_links::notes_open_external_url,
            notes::notes_page_breadcrumb,
            notes::notes_page_location,
            notes::notes_page_project,
            notes::notes_page_shared_roots,
            notes::notes_page_move_spaces,
            notes::notes_block_move_crosses_spaces,
            notes::notes_list_mention_scope,
            notes::notes_search,
            notes::notes_list_page_aliases,
            notes::notes_add_page_alias,
            notes::notes_delete_page_alias,
            notes::notes_list_unresolved_links,
            notes::notes_resolve_unresolved_link,
            notes::notes_import_html_page,
            notes::notes_import_notion_api,
            notes::notes_cancel_notion_api_import,
            notes::notes_import_notion_export_folder,
            notes::notes_pick_and_write_html_archive,
            notes::notes_pick_and_write_json_graph,
            notes::notes_pick_and_write_agent_bridge,
            notes::notes_local_user,
            notes::notes_list_page_templates,
            notes::notes_create_page_template_from_page,
            notes::notes_apply_page_template,
            notes::notes_update_page_template,
            notes::notes_duplicate_page_template,
            notes::notes_delete_page_template,
            notes::notes_load_page_history_settings,
            notes::notes_update_page_history_settings,
            notes::notes_list_page_history_snapshots,
            notes::notes_load_page_history_snapshot,
            notes::notes_restore_page_history_snapshot,
            notes::notes_copy_page_history_blocks,
            notes::project_history::schedule::notes_initialize_project_history,
            notes::project_history::reads::notes_list_project_history_versions,
            notes::project_history::reads::notes_load_project_history_tree,
            notes::project_history::reads::notes_load_project_history_page,
            notes::project_history::retention::notes_history_retention_impact,
            notes::project_history::retention::notes_prune_project_history,
            notes::project_history::commands::notes_preview_project_history_restore,
            notes::project_history::commands::notes_restore_project_history_version,
            notes::notes_list_comments,
            notes::notes_mark_comment_threads_read,
            notes::notes_create_comment,
            notes::notes_update_comment,
            notes::notes_delete_comment,
            notes::notes_resolve_comment_thread,
            notes::notes_toggle_comment_reaction,
            notes::notes_set_comment_thread_muted,
            notes::notes_list_suggestions,
            notes::notes_create_suggestion,
            notes::notes_accept_suggestion,
            notes::notes_reject_suggestion,
            notes::notes_list_pending_mention_notifications,
            notes::notes_list_recent_mentions,
            notes::notes_mark_mention_notifications_delivered,
            notes::notes_get_page_notification_settings,
            notes::notes_set_page_notification_level,
            notes::notes_create_page,
            notes::notes_create_child_page_from_block,
            notes::notes_create_database,
            notes::notes_database_reference,
            notes::notes_set_database_editing_lock,
            notes::notes_create_data_source,
            notes::notes_attach_data_source,
            notes::notes_apply_data_source_property_action,
            notes::notes_duplicate_database,
            notes::notes_create_linked_database_view,
            notes::notes_rename_database,
            notes::notes_list_database_views,
            notes::notes_duplicate_database_view,
            notes::notes_rename_database_view,
            notes::notes_reorder_database_views,
            notes::notes_delete_database_view,
            notes::notes_list_data_sources,
            notes::notes_data_source_schema,
            notes::notes_update_data_source_schema,
            notes::notes_list_data_source_row_pages,
            notes::notes_create_data_source_row_page,
            notes::notes_import_data_source_csv,
            notes::notes_pick_and_write_data_source_csv,
            notes::notes_list_data_source_templates,
            notes::notes_create_data_source_template_from_row,
            notes::notes_apply_data_source_template,
            notes::notes_delete_data_source_template,
            notes::notes_data_source_table_view,
            notes::notes_update_data_source_table_view,
            notes::notes_update_data_source_row_property,
            notes::notes_update_data_source_rows_property,
            notes::notes_create_data_source_subitem,
            notes::notes_update_data_source_row_parent,
            notes::notes_get_data_source_row_page_context,
            notes::notes_click_data_source_button,
            notes::notes_data_source_board_view,
            notes::notes_update_data_source_board_view,
            notes::notes_move_data_source_board_row,
            notes::notes_data_source_gallery_view,
            notes::notes_update_data_source_gallery_view,
            notes::notes_data_source_list_view,
            notes::notes_update_data_source_list_view,
            notes::notes_data_source_calendar_view,
            notes::notes_update_data_source_calendar_view,
            notes::notes_data_source_timeline_view,
            notes::notes_update_data_source_timeline_view,
            notes::notes_duplicate_page,
            notes::notes_move_page,
            notes::notes_update_page,
            notes::notes_pick_page_cover_file,
            notes::notes_save_page_cover_data_url,
            notes::notes_page_cover_asset_data_url,
            notes::notes_pick_file_asset,
            notes::notes_file_asset_data_url,
            notes::notes_pick_page_icon_file,
            notes::notes_save_page_icon_data_url,
            notes::notes_page_icon_asset_data_url,
            notes::notes_trash_page,
            notes::notes_archive_page,
            notes::notes_permanently_delete_page,
            notes::notes_load_page,
            notes::notes_open_page,
            notes::notes_block_frontier,
            notes::notes_block_outline_frontier,
            notes::notes_hydrate_blocks,
            notes::notes_block_children,
            notes::notes_append_block_children,
            notes::notes_update_block,
            notes::notes_apply_compound_edit,
            notes::notes_trash_block,
            notes::notes_trash_blocks,
            notes::notes_move_block,
            notes::notes_load_undo_state,
            notes::notes_save_undo_state,
            notes::notes_clear_undo_state,
            quick_notes::quick_notes_list,
            quick_notes::quick_notes_load,
            quick_notes::quick_notes_create,
            quick_notes::quick_notes_update,
            quick_notes::quick_notes_save_checklist,
            quick_notes::quick_notes_add_reminder,
            quick_notes::quick_notes_remove_reminder,
            quick_notes::quick_notes_upcoming_reminders,
            quick_notes::quick_notes_set_pinned,
            quick_notes::quick_notes_reorder,
            quick_notes::quick_notes_archive,
            quick_notes::quick_notes_unarchive,
            quick_notes::quick_notes_trash,
            quick_notes::quick_notes_restore,
            quick_notes::quick_notes_delete_permanently,
            quick_notes::quick_notes_empty_trash,
            quick_notes::quick_notes_list_tags,
            quick_notes::quick_notes_create_tag,
            quick_notes::quick_notes_update_tag,
            quick_notes::quick_notes_reorder_tag,
            quick_notes::quick_notes_delete_tag,
            quick_notes::quick_notes_conflict,
            quick_notes::quick_notes_resolve_conflict,
            quick_notes::quick_notes_import_image,
            quick_notes::quick_notes_read_image,
            quick_notes::quick_notes_import_recording,
            quick_notes::quick_notes_read_recording,
            #[cfg(target_os = "linux")]
            quick_notes::quick_notes_recording_cancel,
            #[cfg(target_os = "linux")]
            quick_notes::quick_notes_recording_finish,
            #[cfg(target_os = "linux")]
            quick_notes::quick_notes_recording_inputs,
            #[cfg(target_os = "linux")]
            quick_notes::quick_notes_recording_start,
            quick_notes::quick_notes_pick_images,
            quick_notes::quick_notes_paste_clipboard_image,
            quick_notes::quick_notes_import_dropped_images,
            quick_notes::quick_notes_download_image,
            crate::sync::commands::sync_status,
            crate::sync::commands::sync_subscribe,
            crate::sync::commands::sync_unsubscribe,
            crate::sync::commands::sync_now,
            crate::sync::commands::sync_set_paused,
            crate::sync::commands::sync_recovery_list,
            crate::sync::commands::sync_recovery_restore,
            crate::sync::commands::sync_recovery_discard,
            crate::sync::commands::sync_reset_state,
            crate::sync::commands::sync_quarantine_list,
            crate::sync::commands::sync_quarantine_device,
            crate::sync::commands::sync_quarantine_lift,
            crate::sync::commands::server_join::sync_recover_through_server,
            crate::sync::commands::server_join::sync_decode_server_qr,
            crate::sync::commands::server_join::sync_join_through_server,
            crate::sync::commands::sync_take_anchor,
            crate::sync::commands::sync_promote_device,
            crate::sync::commands::sync_regenerate_recovery_kit,
            crate::sync::commands::sync_rotate_recovery_kit,
            crate::sync::commands::sync_recovery_kit_state,
            crate::sync::commands::sync_create_recovery_kit,
            crate::sync::commands::sync_recovery_kit_saved,
            crate::sync::commands::sync_use_recovery_kit,
            crate::sync::commands::sync_force_anchor,
            crate::sync::commands::sync_contest_yield,
            crate::sync::commands::sync_contest_object,
            crate::sync::commands::sync_contests,
            crate::sync::commands::sync_records_resume,
            crate::sync::commands::sync_authority,
            crate::sync::commands::sync_outbox_list,
            crate::sync::commands::sync_late_changes,
            crate::sync::commands::sync_late_change_restore,
            crate::sync::commands::sync_late_change_discard,
            crate::sync::commands::server::sync_add_server,
            crate::sync::commands::server::sync_remove_server,
            crate::sync::commands::server::sync_server_delivers,
            crate::sync::commands::server::sync_server_status,
            crate::sync::commands::companion::sync_companion_available,
            crate::sync::commands::companion::sync_turn_off_companion,
            crate::sync::commands::companion::sync_turn_on_companion,
            crate::sync::commands::sync_remove_device,
            crate::collaboration::commands::collaboration_create_mailbox,
            crate::collaboration::commands::collaboration_create_mailbox_on_vault_relay,
            crate::collaboration::commands::collaboration_vault_relay,
            crate::collaboration::commands::collaboration_mailbox,
            crate::collaboration::commands::collaboration_invitations,
            crate::collaboration::commands::collaboration_accept,
            crate::collaboration::commands::collaboration_decline,
            crate::collaboration::commands::collaboration_leave,
            crate::collaboration::commands::scoped::collaboration_scope_access,
            crate::collaboration::commands::scoped::collaboration_set_access,
            crate::collaboration::commands::delivery::collaboration_send_lapsed_again,
            crate::collaboration::commands::scoped::collaboration_set_restricted,
            crate::collaboration::commands::scoped::collaboration_remove_person,
            crate::collaboration::commands::channel_admins::collaboration_set_channel_admin,
            crate::collaboration::commands::channel_admins::collaboration_leave_private_channel,
            crate::collaboration::commands::channel_admins::collaboration_leave_blockers,
            crate::collaboration::commands::scoped::collaboration_withdraw_invitation,
            crate::collaboration::commands::scoped::collaboration_share,
            crate::collaboration::commands::scoped::collaboration_adopt_earlier_share,
            crate::collaboration::commands::private_chat::collaboration_private_conversations,
            crate::collaboration::commands::starts::collaboration_start_direct_conversation,
            crate::collaboration::commands::starts::collaboration_start_private_channel,
            crate::collaboration::commands::starts::collaboration_retry_private_start,
            crate::collaboration::commands::starts::collaboration_discard_private_start,
            crate::collaboration::commands::agent_grants::collaboration_agent_access,
            crate::collaboration::commands::agent_grants::collaboration_agent_grants,
            crate::collaboration::commands::agent_grants::collaboration_publish_agent,
            crate::collaboration::commands::agent_grants::collaboration_set_agent_grant,
            crate::collaboration::commands::agent_grants::collaboration_revoke_agent_grant,
            crate::collaboration::commands::private_chat::collaboration_create_private_channel,
            crate::collaboration::commands::private_chat::collaboration_open_direct_conversation,
            crate::collaboration::commands::private_chat::collaboration_finish_private_conversation,
            crate::collaboration::commands::private_chat::collaboration_discard_private_conversation,
            crate::collaboration::commands::shared::collaboration_shared_scopes,
            crate::collaboration::commands::shared::collaboration_delivered_scopes,
            crate::collaboration::commands::scoped::collaboration_issue_invitation,
            crate::collaboration::commands::scoped::collaboration_stop_sharing,
            crate::collaboration::commands::transfer::collaboration_transfer_ownership,
            crate::collaboration::commands::transfer::collaboration_transfer_offers,
            crate::collaboration::commands::transfer::collaboration_answer_transfer,
            crate::collaboration::commands::transfer::collaboration_withdraw_transfer,
            crate::collaboration::commands::codes::collaboration_create_code,
            crate::collaboration::commands::codes::collaboration_redeem_code,
            crate::collaboration::commands::codes::collaboration_pending_approvals,
            crate::collaboration::commands::codes::collaboration_approve,
            crate::collaboration::commands::codes::collaboration_scope_codes,
            crate::collaboration::commands::codes::collaboration_revoke_code,
            crate::collaboration::commands::codes::collaboration_set_code_access,
            crate::collaboration::commands::codes::collaboration_set_code_expiry,
            crate::collaboration::commands::hidden::collaboration_hide_invitations,
            crate::collaboration::commands::waiting::collaboration_waiting_codes,
            crate::collaboration::commands::waiting::collaboration_forget_waiting_code,
            crate::collaboration::commands::notices::collaboration_claim_invitation_notices,
            contacts::commands::contacts_list,
            contacts::commands::contacts_local_card,
            contacts::commands::contacts_regenerate_card,
            contacts::commands::contacts_parse_card,
            contacts::commands::contacts_decode_card_qr,
            contacts::commands::contacts_send_request,
            contacts::commands::contacts_send_member_request,
            contacts::commands::contacts_accept_request,
            contacts::commands::contacts_decline_request,
            contacts::commands::contacts_cancel_request,
            contacts::commands::contacts_block,
            contacts::commands::contacts_unblock,
            contacts::commands::contacts_remove,
            contacts::commands::contacts_update_trust,
            contacts::commands::contacts_sync_requests,
            contacts::commands::contacts_save_card_image,
            profile_images::profile_image_pick_file,
            profile_images::profile_image_save_data_url,
            profile_images::profile_image_asset_data_url,
            profile_images::profile_image_delete_file,
            projects::icons::projects_icon_pick_image_file,
            projects::icons::projects_icon_save_image_data_url,
            projects::icons::projects_icon_download_image_url,
            projects::icons::projects_icon_asset_path,
            projects::icons::projects_icon_asset_data_url,
            projects::icons::projects_icon_delete_assets_if_unreferenced,
            distractions::state_files::distractions_extension_status,
            distractions::limits_read::distractions_load_usage_projection,
            distractions::catalog::distractions_list_desktop_apps,
            distractions::extension_install::distractions_install_browser_extension,
            distractions::extension_install::distractions_reveal_browser_extension,
            distractions::rule_commands::distractions_rules_load,
            distractions::rule_commands::distractions_rules_set_mode,
            distractions::rule_commands::distractions_rules_set_enabled,
            distractions::rule_commands::distractions_hosts_parse,
            distractions::rule_commands::distractions_rules_add_hosts,
            distractions::rule_commands::distractions_rules_add_desktop_app,
            distractions::rule_commands::distractions_rules_add_mobile_app,
            distractions::rule_commands::distractions_device_apps_list,
            distractions::rule_commands::distractions_rules_remove,
            distractions::rule_commands::distractions_rules_save_custom_category,
            distractions::rule_commands::distractions_rules_save_usage_limit,
            distractions::rule_commands::distractions_rules_reset,
            themes::themes_insert,
            themes::themes_replace_content,
            themes::themes_delete,
            themes::themes_record_dismissal,
            themes::themes_load_dismissals,
            themes::themes_rename,
            themes::themes_conflict,
            themes::themes_resolve_conflict,
        ])
        .setup(|app| {
            select_credential_store();
            if let Err(error) = vault::secure_app_config_dir(app.handle()) {
                eprintln!("app config directory permissions are unchanged: {error}");
            }
            super::vault_participants::register(app.handle());
            super::sync_domains::register(app.handle());
            super::domain_events::register(app.handle());
            super::job_timers::register(app.handle());
            super::listen_for_preference_changes(app.handle());
            app.manage(crate::pomodoro::native_runtime::phases(app.handle()));
            super::peers_host::load_pairing(app.handle());
            super::peers_host::compose(app.handle())?;
            super::chat_host::compose(app.handle())?;
            let collaboration = crate::peers::collaboration(app.handle());
            let peers = collaboration.sync();
            peers.serve_chat(chat::handles::runs(app.handle()).clone());
            if let Err(error) = vault::backups(app.handle()).and_then(|backups| {
                ganbaru_vault_backup::backup::recover_interrupted_replacements_for_app(&backups)
            }) {
                eprintln!("interrupted vault replacement is not recovered: {error}");
            }
            if let Err(error) = vault::backups(app.handle())
                .and_then(|backups| ganbaru_vault_backup::encrypted_backup::sweep_interrupted_backups(&backups))
            {
                eprintln!("interrupted backup staging is not swept: {error}");
            }
            ganbaru_peers::sync::setup(peers);
            ganbaru_peers::collaboration::setup(collaboration);
            if let Err(error) = ganbaru_peers::sync::lan::start_desktop(peers) {
                eprintln!("sync coordinator is unavailable: {error}");
            }
            clear_distractions_enforcement_state_best_effort(app.handle(), "during startup");
            schedule_main_window_reveal_fallback(app.handle());
            #[cfg(target_os = "linux")]
            app.manage(ganbaru_voice_capture::VoiceCaptures::default());
            chat::background::start(chat::handles::runs(app.handle()));
            ganbaru_vault_backup::automatic_backup::start(&vault::backups(app.handle())?);
            #[cfg(target_os = "linux")]
            tauri::async_runtime::spawn(ganbaru_chat_providers::process::probe_resource_scope());
            music::media_server::setup_media_host(app.handle())?;
            music::session::setup(app.handle());
            distractions::runtime::setup(app.handle());
            distractions::extension_install::refresh_installed(app.handle());
            music::media_controls::setup_media_controls(app.handle())?;
            if let Err(err) = pomodoro::overlay::shortcuts::restore_stale_shortcuts(app.handle()) {
                eprintln!("failed to restore stale Linux shortcuts: {err}");
            }
            tray::setup_tray(app.handle())?;
            pomodoro::setup(app.handle());
            ganbaru_peers::contacts::requests::start_request_polling(peers);
            Ok(())
        })
        .build(context)
        .expect("error while building tauri application");

    let exit_cleanup_state =
        std::sync::Arc::new(std::sync::atomic::AtomicU8::new(EXIT_CLEANUP_IDLE));
    app.run(move |app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            ganbaru_peers::sync::release_runtime_handle();
            // A restart spawns the next process before this one ends, so it must find the vault free.
            vault::vault_lock::process_vault_lock().release();
        }
        if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
            let cleanup_state = exit_cleanup_state.load(std::sync::atomic::Ordering::Acquire);
            if code != Some(tauri::RESTART_EXIT_CODE) && cleanup_state != EXIT_CLEANUP_COMPLETE {
                api.prevent_exit();
                if exit_cleanup_state
                    .compare_exchange(
                        EXIT_CLEANUP_IDLE,
                        EXIT_CLEANUP_RUNNING,
                        std::sync::atomic::Ordering::AcqRel,
                        std::sync::atomic::Ordering::Acquire,
                    )
                    .is_ok()
                {
                    let app = app_handle.clone();
                    let state = std::sync::Arc::clone(&exit_cleanup_state);
                    // Detach cleanup so this callback returns to the event loop,
                    // which must process the main-thread work cleanup requests.
                    std::mem::drop(tauri::async_runtime::spawn_blocking(move || {
                        let _completion = DeferredExitCompletion {
                            app: app.clone(),
                            state,
                            exit_code: code.unwrap_or(0),
                        };
                        app.state::<pomodoro::overlay::PomodoroOverlayState>()
                            .shutdown(&app);
                    }));
                }
                return;
            }

            let overlays = app_handle.state::<pomodoro::overlay::PomodoroOverlayState>();
            if overlays.is_active() {
                eprintln!(
                    "Pomodoro overlay remained active during an exit request that cannot be delayed"
                );
            }
            tauri::async_runtime::block_on(super::job_timers::finish(app_handle));
            tauri::async_runtime::block_on(chat::background::stop_agents(
                chat::handles::runs(app_handle),
                std::time::Duration::from_secs(4),
            ));
            app_handle
                .state::<chat::preview::ChatBrowserManager>()
                .close_all(app_handle);
            tauri::async_runtime::block_on(music::youtube_tab::finish(app_handle));
            if let Some(peers) = crate::peers::try_sync(app_handle) {
                peers.coordinator().stop();
                peers.member_listener().stop_now();
            }
            clear_distractions_enforcement_state_best_effort(app_handle, "before app exit");
            if let Err(error) = tauri::async_runtime::block_on(
                distractions::runtime::stop_for_vault_replacement(app_handle),
            ) {
                eprintln!("Distractions shutdown flush failed: {error}");
            }
            if let Err(error) = tauri::async_runtime::block_on(
                distractions::usage_totals::flush_active_vault(app_handle),
            ) {
                eprintln!("Distractions usage totals exit flush failed: {error}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_relaunch_delay_is_bounded() {
        assert_eq!(parse_delayed_relaunch_ms("250"), Some(250));
        assert_eq!(
            parse_delayed_relaunch_ms(&(DELAYED_RELAUNCH_MAX_MS + 1).to_string()),
            Some(DELAYED_RELAUNCH_MAX_MS)
        );
        assert_eq!(parse_delayed_relaunch_ms("not-a-number"), None);
    }

    #[test]
    fn relaunch_target_validation_requires_existing_absolute_path() {
        assert!(!is_valid_relaunch_target(std::path::Path::new(
            "relative-binary"
        )));
        assert!(!is_valid_relaunch_target(std::path::Path::new(
            "/definitely/not/ganbaru"
        )));
        let current_exe = std::env::current_exe().expect("test executable path should exist");
        assert!(is_valid_relaunch_target(&current_exe));
    }

    #[test]
    fn project_history_commands_are_registered_at_defining_modules() {
        let handlers = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/runtime/desktop.rs"
        ));
        for command in [
            "notes::project_history::schedule::notes_initialize_project_history",
            "notes::project_history::reads::notes_list_project_history_versions",
            "notes::project_history::reads::notes_load_project_history_tree",
            "notes::project_history::reads::notes_load_project_history_page",
            "notes::project_history::retention::notes_history_retention_impact",
            "notes::project_history::retention::notes_prune_project_history",
            "notes::project_history::commands::notes_preview_project_history_restore",
            "notes::project_history::commands::notes_restore_project_history_version",
        ] {
            assert!(handlers.contains(command), "missing handler {command}");
        }
    }
}
