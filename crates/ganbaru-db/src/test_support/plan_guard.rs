//! Query plan guard: finds full scans of growing tables in `EXPLAIN QUERY PLAN` output.
//!
//! A query that scans a table whose row count grows with the vault gets slower as the vault ages,
//! even when every test passes on a small database. The guard reads the plan SQLite picks for a
//! statement and reports every scan of a table in [`GROWING_TABLES`]. A caller compares those
//! scans with a registry of [`RegisteredScan`] entries: each scan must be registered, either as
//! an accepted scan with a reason or as an expected failure owned by a scale step, and each entry
//! must still match a scan.
//!
//! Plans depend on the statistics SQLite holds. The product never runs `ANALYZE` itself; it runs
//! `PRAGMA optimize` when it opens a vault, which may analyze tables and leave `sqlite_stat1`
//! rows that describe the row counts of that moment. A guard reads plans after
//! [`clear_statistics`], so a plan reflects the shape of the query and its indexes rather than
//! the row counts of small test data, and a fix holds whether or not a vault has statistics.
//! `EXPLAIN QUERY PLAN` on a write shows the plan of the statement itself; the plans of triggers
//! it fires and of foreign key checks are not part of the output.

use sqlx::{Row, SqlitePool};
use std::collections::{BTreeMap, BTreeSet};

