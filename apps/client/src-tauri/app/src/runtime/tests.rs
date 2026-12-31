const MOBILE_RUNTIME: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/runtime/mobile.rs"
));
const DESKTOP_RUNTIME: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/runtime/desktop.rs"
));

/// Commands removed because they turned a webview string into file authority.
const REMOVED_PATH_AUTHORITY_COMMANDS: &[&str] = &["notes_prepare_import_file_reference"];

#[test]
fn no_runtime_registers_removed_path_authority_commands() {
    for command in REMOVED_PATH_AUTHORITY_COMMANDS {
        for (platform, runtime) in [("desktop", DESKTOP_RUNTIME), ("mobile", MOBILE_RUNTIME)] {
            assert!(
                !runtime.contains(command),
                "{platform} runtime must not register {command}"
            );
        }
    }
}

#[test]
fn mobile_runtime_registers_portable_core_commands() {
    for command in [
        "chat::commands::organization::access::chat_read_app_agent_settings",
        "chat::commands::organization::access::chat_update_app_agent_settings",
        "chat::commands::organization::access::chat_read_project_agent_settings",
        "chat::commands::organization::access::chat_update_project_agent_settings",
        "chat::commands::organization::access::chat_read_channel_agent_settings",
        "chat::commands::organization::access::chat_update_channel_agent_settings",
        "chat::commands::organization::access::chat_add_channel_agent",
        "chat::commands::organization::access::chat_remove_channel_agent",
        "chat::commands::organization::access::chat_preview_channel_membership_removal",
        "vault::vault_use_default",
        "vault::vault_pick_open",
        "vault::vault_lock_status",
        "calendar::reads::calendar_load_window",
        "calendar::reads::calendar_load_notification_scheduler_window",
        "calendar::conflicts::calendar_conflicts",
        "calendar::conflicts::calendar_resolve_conflict",
        "projects::workspace::projects_load_workspace",
        "projects::conflicts::projects_conflicts",
        "projects::conflicts::projects_resolve_conflict",
        "projects::project_commands::projects_set_project_lifecycle",
        "projects::structure_commands::projects_set_section_lifecycle",
        "notes::conflicts::notes_conflicts",
        "notes::conflicts::notes_resolve_conflict",
        "notes::conflicts::notes_change_block_text",
        "notes::conflicts::notes_record_set_aside_edit",
        "notes::conflicts::notes_merge_block_text",
        "notes::conflicts::notes_preview_mismatched_value",
        "notes::conflicts::notes_settle_mismatched_value",
        "notes::notes_load_workspace_shell",
        "notes::notes_count_project_pages",
        "notes::notes_toggle_comment_reaction",
        "notes::notes_set_comment_thread_muted",
        "notes::notes_get_page_notification_settings",
        "notes::notes_set_page_notification_level",
        "notes::notes_get_data_source_row_page_context",
        "notes::notes_list_mention_scope",
        "notes::notes_list_recent_mentions",
        "pomodoro::focus_device_activity",
        "pomodoro::commands::focus_snapshot",
        "pomodoro::commands::focus_command",
        "pomodoro::commands::focus_request_remote_control",
        "pomodoro::commands::focus_notification_copy",
        "pomodoro::commands::focus_subscribe",
        "pomodoro::commands::focus_renew_subscription",
        "pomodoro::commands::focus_unsubscribe",
        "crate::distractions::mobile_commands::distractions_mobile_update_copy",
        "crate::distractions::mobile_commands::distractions_mobile_load_usage_projection",
        "crate::distractions::rule_commands::distractions_rules_save_usage_limit",
        "crate::distractions::rule_commands::distractions_rules_add_category_limits",
        "crate::distractions::statistics_commands::distractions_load_statistics",
        "music::commands::music_session_subscribe",
        "music::commands::music_session_read_frame",
        "music::commands::music_session_acknowledge",
        "music::commands::music_session_unsubscribe",
        "dictation::dictation_cancel",
        "dictation::dictation_finish",
        "dictation::dictation_models",
        "dictation::dictation_push",
        "dictation::dictation_set_language",
        "dictation::dictation_start",
        "dictation::dictation_transcribe",
        "dictation::dictation_want_languages",
        "quick_notes::quick_notes_list",
        "quick_notes::quick_notes_save_checklist",
        "quick_notes::quick_notes_add_reminder",
        "quick_notes::quick_notes_remove_reminder",
        "quick_notes::quick_notes_upcoming_reminders",
        "quick_notes::quick_notes_update_tag",
        "quick_notes::quick_notes_reorder_tag",
        "quick_notes::quick_notes_delete_tag",
        "quick_notes::quick_notes_conflict",
        "quick_notes::quick_notes_resolve_conflict",
        "quick_notes::quick_notes_import_image",
        "quick_notes::quick_notes_read_image",
        "quick_notes::quick_notes_import_recording",
        "quick_notes::quick_notes_read_recording",
        "quick_notes::quick_notes_recording_transcript",
        "quick_notes::quick_notes_save_recording_transcript",
        "quick_notes::quick_notes_download_image",
        "crate::sync::commands::sync_status",
        "crate::sync::commands::sync_subscribe",
        "crate::sync::commands::sync_unsubscribe",
        "crate::sync::commands::sync_now",
        "crate::sync::commands::sync_set_foreground",
        "notifications::notifications_save_phone_labels",
        "crate::sync::commands::sync_set_paused",
        "crate::sync::commands::sync_recovery_list",
        "crate::sync::commands::sync_recovery_restore",
        "crate::sync::commands::sync_recovery_discard",
        "crate::sync::commands::sync_quarantine_list",
        "crate::sync::commands::sync_quarantine_device",
        "crate::sync::commands::sync_quarantine_lift",
        "crate::sync::commands::sync_authority",
        "crate::sync::commands::server::sync_server_delivers",
        "crate::sync::commands::server::sync_server_status",
        "crate::sync::commands::sync_contests",
        "crate::sync::commands::sync_records_resume",
        "crate::sync::commands::sync_outbox_list",
        "crate::sync::commands::sync_late_changes",
        "crate::sync::commands::sync_recovery_kit_state",
        "crate::sync::commands::sync_create_recovery_kit",
        "crate::sync::commands::sync_recovery_kit_saved",
        "crate::sync::commands::connectivity::sync_set_secure_window",
        "vault::vault_pick_and_write_recovery_kit",
        "contacts::commands::contacts_list",
        "contacts::commands::contacts_decode_card_qr",
        "crate::view_snapshot::view_snapshot",
        "themes::themes_load_all",
        "music::commands::music_session_command",
        "music::library::commands::music_library_playlist_summaries",
        "music::commands::music_local_root_bindings",
        "music::commands::music_local_root_devices",
        "profile_images::profile_image_asset_data_url",
        "profile_images::profile_image_save_data_url",
        "projects::icons::projects_icon_asset_data_url",
        "projects::structure_commands::projects_reorder_groups",
        "projects::structure_commands::projects_reorder_group_projects",
        "vault::vault_pick_and_read_theme_json",
        "vault::vault_pick_and_write_theme_json",
        "vault::commands::vault_backup_to_downloads",
        "vault::commands::vault_automatic_backup_status",
        "vault::commands::vault_automatic_backup_configure",
        "vault::commands::vault_automatic_backup_choose_folder",
        "vault::commands::vault_automatic_backup_reset_folder",
        "vault::commands::vault_automatic_backup_run_now",
        "vault::commands::vault_inspect_backup",
        "vault::commands::vault_restore_backup",
        "vault::commands::vault_database_rollbacks",
        "vault::commands::vault_restore_database_rollback",
        "vault::commands::vault_dismiss_database_rollback",
        "vault::commands::vault_replaced_backups",
        "vault::commands::vault_export_replaced_backup",
        "vault::commands::vault_delete_replaced_backup",
        "vault::commands::vault_restore_replaced_backup",
        "vault::commands::vault_kept_folders",
        "vault::commands::vault_start_new_after_lost_database",
        "vault::commands::vault_put_back_kept_folder",
        "crate::sync::commands::server_join::sync_decode_server_qr",
        "crate::sync::commands::server_join::sync_join_through_server",
        "crate::sync::commands::server_join::sync_recover_through_server",
        "navigation::navigation_search_open",
        "navigation::navigation_search_update",
        "navigation::navigation_search_query",
        "navigation::navigation_search_close",
        "navigation::navigation_filter_names",
        "chat::commands::channels::chat_list_navigation_channels",
        "chat::commands::channels::chat_search_reference_items",
        "chat::commands::conflicts::chat_conflicts",
        "chat::commands::conflicts::chat_resolve_conflict",
        "chat::commands::provenance::chat_message_provenance",
        "chat::commands::organization::chat_post_message",
        "chat::commands::organization::chat_read_project_primary_working_folder",
        "chat::commands::attachment_commands::chat_import_image",
        "chat::commands::attachment_commands::chat_import_text_snippet",
        "chat::commands::attachment_commands::chat_read_attachments",
        "chat::commands::attachment_commands::chat_attachment_data_url",
        "chat::commands::organization::chat_read_channel_page",
        "chat::commands::organization::direct::chat_read_direct_conversation_page",
        "chat::commands::organization::direct::chat_post_direct_message",
        "chat::commands::organization::direct::chat_schedule_direct_message",
        "chat::commands::organization::direct::chat_list_scheduled_direct_messages",
        "chat::commands::organization::direct::chat_set_direct_conversation_read",
        "chat::commands::organization::message_edits::chat_edit_message",
        "chat::commands::organization::message_edits::chat_delete_message",
        "chat::commands::organization::reactions::chat_toggle_message_reaction",
        "chat::commands::organization::people::chat_list_conversation_people",
        "chat::commands::organization::chat_read_reply_thread_page",
        "chat::commands::organization::chat_cancel_assignment",
        "chat::commands::organization::chat_list_assignment_inputs",
        "chat::commands::organization::notices::chat_list_personal_notices",
        "chat::commands::organization::chat_list_review_queue",
        "chat::commands::organization::chat_edit_assignment_input",
        "chat::commands::organization::chat_cancel_assignment_input",
        "chat::commands::organization::chat_set_assignment_input_held",
        "chat::commands::organization::chat_steer_assignment_input",
        "chat::commands::organization::chat_reorder_assignment_inputs",
        "chat::commands::settings_commands::chat_read_settings",
        "chat::commands::live_execution::follow::chat_read_live_execution",
        "chat::commands::live_execution::answer::chat_resolve_remote_approval",
    ] {
        assert!(
            MOBILE_RUNTIME.contains(command),
            "missing mobile command {command}"
        );
    }
}

