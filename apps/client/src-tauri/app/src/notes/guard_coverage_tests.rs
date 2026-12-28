//! Every Notes command is guarded or named as writing no shared row, and every refusal carries a
//! code the interface reads.

use ganbaru_notes::guard::{
    ACROSS_SPACES, NO_IDENTITY, NOT_PERMITTED, SHARED_SUBPAGES, UNRESOLVED,
};

/// Every Notes command source, by file, for the guard coverage check.
const COMMAND_SOURCES: [(&str, &str); 15] = [
    (
        "notes.rs",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/notes.rs")),
    ),
    (
        "conflicts.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/conflicts.rs"
        )),
    ),
    (
        "data_source_layouts.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/data_source_layouts.rs"
        )),
    ),
    (
        "data_source_row_hierarchy.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/data_source_row_hierarchy.rs"
        )),
    ),
    (
        "database_management.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/database_management.rs"
        )),
    ),
    (
        "export_dialogs.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/export_dialogs.rs"
        )),
    ),
    (
        "external_links.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/external_links.rs"
        )),
    ),
    (
        "file_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/file_assets.rs"
        )),
    ),
    (
        "notion_api_import.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/notion_api_import.rs"
        )),
    ),
    (
        "page_cover_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/page_cover_assets.rs"
        )),
    ),
    (
        "page_icon_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/page_icon_assets.rs"
        )),
    ),
    (
        "people_property.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/people_property.rs"
        )),
    ),
    (
        "project_history.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/project_history.rs"
        )),
    ),
    (
        "working_markdown.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/chat/commands/working_markdown.rs"
        )),
    ),
    (
        "desktop runtime",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/runtime/desktop.rs"
        )),
    ),
];

/// Notes commands that write no replicated Notes row, so they run without a guard: reads,
/// exports to a picked file, the person's own read, mute, notification, history settings, and
/// undo state, device-local history versions, managed asset bytes (their rows are personal and
/// a page or block only names them through a guarded write), working Markdown files in the
/// project's folder, external links, the text merge of values given to it, and the import cancel.
const UNGUARDED: &[&str] = &[
    "notes_load_workspace_shell",
    "notes_count_project_pages",
    "notes_list_folders",
    "notes_list_backlinks",
    "notes_page_breadcrumb",
    "notes_page_location",
    "notes_page_project",
    "notes_page_shared_roots",
    "notes_page_move_spaces",
    "notes_block_move_crosses_spaces",
    "notes_list_mention_scope",
    "notes_search",
    "notes_list_page_aliases",
    "notes_list_unresolved_links",
    "notes_cancel_notion_api_import",
    "notes_pick_and_write_html_archive",
    "notes_pick_and_write_json_graph",
    "notes_pick_and_write_agent_bridge",
    "notes_local_user",
    "notes_list_page_templates",
    "notes_load_page_history_settings",
    "notes_update_page_history_settings",
    "notes_list_page_history_snapshots",
    "notes_load_page_history_snapshot",
    "notes_list_comments",
    "notes_mark_comment_threads_read",
    "notes_set_comment_thread_muted",
    "notes_list_suggestions",
    "notes_list_pending_mention_notifications",
    "notes_list_recent_mentions",
    "notes_mark_mention_notifications_delivered",
    "notes_get_page_notification_settings",
    "notes_set_page_notification_level",
    "notes_database_reference",
    "notes_list_database_views",
    "notes_list_data_sources",
    "notes_data_source_schema",
    "notes_list_data_source_row_pages",
    "notes_pick_and_write_data_source_csv",
    "notes_list_data_source_templates",
    "notes_load_page",
    "notes_open_page",
    "notes_block_frontier",
    "notes_block_outline_frontier",
    "notes_hydrate_blocks",
    "notes_block_children",
    "notes_load_undo_state",
    "notes_save_undo_state",
    "notes_clear_undo_state",
    "notes_conflicts",
    "notes_preview_mismatched_value",
    "notes_data_source_table_view",
    "notes_data_source_board_view",
    "notes_data_source_gallery_view",
    "notes_data_source_list_view",
    "notes_data_source_calendar_view",
    "notes_data_source_timeline_view",
    "notes_people_candidates",
    "notes_get_data_source_row_page_context",
    "notes_open_external_url",
    "notes_pick_file_asset",
    "notes_file_asset_data_url",
    "notes_pick_page_cover_file",
    "notes_save_page_cover_data_url",
    "notes_page_cover_asset_data_url",
    "notes_pick_page_icon_file",
    "notes_save_page_icon_data_url",
    "notes_page_icon_asset_data_url",
    "notes_merge_block_text",
    "notes_preview_project_history_restore",
    "notes_list_project_history_versions",
    "notes_load_project_history_tree",
    "notes_load_project_history_page",
    "notes_history_retention_impact",
    "notes_prune_project_history",
    "notes_initialize_project_history",
    "notes_list_working_markdown",
    "notes_read_working_markdown",
    "notes_save_working_markdown",
    "notes_open_working_markdown",
];