/// Tables whose row count grows with user content, history, or time.
///
/// A full scan of one of these tables costs time in proportion to the age and size of the vault.
/// Every base table of the schema is listed either here or in [`SMALL_TABLES`]; a test keeps the
/// two lists complete and disjoint, so a new table must be placed in one of them. Full-text
/// search virtual tables and their shadow tables are not listed: their plans show as virtual
/// table access.
pub const GROWING_TABLES: &[&str] = &[
    "calendar_edit_receipts",
    "calendar_event_alarms",
    "calendar_event_archive_alarms",
    "calendar_event_archive_attendees",
    "calendar_event_archive_categories",
    "calendar_event_archive_exdates",
    "calendar_event_archive_extended_properties",
    "calendar_event_archive_import_objects",
    "calendar_event_archive_music_assignments",
    "calendar_event_archive_notifications",
    "calendar_event_archive_organizers",
    "calendar_event_archive_override_extended_properties",
    "calendar_event_archive_overrides",
    "calendar_event_archive_pomodoro_config_count_rhythms",
    "calendar_event_archive_pomodoro_config_sequence_steps",
    "calendar_event_archive_pomodoro_configs",
    "calendar_event_archive_rdates",
    "calendar_event_archive_task_links",
    "calendar_event_archives",
    "calendar_event_attendees",
    "calendar_event_categories",
    "calendar_event_exdates",
    "calendar_event_extended_properties",
    "calendar_event_notifications",
    "calendar_event_organizers",
    "calendar_event_override_extended_properties",
    "calendar_event_overrides",
    "calendar_event_pomodoro_config_count_rhythms",
    "calendar_event_pomodoro_config_sequence_steps",
    "calendar_event_pomodoro_configs",
    "calendar_event_rdates",
    "calendar_events",
    "chat_access_revocation_jobs",
    "chat_activities",
    "chat_agent_channel_memberships",
    "chat_agent_policy_revisions",
    "chat_agent_run_delivered_sources",
    "chat_agent_run_usage",
    "chat_agent_runs",
    "chat_agent_usage_daily",
    "chat_assignment_authorization_revisions",
    "chat_assignment_authorized_channel_sources",
    "chat_assignment_authorized_folder_sources",
    "chat_assignment_context_packages",
    "chat_assignment_context_sources",
    "chat_assignment_dispatch_jobs",
    "chat_attachment_references",
    "chat_attachments",
    "chat_browser_artifacts",
    "chat_channel_notes",
    "chat_channel_reference_targets",
    "chat_channels",
    "chat_checkpoint_failures",
    "chat_checkpoints",
    "chat_cleanup_jobs",
    "chat_command_receipts",
    "chat_communication_attachment_references",
    "chat_communication_message_revisions",
    "chat_communication_messages",
    "chat_communication_search_rows",
    "chat_conversation_audience_state",
    "chat_conversation_items",
    "chat_conversation_memberships",
    "chat_conversation_read_cursors",
    "chat_conversations",
    "chat_deleted_run_cleanup_jobs",
    "chat_drafts",
    "chat_events",
    "chat_execution_environment_reference_targets",
    "chat_host_tool_invocations",
    "chat_host_tool_returned_message_revisions",
    "chat_message_reactions",
    "chat_message_references",
    "chat_messages",
    "chat_notes_page_reference_targets",
    "chat_organizational_command_receipts",
    "chat_participant_reference_targets",
    "chat_participants",
    "chat_pending_requests",
    "chat_plans",
    "chat_preview_tool_invocations",
    "chat_provider_cleanup_jobs",
    "chat_push_approvals",
    "chat_push_request_claims",
    "chat_queued_attachment_references",
    "chat_queued_followups",
    "chat_remembered_approvals",
    "chat_reply_thread_read_cursors",
    "chat_reply_threads",
    "chat_resource_thread_references",
    "chat_resources",
    "chat_restore_operations",
    "chat_restore_previews",
    "chat_review_comments",
    "chat_scheduled_message_attachment_references",
    "chat_scheduled_message_dispatch",
    "chat_scheduled_message_recurrences",
    "chat_scheduled_message_references",
    "chat_scheduled_messages",
    "chat_scratch_cleanup_jobs",
    "chat_scratch_generation_sources",
    "chat_scratch_generations",
    "chat_scratch_promotions",
    "chat_scratch_scopes",
    "chat_secret_requests",
    "chat_task_reference_targets",
    "chat_terminal_attachment_contexts",
    "chat_thread_relations",
    "chat_threads",
    "chat_timeline_change_clocks",
    "chat_timeline_removals",
    "chat_turns",
    "chat_user_input_drafts",
    "chat_work_assignment_inputs",
    "chat_work_assignments",
    "chat_work_semantic_updates",
    "chat_working_folder_reference_targets",
    "chat_workspace_path_reference_targets",
    "chat_worktrees",
    "collaboration_agent_grants",
    "collaboration_placements",
    "collaboration_scope_context",
    "collaboration_shells",
    "collaboration_space_agents",
    "collaboration_space_members",
    "collaboration_acceptances",
    "collaboration_code_offers",
    "collaboration_declined_transfer_offers",
    "collaboration_mailbox_deferred",
    "collaboration_private_admissions",
    "collaboration_records",
    "collaboration_regrants",
    "collaboration_transfer_offers",
    "contact_mailbox_answers",
    "contact_requests",
    "contacts",
    "distractions_block_event_rule_snapshots",
    "distractions_block_events",
    "distractions_usage_samples",
    "distractions_usage_totals",
    "icalendar_component_projection_warnings",
    "icalendar_component_properties",
    "icalendar_components",
    "icalendar_object_diagnostics",
    "icalendar_objects",
    "icalendar_property_parameters",
    "icalendar_value_nodes",
    "music_context_assignments",
    "music_item_signals",
    "music_item_skip_ranges",
    "music_library_items",
    "music_listening_statistics",
    "music_local_locations",
    "music_playlist_memberships",
    "music_playlists",
    "music_refresh_job_entries",
    "music_refresh_job_issues",
    "music_refresh_jobs",
    "music_relink_plan_entries",
    "music_relink_plans",
    "music_search_rows",
    "music_session_checkpoints",
    "music_session_receipts",
    "music_snoozes",
    "music_source_collection_items",
    "music_source_collections",
    "music_transfer_receipts",
    "notes_asset_references",
    "notes_assets",
    "notes_backlink_index",
    "notes_block_view_state",
    "notes_blocks",
    "notes_comment_reactions",
    "notes_comment_thread_anchors",
    "notes_comment_thread_mutes",
    "notes_comment_thread_reads",
    "notes_comment_threads",
    "notes_comments",
    "notes_data_source_properties",
    "notes_data_source_property_options",
    "notes_data_source_rollup_cache",
    "notes_data_source_template_blocks",
    "notes_data_source_templates",
    "notes_data_sources",
    "notes_database_views",
    "notes_databases",
    "notes_edit_receipts",
    "notes_folders",
    "notes_history_bundle_chunks",
    "notes_history_bundles",
    "notes_link_facts",
    "notes_mention_notifications",
    "notes_page_aliases",
    "notes_page_history_pending",
    "notes_page_history_snapshots",
    "notes_page_notification_settings",
    "notes_page_property_values",
    "notes_page_template_blocks",
    "notes_page_templates",
    "notes_pages",
    "notes_project_history_asset_pins",
    "notes_project_history_bundle_references",
    "notes_project_history_dirty",
    "notes_project_history_versions",
    "notes_relation_edges",
    "notes_search_dirty",
    "notes_search_index",
    "notes_suggestions",
    "notes_sync_repair_pending",
    "notes_undo_state",
    "notes_unresolved_link_index",
    "pomodoro_adaptive_assignments",
    "pomodoro_adaptive_context_snapshot_features",
    "pomodoro_adaptive_context_snapshots",
    "pomodoro_adaptive_context_state_history",
    "pomodoro_adaptive_data_quality_flags",
    "pomodoro_adaptive_decision_reasons",
    "pomodoro_adaptive_decision_state_scores",
    "pomodoro_adaptive_decision_values",
    "pomodoro_adaptive_decisions",
    "pomodoro_adaptive_outcomes",
    "pomodoro_adaptive_planned_blocks",
    "pomodoro_device_activity",
    "pomodoro_execution_receipts",
    "pomodoro_pauses",
    "pomodoro_run_adaptive_snapshots",
    "pomodoro_run_count_rhythms",
    "pomodoro_run_events",
    "pomodoro_run_sequence_steps",
    "pomodoro_runs",
    "pomodoro_segments",
    "project_agents",
    "project_checklist_items",
    "project_custom_emojis",
    "project_custom_field_option_values",
    "project_custom_field_options",
    "project_custom_field_person_values",
    "project_custom_field_values",
    "project_custom_fields",
    "project_dependency_cascade_receipts",
    "project_groups",
    "project_managed_folder_locations",
    "project_primary_working_folders",
    "project_priorities",
    "project_reorder_receipts",
    "project_sections",
    "project_statuses",
    "project_tags",
    "project_task_bulk_receipts",
    "project_task_change_events",
    "project_task_dependencies",
    "project_task_event_links",
    "project_task_people",
    "project_task_tag_links",
    "project_tasks",
    "project_view_preferences",
    "project_views",
    "project_working_folders",
    "projects",
    "quick_note_checklist_items",
    "quick_note_images",
    "quick_note_recording_transcripts",
    "quick_note_recordings",
    "quick_note_reminders",
    "quick_note_tags",
    "quick_note_text_runs",
    "quick_notes",
    "quick_notes_search_rows",
    "sync_auth_envelopes",
    "sync_auth_refetch",
    "sync_auth_selected",
    "sync_auth_wanted",
    "sync_baseline_verdicts",
    "sync_bind_cutoffs",
    "sync_binds",
    "sync_capture",
    "sync_contested_classes",
    "sync_denied_edits",
    "sync_displaced_versions",
    "sync_fork_evidence",
    "sync_held_roots",
    "sync_key_collisions",
    "sync_late_changes",
    "sync_merge_base_frontier",
    "sync_merge_bases",
    "sync_narrowing_cutoffs",
    "sync_ops",
    "sync_people",
    "sync_person_access",
    "sync_refused_rows",
    "sync_register_versions",
    "sync_restated_groups",
    "sync_row_creations",
    "sync_rows",
    "sync_scopes",
    "sync_space_closures",
    "sync_space_joins",
    "sync_space_keys",
    "sync_space_owners",
    "sync_spaces",
    "sync_stale_rows",
    "sync_superseded_binds",
    "sync_tombstones",
    "sync_unique_classes",
    "sync_version_assets",
    "sync_version_refs",
    "sync_writers",
];