#[test]
fn mobile_runtime_answers_every_soundscape_command() {
    for command in [
        "music::music_pick_soundscape_file",
        "music::library::commands::music_library_soundscapes",
        "music::library::commands::music_library_soundscape_presets",
        "music::library::commands::music_library_upsert_soundscape_preset",
        "music::library::commands::music_library_remove_soundscape_preset",
        "music::library::commands::music_library_set_soundscape_preset_level",
        "music::library::commands::music_library_upsert_soundscape",
        "music::library::commands::music_library_remove_soundscape",
        "music::library::commands::music_library_soundscape_state",
        "music::library::commands::music_library_update_soundscape_state",
        "music::commands::music_soundscape_start",
        "music::commands::music_soundscape_pause",
        "music::commands::music_soundscape_resume",
        "music::commands::music_soundscape_stop",
        "music::commands::music_soundscape_set_preset_level",
        "music::commands::music_soundscape_set_levels",
        "music::commands::music_soundscape_recover",
        "music::commands::music_soundscape_snapshot",
        "music::soundscape_service::music_soundscape_watch",
    ] {
        assert!(
            MOBILE_RUNTIME.contains(command),
            "missing mobile soundscape command {command}"
        );
    }
}

#[test]
fn mobile_runtime_excludes_desktop_only_commands() {
    for command in [
        "chat::commands::send_commands::",
        "chat::commands::terminal_commands::",
        "chat::commands::git::",
        "chat::commands::workspace::commands::",
        "chat::commands::interaction_commands::",
        "chat::preview::",
        "chat::commands::organization::chat_review_assignment",
        "chat::commands::organization::chat_remove_custom_agent",
        "chat::commands::organization::chat_restore_custom_agent",
        "distractions::commands::",
        "crate::sync::commands::sync_take_anchor",
        "crate::sync::commands::sync_promote_device",
        "crate::sync::commands::sync_regenerate_recovery_kit",
        "crate::sync::commands::sync_rotate_recovery_kit",
        "crate::sync::commands::sync_use_recovery_kit",
        "crate::sync::commands::sync_force_anchor",
        "crate::sync::commands::sync_contest_yield",
        "crate::sync::commands::sync_contest_object",
        "crate::sync::commands::sync_late_change_restore",
        "crate::sync::commands::sync_late_change_discard",
        "crate::sync::commands::server::sync_add_server",
        "crate::sync::commands::server::sync_remove_server",
        "crate::sync::commands::companion::",
        "crate::sync::commands::sync_remove_device",
        "distractions::state_files::",
        "distractions::usage::",
        "distractions::limits_read::",
        "distractions::catalog::",
        "distractions::android::distractions_mobile_sync_events",
        "distractions::android::distractions_mobile_list_usage_samples",
        "dictation::anywhere::",
        "notifications::desktop::show_chat_notification",
        "notifications::desktop::show_event_notification",
        "notifications::desktop::show_list_notification",
        "notifications::desktop::show_project_task_notification",
        "notifications::desktop::show_quick_note_notification",
        "projects::task_commands::projects_list_upcoming_task_reminders",
        "contacts::commands::contacts_save_card_image",
        "tray::",
        "updates::updater_install_context",
        "updates::updates_check",
        "updates::updates_install",
        "updates::updates_install_package",
        "benchmark::",
        "vault::vault_pick_create",
        "sync::commands::lan::sync_respond_enrollment",
        "notes::notes_pick_",
        "chat::commands::working_markdown::",
        "notes::notes_import_notion_export_folder",
        "profile_images::profile_image_pick_file",
        "quick_notes::quick_notes_pick_images",
        "quick_notes::quick_notes_paste_clipboard_image",
        "quick_notes::quick_notes_import_dropped_images",
        "projects::icons::projects_icon_pick_image_file",
        "projects::icons::projects_icon_download_image_url",
        "projects::icons::projects_icon_asset_path",
        "music::commands::music_register_track_artwork",
        "music::music_reveal_local_file",
        "music::library::commands::music_library_create_relink_plan",
        "music::library::commands::music_library_preview_item_repair",
    ] {
        assert!(
            !MOBILE_RUNTIME.contains(command),
            "mobile runtime must exclude {command}"
        );
    }
}