/// Calls that count as a guard in a command body.
const GUARD_CALLS: [&str; 6] = [
    "require(",
    "guard_folder_update(",
    "guarded::",
    "purge_expired_trashed_pages(",
    "require_trash(",
    "require_permanent_delete(",
];

/// Each Tauri command in `source` with whether its own body runs a guard. A body ends at the
/// closing brace indented like its `fn` line, so a helper defined after it does not count.
fn commands(source: &str) -> Vec<(String, bool)> {
    source
        .split("#[tauri::command]")
        .skip(1)
        .filter_map(|after| {
            let signature = after.lines().find(|line| line.contains("fn notes_"))?;
            let indent = &signature[..signature.len() - signature.trim_start().len()];
            let body = after
                .split(&format!("\n{indent}}}\n"))
                .next()
                .unwrap_or(after);
            let name = signature.split("fn ").nth(1)?;
            let end = name.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
            let guarded = GUARD_CALLS.iter().any(|call| body.contains(call));
            Some((name[..end].to_string(), guarded))
        })
        .collect()
}

#[test]
fn every_notes_command_is_guarded_or_named_as_writing_no_shared_row() {
    let (runtime, sources) = COMMAND_SOURCES.split_last().unwrap();
    let mut found = Vec::new();
    for (file, source) in sources {
        for (name, guarded) in commands(source) {
            let listed = UNGUARDED.contains(&name.as_str());
            assert!(
                guarded != listed,
                "{file}: {name} guarded {guarded}, listed {listed}"
            );
            found.push(name);
        }
    }
    for name in UNGUARDED {
        assert!(
            found.iter().any(|known| known == name),
            "{name} is not a command"
        );
    }
    for registered in runtime.1.split("notes::").skip(1) {
        let path: String = registered
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
            .collect();
        let name = path.rsplit("::").next().unwrap_or_default();
        if name.starts_with("notes_") {
            assert!(
                found.iter().any(|known| known == name),
                "{name} source is not checked"
            );
        }
    }
}

#[test]
fn every_notes_mutation_moves_the_history_timer() {
    let (_, sources) = COMMAND_SOURCES.split_last().unwrap();
    let mut followed = 0;
    for (file, source) in sources {
        let mutations = source.matches("NotesMutationResultDto<").count();
        let follows = source.matches("history_timer::follow(").count();
        assert_eq!(follows, mutations, "{file}: a mutation skips the timer");
        followed += follows;
    }
    assert!(followed > 0, "the sources hold mutations");
}

#[test]
fn every_refusal_carries_a_code_the_interface_reads() {
    let interface = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/lib/notes/refusals.ts"
    ));
    for refusal in [
        NOT_PERMITTED,
        UNRESOLVED,
        NO_IDENTITY,
        ACROSS_SPACES,
        SHARED_SUBPAGES,
        crate::notes::people_property::NOT_NAMEABLE,
    ] {
        let code = refusal
            .strip_prefix("Notes refused (")
            .and_then(|rest| rest.split_once("): "))
            .map(|(code, _)| code)
            .unwrap_or_else(|| panic!("{refusal}"));
        assert!(
            interface.contains(&format!("\"{code}\"")),
            "{code} is missing from refusals.ts"
        );
    }
}