/// Tables whose row count stays small whatever the vault holds: singletons, per-device or fixed
/// definitions, and short lists a person edits by hand, such as calendars, agents, themes, and
/// blocking rules. A full scan of one of these tables is cheap at any vault age.
pub const SMALL_TABLES: &[&str] = &[
    "calendars",
    "chat_agent_app_settings",
    "chat_agents",
    "chat_execution_environments",
    "chat_preview_tabs",
    "chat_project_agent_settings",
    "chat_provider_device_status",
    "chat_terminal_layouts",
    "collaboration_mailbox",
    "contact_card",
    "contacts_local_identity",
    "device_enrollments",
    "distractions_app_category_rules",
    "distractions_app_list_rules",
    "distractions_app_rules",
    "distractions_category_rules",
    "distractions_custom_categories",
    "distractions_device_apps",
    "distractions_host_rules",
    "distractions_settings",
    "distractions_usage_limit_categories",
    "distractions_usage_limit_entries",
    "distractions_usage_limits",
    "event_defaults",
    "music_local_roots",
    "music_recent_selections",
    "music_root_device_links",
    "music_search_index_state",
    "music_soundscape_preset_sounds",
    "music_soundscape_presets",
    "music_soundscape_state",
    "music_soundscapes",
    "notes_backlink_index_state",
    "notes_history_maintenance_state",
    "notes_link_facts_state",
    "notes_page_history_settings",
    "notes_search_index_state",
    "notes_unresolved_link_index_state",
    "pomodoro_adaptive_context_states",
    "pomodoro_adaptive_experiment_variants",
    "pomodoro_adaptive_experiments",
    "pomodoro_adaptive_policies",
    "pomodoro_adaptive_policy_bounds",
    "pomodoro_control_requests",
    "pomodoro_execution_state",
    "sync_anchor_marks",
    "sync_apply_state",
    "sync_checkpoint_keys",
    "sync_devices",
    "sync_merge_base_floor",
    "sync_recovery_kit",
    "sync_released_marks",
    "sync_seeded_tables",
    "sync_stable",
    "sync_unique_class_rules",
    "sync_version_asset_rules",
    "theme_event_palette",
    "theme_seed_event_palette",
    "theme_seed_tokens",
    "theme_tokens",
    "themes",
    "vault_preferences",
];