#[test]
fn mobile_runtime_answers_every_collaboration_command_and_refuses_the_desktop_only_ones() {
    const ON_MOBILE: [&str; 17] = [
        "crate::collaboration::commands::collaboration_mailbox",
        "crate::collaboration::commands::collaboration_invitations",
        "crate::collaboration::commands::collaboration_decline",
        "crate::collaboration::commands::hidden::collaboration_hide_invitations",
        "crate::collaboration::commands::scoped::collaboration_scope_access",
        "crate::collaboration::commands::private_chat::collaboration_private_conversations",
        "crate::collaboration::commands::starts::collaboration_start_direct_conversation",
        "crate::collaboration::commands::starts::collaboration_start_private_channel",
        "crate::collaboration::commands::starts::collaboration_retry_private_start",
        "crate::collaboration::commands::starts::collaboration_discard_private_start",
        "crate::collaboration::commands::agent_grants::collaboration_agent_access",
        "crate::collaboration::commands::agent_grants::collaboration_agent_grants",
        "crate::collaboration::commands::agent_grants::collaboration_publish_agent",
        "crate::collaboration::commands::agent_grants::collaboration_set_agent_grant",
        "crate::collaboration::commands::agent_grants::collaboration_revoke_agent_grant",
        "crate::collaboration::commands::shared::collaboration_shared_scopes",
        "crate::collaboration::commands::shared::collaboration_delivered_scopes",
    ];
    let desktop: Vec<&str> = DESKTOP_RUNTIME
        .lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|line| line.starts_with("crate::collaboration::") && !line.contains('('))
        .collect();
    assert!(
        desktop.len() > ON_MOBILE.len(),
        "desktop registers collaboration"
    );
    for path in desktop {
        let name = path.rsplit("::").next().expect("command name");
        if ON_MOBILE.contains(&path) {
            assert!(
                MOBILE_RUNTIME.contains(&format!("{path},")),
                "missing mobile command {path}"
            );
        } else {
            assert!(
                MOBILE_RUNTIME
                    .contains(&format!("crate::collaboration::commands::mobile::{name},")),
                "mobile must refuse {name} as desktop only"
            );
            assert!(
                !MOBILE_RUNTIME.contains(&format!("{path},")),
                "mobile runtime must not run desktop command {path}"
            );
        }
    }
}