/// One row of `EXPLAIN QUERY PLAN` output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanRow {
    /// Row id that child rows name as their parent.
    pub id: i64,
    /// Id of the parent row, or zero at the top level.
    pub parent: i64,
    /// Plan step text, such as `SCAN t` or `SEARCH t USING INDEX i (a=?)`.
    pub detail: String,
}

/// A full scan of a growing table found in a plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanScan {
    /// Growing table that the scan reads.
    pub table: &'static str,
    /// Plan step text that reads it.
    pub detail: String,
}

/// Runs `EXPLAIN QUERY PLAN` on `sql` without binding values.
///
/// Unbound parameters read as `NULL`; plans do not depend on parameter values, apart from the
/// `LIKE` optimization and partial index matching on literal values, which bound parameters do
/// not enable either.
///
/// # Errors
///
/// Returns the SQLite error with the statement text when SQLite cannot prepare the statement.
pub async fn explain(pool: &SqlitePool, sql: &str) -> Result<Vec<PlanRow>, String> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}")))
        .fetch_all(pool)
        .await
        .map_err(|error| format!("explain {sql}: {error}"))?;
    Ok(rows
        .into_iter()
        .map(|row| PlanRow {
            id: row.get("id"),
            parent: row.get("parent"),
            detail: row.get("detail"),
        })
        .collect())
}