const APP_COMMAND_PERMISSIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../permissions/app-commands.toml"
));
const DESKTOP_CAPABILITY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../capabilities/desktop.json"
));
const FOCUS_OVERLAY_CAPABILITY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../capabilities/focus-overlays.json"
));
const DICTATION_STATUS_CAPABILITY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../capabilities/dictation-status.json"
));
const ANDROID_CAPABILITY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../capabilities/android.json"
));

/// Commands that only Rust calls, so no webview may invoke them.
const RUST_ONLY_COMMANDS: &[&str] = &[
    "chat_browser_snapshot",
    "chat_browser_click",
    "chat_browser_type",
    "chat_browser_press",
    "chat_browser_scroll",
    "focus_idle_status",
    "show_distractions_desktop_block_notification",
    "show_distractions_desktop_limit_notification",
    "update_music_tray",
];

/// Permissions that would let a webview create windows or webviews outside Rust validation.
const WINDOW_CREATION_PERMISSIONS: &[&str] = &[
    "core:default",
    "core:window:default",
    "core:webview:default",
    "core:window:allow-create",
    "core:webview:allow-create-webview",
    "core:webview:allow-create-webview-window",
];

/// Returns the command names inside a runtime's `generate_handler!` list.
fn registered_commands(runtime: &str) -> std::collections::BTreeSet<String> {
    let start = runtime
        .find("generate_handler![")
        .expect("runtime registers handlers")
        + "generate_handler![".len();
    let end = start + runtime[start..].find("])").expect("handler list ends");
    runtime[start..end]
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("#[") && !line.starts_with("//"))
        .map(|line| {
            let path = line.trim_end_matches(',');
            path.rsplit("::").next().unwrap_or(path).to_owned()
        })
        .collect()
}