/// Returns the SQL text of every view in the schema.
///
/// Plans of a query over a view name the tables inside the view by their aliases in the view
/// definition, so the classifier reads the definitions along with the query.
///
/// # Errors
///
/// Returns an error when the schema cannot be read.
pub async fn view_definitions(pool: &SqlitePool) -> Result<Vec<String>, String> {
    sqlx::query_scalar("SELECT sql FROM sqlite_schema WHERE type = 'view' AND sql IS NOT NULL")
        .fetch_all(pool)
        .await
        .map_err(|error| format!("read view definitions: {error}"))
}

/// Deletes the planner statistics of the database behind `pool` and makes SQLite reload them,
/// so plans read afterward do not depend on the row counts of the data. Returns the number of
/// `sqlite_stat1` rows removed.
///
/// `pool` must hold one connection, since SQLite reloads statistics per connection.
///
/// # Errors
///
/// Returns an error when the statistics cannot be read, deleted, or reloaded.
pub async fn clear_statistics(pool: &SqlitePool) -> Result<u64, String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_schema
         WHERE type = 'table' AND name IN ('sqlite_stat1', 'sqlite_stat4')",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("list statistics tables: {error}"))?;
    let mut removed = 0;
    if tables.iter().any(|name| name == "sqlite_stat1") {
        removed = sqlx::query("DELETE FROM sqlite_stat1")
            .execute(pool)
            .await
            .map_err(|error| format!("delete sqlite_stat1: {error}"))?
            .rows_affected();
    }
    if tables.iter().any(|name| name == "sqlite_stat4") {
        sqlx::query("DELETE FROM sqlite_stat4")
            .execute(pool)
            .await
            .map_err(|error| format!("delete sqlite_stat4: {error}"))?;
    }
    sqlx::query("ANALYZE sqlite_schema")
        .execute(pool)
        .await
        .map_err(|error| format!("reload statistics: {error}"))?;
    Ok(removed)
}

/// Returns every scan of a growing table in `plan`.
///
/// Plan rows name a table by the alias the statement gives it, so the classifier resolves each
/// scanned name through the aliases declared in `sql` and in `context` (view definitions). A
/// name that resolves to no growing table, such as a common table expression, a subquery, or a
/// materialized view, is not reported, since its own plan rows show the tables it reads. An
/// alias that two statements give to different growing tables reports both tables.
///
/// These rows count as scans:
/// - `SCAN t` and `SCAN t USING [COVERING] INDEX i`, which read every row or index entry.
/// - `SEARCH t USING AUTOMATIC [COVERING|PARTIAL] INDEX`, which builds the index by reading
///   every row each time the statement runs.
///
/// These do not: `SEARCH ... USING INDEX` or `INTEGER PRIMARY KEY`, virtual table access,
/// constant rows, and structural rows such as `CO-ROUTINE`, `MATERIALIZE`, `USE TEMP B-TREE`,
/// `MULTI-INDEX OR`, and compound query markers.
pub fn growing_scans(
    sql: &str,
    context: &[String],
    plan: &[PlanRow],
    growing: &[&'static str],
) -> Vec<PlanScan> {
    let mut aliases = alias_map(sql, growing);
    for definition in context {
        for (alias, tables) in alias_map(definition, growing) {
            aliases.entry(alias).or_default().extend(tables);
        }
    }
    let mut scans = Vec::new();
    for row in plan {
        let Some(name) = scanned_name(&row.detail) else {
            continue;
        };
        for table in resolve(&name, &aliases, growing) {
            let scan = PlanScan {
                table,
                detail: row.detail.clone(),
            };
            if !scans.contains(&scan) {
                scans.push(scan);
            }
        }
    }
    scans
}

/// Returns the plan step of a `DELETE` that finds its rows in a full-text table by a column the
/// table does not index, which reads every entry of the search index.
///
/// FTS5 names the access path after `VIRTUAL TABLE INDEX 0:`: `=` for one rowid, `M` for a
/// match, and nothing when it reads the whole table. A `DELETE` without a `WHERE` clause empties
/// the table and is not reported.
pub fn unindexed_search_delete(sql: &str, plan: &[PlanRow]) -> Option<String> {
    let words = tokenize(sql);
    let is_word = |token: &Token, expected: &str| matches!(token, Token::Word(word) if word.eq_ignore_ascii_case(expected));
    let filtered_delete = words.first().is_some_and(|token| is_word(token, "delete"))
        && words.iter().any(|token| is_word(token, "where"));
    if !filtered_delete {
        return None;
    }
    plan.iter()
        .map(|row| row.detail.trim())
        .find(|detail| detail.starts_with("SCAN ") && detail.ends_with(" VIRTUAL TABLE INDEX 0:"))
        .map(str::to_owned)
}

/// Returns the table name or alias a scan row reads, or `None` for rows that are not scans.
fn scanned_name(detail: &str) -> Option<String> {
    let detail = detail.trim();
    if let Some(rest) = detail.strip_prefix("SCAN ") {
        if rest.starts_with("CONSTANT ROW") || rest.contains(" VIRTUAL TABLE ") {
            return None;
        }
        return rest.split_whitespace().next().map(unquote);
    }
    if let Some(rest) = detail.strip_prefix("SEARCH ") {
        let mut words = rest.split_whitespace();
        let name = words.next()?;
        let automatic = words.next() == Some("USING") && words.next() == Some("AUTOMATIC");
        return automatic.then(|| unquote(name));
    }
    None
}

fn resolve(
    name: &str,
    aliases: &BTreeMap<String, BTreeSet<&'static str>>,
    growing: &[&'static str],
) -> Vec<&'static str> {
    if let Some(table) = growing
        .iter()
        .find(|table| table.eq_ignore_ascii_case(name))
    {
        return vec![table];
    }
    aliases
        .get(&name.to_ascii_lowercase())
        .map(|tables| tables.iter().copied().collect())
        .unwrap_or_default()
}

/// Words that can follow a table name in a statement and therefore never name an alias.
const NOT_ALIASES: &[&str] = &[
    "and",
    "as",
    "cross",
    "default",
    "do",
    "else",
    "end",
    "except",
    "from",
    "full",
    "group",
    "having",
    "in",
    "indexed",
    "inner",
    "intersect",
    "is",
    "join",
    "left",
    "limit",
    "natural",
    "not",
    "on",
    "or",
    "order",
    "outer",
    "returning",
    "right",
    "select",
    "set",
    "then",
    "union",
    "using",
    "values",
    "when",
    "where",
    "window",
];

/// Maps each alias declared for a growing table in `sql` to the tables it names.
fn alias_map(sql: &str, growing: &[&'static str]) -> BTreeMap<String, BTreeSet<&'static str>> {
    let tokens = tokenize(sql);
    let mut aliases: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    for (index, token) in tokens.iter().enumerate() {
        let Token::Word(word) = token else {
            continue;
        };
        let Some(table) = growing
            .iter()
            .find(|table| table.eq_ignore_ascii_case(word))
        else {
            continue;
        };
        let mut next = index + 1;
        if matches!(tokens.get(next), Some(Token::Word(word)) if word.eq_ignore_ascii_case("as")) {
            next += 1;
        }
        let Some(Token::Word(alias)) = tokens.get(next) else {
            continue;
        };
        let alias = alias.to_ascii_lowercase();
        let qualifier_or_call = matches!(tokens.get(next + 1), Some(Token::Punct('.' | '(')));
        if NOT_ALIASES.contains(&alias.as_str()) || qualifier_or_call {
            continue;
        }
        aliases.entry(alias).or_default().insert(table);
    }
    aliases
}

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Punct(char),
}

/// Splits SQL into words and punctuation, dropping string literals, numbers, and comments and
/// unquoting quoted identifiers.
fn tokenize(sql: &str) -> Vec<Token> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        let next = chars.get(index + 1).copied();
        if current.is_whitespace() {
            index += 1;
        } else if current == '-' && next == Some('-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
        } else if current == '/' && next == Some('*') {
            index += 2;
            while index < chars.len()
                && !(chars[index] == '*' && chars.get(index + 1) == Some(&'/'))
            {
                index += 1;
            }
            index += 2;
        } else if current == '\'' {
            index = skip_quoted(&chars, index, '\'').0;
        } else if matches!(current, '"' | '`' | '[') {
            let close = if current == '[' { ']' } else { current };
            let (end, text) = skip_quoted(&chars, index, close);
            tokens.push(Token::Word(text));
            index = end;
        } else if current.is_alphabetic() || current == '_' {
            let start = index;
            while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
                index += 1;
            }
            tokens.push(Token::Word(chars[start..index].iter().collect()));
        } else if current.is_ascii_digit() {
            while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '.') {
                index += 1;
            }
        } else {
            tokens.push(Token::Punct(current));
            index += 1;
        }
    }
    tokens
}