/// Returns the `commands.allow` entries of one permission in the app command manifest.
fn permission_commands(identifier: &str) -> std::collections::BTreeSet<String> {
    let marker = format!("identifier = \"{identifier}\"");
    let start = APP_COMMAND_PERMISSIONS
        .find(&marker)
        .unwrap_or_else(|| panic!("permission {identifier} exists"));
    let list_start = start
        + APP_COMMAND_PERMISSIONS[start..]
            .find("commands.allow = [")
            .expect("permission allows commands");
    let list_end = list_start
        + APP_COMMAND_PERMISSIONS[list_start..]
            .find(']')
            .expect("allow list ends");
    APP_COMMAND_PERMISSIONS[list_start..list_end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

fn capability(source: &str) -> serde_json::Value {
    serde_json::from_str(source).expect("capability is valid JSON")
}

fn capability_string_permissions(capability: &serde_json::Value) -> Vec<&str> {
    capability["permissions"]
        .as_array()
        .expect("capability lists permissions")
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect()
}

#[test]
fn app_command_permission_matches_registered_commands() {
    let mut registered = registered_commands(DESKTOP_RUNTIME);
    registered.extend(registered_commands(MOBILE_RUNTIME));
    let allowed = permission_commands("app-commands");
    let unlisted: Vec<_> = registered.difference(&allowed).collect();
    let stale: Vec<_> = allowed.difference(&registered).collect();
    assert!(
        unlisted.is_empty(),
        "registered commands missing from permissions/app-commands.toml fail closed: {unlisted:?}"
    );
    assert!(
        stale.is_empty(),
        "permissions/app-commands.toml allows unregistered commands: {stale:?}"
    );
}

#[test]
fn rust_only_commands_are_not_registered_or_allowed() {
    let allowed = permission_commands("app-commands");
    for command in RUST_ONLY_COMMANDS {
        for (platform, runtime) in [("desktop", DESKTOP_RUNTIME), ("mobile", MOBILE_RUNTIME)] {
            assert!(
                !registered_commands(runtime).contains(*command),
                "{platform} runtime must not register {command}"
            );
        }
        assert!(!allowed.contains(*command), "{command} must not be allowed");
    }
}

#[test]
fn focus_overlay_commands_are_a_narrow_subset() {
    let all = permission_commands("app-commands");
    let overlay = permission_commands("focus-overlay-commands");
    assert!(!overlay.is_empty());
    for command in &overlay {
        assert!(
            all.contains(command),
            "overlay command {command} is registered"
        );
        assert!(
            command.starts_with("focus_")
                || command.starts_with("dismiss_pomodoro_")
                || command.starts_with("vault_read_config")
                || command.starts_with("vault_patch_config"),
            "overlay command {command} reaches beyond Focus and its window config"
        );
    }
}

#[test]
fn no_capability_grants_the_updater_plugin_commands() {
    for (name, source) in [
        ("desktop", DESKTOP_CAPABILITY),
        ("focus-overlays", FOCUS_OVERLAY_CAPABILITY),
        ("dictation-status", DICTATION_STATUS_CAPABILITY),
        ("android", ANDROID_CAPABILITY),
    ] {
        let capability = capability(source);
        let identifiers = capability["permissions"]
            .as_array()
            .expect("capability lists permissions")
            .iter()
            .filter_map(|permission| {
                permission
                    .as_str()
                    .or_else(|| permission["identifier"].as_str())
            });
        for identifier in identifiers {
            assert!(
                !identifier.starts_with("updater:"),
                "{name} must reach updates only through the signed-file checks in updates_check and updates_install, not {identifier}"
            );
        }
    }
}

#[test]
fn desktop_capabilities_target_webviews_without_window_creation() {
    for (name, source) in [
        ("desktop", DESKTOP_CAPABILITY),
        ("focus-overlays", FOCUS_OVERLAY_CAPABILITY),
        ("dictation-status", DICTATION_STATUS_CAPABILITY),
    ] {
        let capability = capability(source);
        assert!(
            capability.get("windows").is_none(),
            "{name} must select webviews so Chat preview children of the main window get no grant"
        );
        let permissions = capability_string_permissions(&capability);
        for forbidden in WINDOW_CREATION_PERMISSIONS {
            assert!(
                !permissions.contains(forbidden),
                "{name} must not grant {forbidden}"
            );
        }
    }

    let desktop = capability(DESKTOP_CAPABILITY);
    assert_eq!(desktop["webviews"], serde_json::json!(["main", "view-*"]));
    assert!(capability_string_permissions(&desktop).contains(&"app-commands"));

    let overlay = capability(FOCUS_OVERLAY_CAPABILITY);
    assert_eq!(
        overlay["webviews"],
        serde_json::json!(["pomodoro-overlay-*"])
    );
    let overlay_permissions = capability_string_permissions(&overlay);
    assert!(overlay_permissions.contains(&"focus-overlay-commands"));
    assert!(!overlay_permissions.contains(&"app-commands"));
    assert_eq!(
        overlay["permissions"].as_array().map(Vec::len),
        Some(overlay_permissions.len()),
        "focus overlays need no scoped plugin permissions"
    );
    for permission in overlay_permissions {
        assert!(
            permission == "focus-overlay-commands"
                || permission.starts_with("core:event:allow-")
                || permission.starts_with("core:window:allow-set-")
                || permission == "core:window:allow-is-visible",
            "focus overlays must not receive {permission}"
        );
    }

    let status = capability(DICTATION_STATUS_CAPABILITY);
    assert_eq!(
        status["webviews"],
        serde_json::json!(["dictation-status-*"])
    );
    assert_eq!(
        status["permissions"],
        serde_json::json!(["core:event:allow-listen", "core:event:allow-unlisten"]),
        "the status of a dictation only shows what it is told"
    );

    let android = capability(ANDROID_CAPABILITY);
    assert!(capability_string_permissions(&android).contains(&"app-commands"));
}

const TAURI_CONFIG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../tauri.conf.json"));

/// Returns the sources of one directive in the production or development CSP.
fn csp_sources<'a>(config: &'a serde_json::Value, policy: &str, directive: &str) -> Vec<&'a str> {
    config["app"]["security"][policy][directive]
        .as_str()
        .unwrap_or_else(|| panic!("{policy} sets {directive}"))
        .split_whitespace()
        .collect()
}

#[test]
fn app_csp_runs_only_bundled_scripts_and_frames_only_known_hosts() {
    let config: serde_json::Value =
        serde_json::from_str(TAURI_CONFIG).expect("tauri.conf.json is valid JSON");
    assert_eq!(csp_sources(&config, "csp", "script-src"), ["'self'"]);
    for policy in ["csp", "devCsp"] {
        for directive in ["object-src", "base-uri", "form-action", "frame-ancestors"] {
            assert_eq!(
                csp_sources(&config, policy, directive),
                ["'none'"],
                "{policy} {directive}"
            );
        }
        assert_eq!(
            csp_sources(&config, policy, "frame-src"),
            ["'none'"],
            "{policy} frames nothing"
        );
        for directive in [
            "script-src",
            "img-src",
            "media-src",
            "frame-src",
            "connect-src",
        ] {
            for source in csp_sources(&config, policy, directive) {
                assert!(
                    source != "http://localhost:*"
                        && source != "*"
                        && !source.starts_with("https://www.youtube.com")
                        && !source.contains("ytimg"),
                    "{policy} {directive} must not allow {source}"
                );
            }
        }
    }
}

#[test]
fn desktop_runtime_registers_the_app_navigation_guard() {
    assert!(
        DESKTOP_RUNTIME.contains(".plugin(navigation_guard::init())"),
        "desktop runtime must keep app webviews on the app document"
    );
}