/// Reads a quoted run that starts at `start`, where a doubled closing character escapes itself.
/// Returns the index after the closing character and the unquoted text.
fn skip_quoted(chars: &[char], start: usize, close: char) -> (usize, String) {
    let mut text = String::new();
    let mut index = start + 1;
    while index < chars.len() {
        if chars[index] == close {
            if close != ']' && chars.get(index + 1) == Some(&close) {
                text.push(close);
                index += 2;
                continue;
            }
            return (index + 1, text);
        }
        text.push(chars[index]);
        index += 1;
    }
    (index, text)
}

fn unquote(name: &str) -> String {
    name.trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
        .to_string()
}

/// Collapses runs of whitespace so registry fragments match statements however they are laid
/// out.
pub fn normalize_sql(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why a registered scan is allowed today.
#[derive(Clone, Copy, Debug)]
pub enum ScanVerdict {
    /// The scan is a known cost that a scale step owns; the step removes the entry when it
    /// removes the scan.
    ExpectedFailure {
        /// Step ID in the scale plan, such as `PR2`.
        step: &'static str,
        /// Why the plan scans and what the step changes.
        reason: &'static str,
    },
    /// The scan is acceptable at any vault size.
    Accepted {
        /// Why the scan stays cheap or is unavoidable.
        reason: &'static str,
    },
}

/// A scan of a growing table that a guard allows.
#[derive(Clone, Copy, Debug)]
pub struct RegisteredScan {
    /// Text that appears in the normalized statement, distinctive enough to name one query.
    pub fragment: &'static str,
    /// Growing table the plan scans.
    pub table: &'static str,
    /// Why the scan is allowed.
    pub verdict: ScanVerdict,
}

impl RegisteredScan {
    /// Whether the entry counts toward the expected failures the scale plan must remove.
    pub fn is_expected_failure(&self) -> bool {
        matches!(self.verdict, ScanVerdict::ExpectedFailure { .. })
    }
}

/// A scan of a growing table seen while running a statement.
#[derive(Clone, Debug)]
pub struct ObservedScan {
    /// Normalized statement text.
    pub sql: String,
    /// Growing table the plan scans.
    pub table: &'static str,
    /// Plan step text that reads it.
    pub detail: String,
}

/// Compares observed scans with the registry.
///
/// # Errors
///
/// Returns one message per observed scan that no entry covers and per entry that no observed
/// scan matches, so a fixed scan cannot leave a stale entry behind.
pub fn check_registry(
    observed: &[ObservedScan],
    registry: &[RegisteredScan],
) -> Result<(), Vec<String>> {
    let matches = |entry: &RegisteredScan, scan: &ObservedScan| {
        entry.table == scan.table && scan.sql.contains(&normalize_sql(entry.fragment))
    };
    let mut failures = Vec::new();
    for scan in observed {
        if !registry.iter().any(|entry| matches(entry, scan)) {
            failures.push(format!(
                "unregistered scan of {} ({}) in: {}",
                scan.table, scan.detail, scan.sql
            ));
        }
    }
    for entry in registry {
        if !observed.iter().any(|scan| matches(entry, scan)) {
            failures.push(format!(
                "stale registry entry: no observed scan of {} in a statement containing {:?}",
                entry.table, entry.fragment
            ));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

#[cfg(test)]
mod tests;