#[test]
fn desktop_runtime_registers_the_web_process_recovery() {
    assert!(
        DESKTOP_RUNTIME.contains(".plugin(web_process_recovery::init())"),
        "desktop runtime must reload an app webview whose web process ended"
    );
}

/// Asserts that every step occurs once in `source`, in this order.
fn assert_order(source: &str, steps: &[&str]) {
    let places: Vec<usize> = steps
        .iter()
        .map(|step| {
            assert_eq!(source.matches(step).count(), 1, "{step} must occur once");
            source.find(step).unwrap()
        })
        .collect();
    assert!(places.is_sorted(), "steps are out of order: {steps:?}");
}

#[test]
fn desktop_setup_recovers_the_vault_before_the_services_start() {
    let (_, setup) = DESKTOP_RUNTIME.split_once(".setup(|app| {").unwrap();
    assert_order(
        setup,
        &[
            "select_credential_store();",
            "vault::secure_app_config_dir(",
            "super::platform::compose(",
            "host.recover()?;",
            "\"during startup\"",
            "schedule_main_window_reveal_fallback(",
            "spawn_music_host()",
            "setup_media_controls(",
            "restore_stale_shortcuts(",
            "tray::setup_tray(",
            "host.start();",
            "automatic_backup::start(",
            "refresh_installed(",
        ],
    );
}

#[test]
fn mobile_setup_configures_background_sync_before_the_services_start() {
    let (_, setup) = MOBILE_RUNTIME.split_once(".setup(|app| {").unwrap();
    assert_order(
        setup,
        &[
            "super::platform::compose(",
            "host.recover()?;",
            "configure_background_at_start(",
            "host.start();",
            "soundscape_service::setup(",
            "automatic_backup::start(",
        ],
    );
}

#[test]
fn an_exit_frees_the_vault_after_the_work_ended() {
    let (_, run) = DESKTOP_RUNTIME
        .split_once("app.run(move |app_handle, event|")
        .unwrap();
    assert_eq!(run.matches("host.finish_before_exit(").count(), 1);
    assert_eq!(run.matches("host.release();").count(), 1);
}
