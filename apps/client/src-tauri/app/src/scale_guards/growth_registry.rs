//! Growth registry: every device-local table and the bound that keeps it from growing with age.
//!
//! Device-local tables are the vault tables the sync manifest does not replicate (derived,
//! local, engine, and undeclared tables) and the tables of device stores outside the vault,
//! such as the distraction spool. Replicated tables hold user content and are out of scope:
//! their size is the user's data.
//!
//! A table is [`Bound::Unbounded`] when rows are appended per action or event, nothing deletes
//! them by age, count, or size, and the rows are bookkeeping rather than content the user keeps.
//! Deleting a whole project, conversation, or page does not count as a bound, since an active one
//! lives for years. Every unbounded table names the scale step that bounds it, or
//! [`Owner::Unowned`] when the scale plan has no step for it yet.
//!
//! The test fails on a device-local table with no entry, on an entry whose table no longer
//! exists or is replicated, and on a duplicate entry. The count of unbounded tables is scoreboard
//! row 8 of the performance plan.

use ganbaru_sync::manifest::Classification;
use ganbaru_sync::manifest::vault::VAULT_MANIFEST;
use sqlx::SqlitePool;
use std::collections::BTreeSet;
use tauri::async_runtime::block_on;

/// Where a device-local table lives.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Store {
    /// The vault database, in a table the sync manifest does not replicate.
    Vault,
    /// The device spool shared with the native messaging host, outside the vault.
    DistractionSpool,
}

/// Who removes the growth of an unbounded table.
#[derive(Clone, Copy, Debug)]
enum Owner {
    /// The scale plan step that bounds the table.
    Step(&'static str),
    /// No step of the scale plan owns the table yet.
    Unowned,
}

/// What keeps a device-local table from growing with vault age, each with its reason.
#[derive(Clone, Copy, Debug)]
enum Bound {
    /// Rows older than a window, or beyond a count, are deleted.
    Retention(&'static str),
    /// Writers refuse or evict rows beyond a fixed count or size.
    SizeCap(&'static str),
    /// One row, or one row per setting, device, or policy.
    Fixed(&'static str),
    /// Rows exist per content item (thread, page, block, task, synced row) and go with it.
    FollowsContent(&'static str),
    /// Rows are queued work removed when the work completes.
    Transient(&'static str),
    /// Rows are history kept on purpose, such as security evidence or the signed sync log.
    KeptHistory(&'static str),
    /// Rows grow with use and nothing removes them.
    Unbounded { owner: Owner, reason: &'static str },
}

impl Bound {
    fn reason(self) -> &'static str {
        match self {
            Self::Retention(reason)
            | Self::SizeCap(reason)
            | Self::Fixed(reason)
            | Self::FollowsContent(reason)
            | Self::Transient(reason)
            | Self::KeptHistory(reason)
            | Self::Unbounded { reason, .. } => reason,
        }
    }
}

/// One registered device-local table.
struct GrowthEntry {
    store: Store,
    table: &'static str,
    bound: Bound,
}

const fn vault(table: &'static str, bound: Bound) -> GrowthEntry {
    GrowthEntry {
        store: Store::Vault,
        table,
        bound,
    }
}

const fn spool(table: &'static str, bound: Bound) -> GrowthEntry {
    GrowthEntry {
        store: Store::DistractionSpool,
        table,
        bound,
    }
}

use Bound::{Fixed, FollowsContent, KeptHistory, Retention, SizeCap, Transient};

const RECEIPT: Bound = Retention("Receipts older than seven days are pruned.");
const ADAPTIVE_DECISION: Bound = Bound::Unbounded {
    owner: Owner::Unowned,
    reason: "Adaptive Focus bookkeeping written per segment decision; deleting the run only \
             clears the link, and nothing prunes old rows.",
};
const THREAD_CONTENT: Bound =
    FollowsContent("Agent thread history the user opens, deleted with its thread.");
const RUN_CONTENT: Bound =
    FollowsContent("Provenance of one agent run or assignment, deleted with it.");
const SEARCH_INDEX: Bound = FollowsContent("Index entries per indexed content row.");
const INDEX_STATE: Bound = Fixed("One state row per index or maintenance task.");
const SYNC_PER_ROW: Bound = FollowsContent("Sync bookkeeping per synced row, writer, or space.");
const SYNC_PENDING: Bound = Transient("Pending sync work, removed once applied or resolved.");

/// Every device-local table and its bound.
const GROWTH_REGISTRY: &[GrowthEntry] = &[
    vault("calendar_edit_receipts", RECEIPT),
    vault(
        "chat_access_revocation_jobs",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One job per access revocation, kept after it completes.",
        },
    ),
    vault("chat_activities", THREAD_CONTENT),
    vault("chat_agent_run_delivered_sources", RUN_CONTENT),
    vault("chat_agent_run_usage", RUN_CONTENT),
    vault("chat_agent_runs", RUN_CONTENT),
    vault("chat_assignment_authorization_revisions", RUN_CONTENT),
    vault("chat_assignment_authorized_channel_sources", RUN_CONTENT),
    vault("chat_assignment_authorized_folder_sources", RUN_CONTENT),
    vault("chat_assignment_context_packages", RUN_CONTENT),
    vault("chat_assignment_context_sources", RUN_CONTENT),
    vault(
        "chat_assignment_dispatch_jobs",
        FollowsContent("One dispatch job per work assignment."),
    ),
    vault("chat_attachment_references", THREAD_CONTENT),
    vault("chat_attachments", THREAD_CONTENT),
    vault("chat_browser_artifacts", THREAD_CONTENT),
    vault("chat_checkpoint_failures", THREAD_CONTENT),
    vault("chat_checkpoints", THREAD_CONTENT),
    vault(
        "chat_cleanup_jobs",
        FollowsContent("One job per cleanup target, replaced on reuse."),
    ),
    vault(
        "chat_command_receipts",
        Retention("Receipts older than seven days are pruned."),
    ),
    vault("chat_communication_search_fts", SEARCH_INDEX),
    vault("chat_communication_search_rows", SEARCH_INDEX),
    vault(
        "chat_conversation_audience_state",
        FollowsContent("One row per conversation."),
    ),
    vault(
        "chat_deleted_run_cleanup_jobs",
        Transient("Removed once the revocation drain finishes the target."),
    ),
    vault("chat_drafts", FollowsContent("One draft per thread.")),
    vault(
        "chat_events",
        Bound::Unbounded {
            owner: Owner::Step("CH8"),
            reason: "Provider delta events are kept after their turn settles.",
        },
    ),
    vault(
        "chat_execution_environments",
        FollowsContent("One per working folder or scratch generation."),
    ),
    vault("chat_host_tool_invocations", RUN_CONTENT),
    vault("chat_host_tool_returned_message_revisions", RUN_CONTENT),
    vault("chat_messages", THREAD_CONTENT),
    vault(
        "chat_organizational_command_receipts",
        Retention("Receipts older than seven days are pruned."),
    ),
    vault("chat_pending_requests", THREAD_CONTENT),
    vault("chat_plans", THREAD_CONTENT),
    vault("chat_preview_tabs", THREAD_CONTENT),
    vault("chat_preview_tool_invocations", THREAD_CONTENT),
    vault(
        "chat_provider_cleanup_jobs",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One job per provider session cleanup, kept after it completes and after \
                     its thread is deleted.",
        },
    ),
    vault("chat_push_request_claims", THREAD_CONTENT),
    vault("chat_queued_attachment_references", THREAD_CONTENT),
    vault(
        "chat_queued_followups",
        FollowsContent("One queued follow-up per thread."),
    ),
    vault("chat_resource_thread_references", THREAD_CONTENT),
    vault("chat_resources", THREAD_CONTENT),
    vault(
        "chat_restore_operations",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One row per checkpoint restore, kept until the thread is deleted.",
        },
    ),
    vault(
        "chat_restore_previews",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One row per restore preview, kept until the thread is deleted.",
        },
    ),
    vault("chat_review_comments", THREAD_CONTENT),
    vault(
        "chat_scheduled_message_dispatch",
        FollowsContent("One row per scheduled message."),
    ),
    vault(
        "chat_scratch_cleanup_jobs",
        FollowsContent("One job per scratch generation."),
    ),
    vault("chat_scratch_generation_sources", RUN_CONTENT),
    vault(
        "chat_scratch_generations",
        FollowsContent("One generation per scratch scope."),
    ),
    vault("chat_scratch_promotions", RUN_CONTENT),
    vault(
        "chat_scratch_scopes",
        FollowsContent("One scope per reply thread and agent."),
    ),
    vault("chat_secret_requests", RUN_CONTENT),
    vault("chat_terminal_attachment_contexts", THREAD_CONTENT),
    vault(
        "chat_terminal_layouts",
        FollowsContent("One layout per channel and working folder."),
    ),
    vault("chat_thread_relations", THREAD_CONTENT),
    vault("chat_threads", THREAD_CONTENT),
    vault(
        "chat_timeline_change_clocks",
        FollowsContent("One clock per thread."),
    ),
    vault(
        "chat_timeline_removals",
        Retention("Removals older than the delta window are pruned."),
    ),
    vault("chat_turns", THREAD_CONTENT),
    vault("chat_user_input_drafts", THREAD_CONTENT),
    vault(
        "chat_worktrees",
        FollowsContent("One worktree per execution environment."),
    ),
    vault(
        "collaboration_shells",
        FollowsContent("One shell per shared root."),
    ),
    vault(
        "collaboration_acceptances",
        Transient("Kept until a grant answers the acceptance or the join ends."),
    ),
    vault(
        "collaboration_code_offers",
        Transient("Removed when the code is used or expires."),
    ),
    vault(
        "collaboration_declined_transfer_offers",
        FollowsContent("One row per shared space."),
    ),
    vault("collaboration_mailbox", Fixed("One row per relay mailbox.")),
    vault(
        "collaboration_mailbox_deferred",
        Transient("Removed once the deferred message is handled."),
    ),
    vault(
        "collaboration_private_admissions",
        FollowsContent("One row per private conversation and person."),
    ),
    vault(
        "collaboration_regrants",
        FollowsContent("One regrant budget per issued invitation."),
    ),
    vault(
        "collaboration_transfer_offers",
        Transient("Removed when the offer is answered."),
    ),
    vault(
        "contact_mailbox_answers",
        Transient("Removed once the answer is delivered."),
    ),
    vault(
        "contacts_local_identity",
        Fixed("The one local person identity."),
    ),
    vault(
        "distractions_usage_samples",
        Retention("Samples before the retained date window are deleted."),
    ),
    vault(
        "music_recent_selections",
        SizeCap("Writers keep only the newest selections."),
    ),
    vault(
        "music_refresh_job_entries",
        Transient("Removed when the refresh job finishes."),
    ),
    vault(
        "music_refresh_job_issues",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "Issues of every finished refresh are kept until the root is removed.",
        },
    ),
    vault(
        "music_refresh_jobs",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One job per refresh, kept after it finishes until the root is removed.",
        },
    ),
    vault(
        "music_relink_plan_entries",
        Transient("Removed with their relink plan."),
    ),
    vault(
        "music_relink_plans",
        Transient("Removed when the relink is applied or dismissed."),
    ),
    vault("music_search_fts", SEARCH_INDEX),
    vault("music_search_index_state", INDEX_STATE),
    vault("music_search_rows", SEARCH_INDEX),
    vault(
        "music_session_checkpoints",
        Fixed("One checkpoint per device."),
    ),
    vault("music_session_receipts", RECEIPT),
    vault("music_soundscape_state", Fixed("One soundscape state row.")),
    vault("music_transfer_receipts", RECEIPT),
    vault("notes_asset_references", SEARCH_INDEX),
    vault("notes_backlink_index", SEARCH_INDEX),
    vault("notes_backlink_index_state", INDEX_STATE),
    vault(
        "notes_block_view_state",
        FollowsContent("One row per block."),
    ),
    vault(
        "notes_comment_thread_mutes",
        FollowsContent("One row per comment thread and person."),
    ),
    vault(
        "notes_comment_thread_reads",
        FollowsContent("One row per comment thread and person."),
    ),
    vault(
        "notes_data_source_rollup_cache",
        FollowsContent("One cache row per rollup property and page."),
    ),
    vault("notes_edit_receipts", RECEIPT),
    vault(
        "notes_history_bundle_chunks",
        Retention("Removed with unreferenced history bundles."),
    ),
    vault(
        "notes_history_bundles",
        Retention("Bundles no retained snapshot or version references are collected."),
    ),
    vault("notes_history_maintenance_state", INDEX_STATE),
    vault("notes_link_facts", SEARCH_INDEX),
    vault("notes_link_facts_state", INDEX_STATE),
    vault(
        "notes_mention_notifications",
        FollowsContent("One row per mention in a block or comment."),
    ),
    vault(
        "notes_page_history_pending",
        FollowsContent("One pending snapshot per page."),
    ),
    vault("notes_page_history_settings", Fixed("One settings row.")),
    vault(
        "notes_page_history_snapshots",
        Retention("Page history retention prunes old snapshots."),
    ),
    vault(
        "notes_page_notification_settings",
        FollowsContent("One row per page and person."),
    ),
    vault(
        "notes_project_history_asset_pins",
        Retention("Removed with their retained project history version."),
    ),
    vault(
        "notes_project_history_bundle_references",
        Retention("Removed with their retained project history version."),
    ),
    vault(
        "notes_project_history_dirty",
        FollowsContent("One row per project."),
    ),
    vault(
        "notes_project_history_versions",
        Retention("Project history retention prunes old versions."),
    ),
    vault(
        "notes_search_dirty",
        Transient("Emptied by the next Notes search."),
    ),
    vault("notes_search_fts", SEARCH_INDEX),
    vault("notes_search_index", SEARCH_INDEX),
    vault("notes_search_index_state", INDEX_STATE),
    vault(
        "notes_sync_repair_pending",
        Transient("Removed once the repair runs."),
    ),
    vault(
        "notes_undo_state",
        SizeCap(
            "Saving evicts the least recently edited pages beyond a 256 MB budget; a deleted \
             page takes its row.",
        ),
    ),
    vault("notes_unresolved_link_index", SEARCH_INDEX),
    vault("notes_unresolved_link_index_state", INDEX_STATE),
    vault("pomodoro_adaptive_assignments", ADAPTIVE_DECISION),
    vault(
        "pomodoro_adaptive_context_snapshot_features",
        ADAPTIVE_DECISION,
    ),
    vault("pomodoro_adaptive_context_snapshots", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_context_state_history", ADAPTIVE_DECISION),
    vault(
        "pomodoro_adaptive_context_states",
        Fixed("One state per policy and context key."),
    ),
    vault("pomodoro_adaptive_data_quality_flags", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_decision_reasons", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_decision_state_scores", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_decision_values", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_decisions", ADAPTIVE_DECISION),
    vault(
        "pomodoro_adaptive_experiment_variants",
        Fixed("Variants of the configured experiments."),
    ),
    vault(
        "pomodoro_adaptive_experiments",
        Fixed("The configured experiments."),
    ),
    vault("pomodoro_adaptive_outcomes", ADAPTIVE_DECISION),
    vault("pomodoro_adaptive_planned_blocks", ADAPTIVE_DECISION),
    vault(
        "pomodoro_adaptive_policies",
        Fixed("The adaptive policies."),
    ),
    vault(
        "pomodoro_adaptive_policy_bounds",
        Fixed("Parameter bounds per policy."),
    ),
    vault("pomodoro_execution_receipts", RECEIPT),
    vault(
        "pomodoro_execution_state",
        Fixed("One execution state row."),
    ),
    vault(
        "pomodoro_run_adaptive_snapshots",
        FollowsContent("One row per Focus run, deleted with it."),
    ),
    vault("project_dependency_cascade_receipts", RECEIPT),
    vault("project_reorder_receipts", RECEIPT),
    vault("project_task_bulk_receipts", RECEIPT),
    vault(
        "project_managed_folder_locations",
        FollowsContent("One location per project managed folder on this device."),
    ),
    vault(
        "quick_note_recording_transcripts",
        FollowsContent("The words of one voice recording, deleted after its last note."),
    ),
    vault("quick_notes_search_fts", SEARCH_INDEX),
    vault("quick_notes_search_rows", SEARCH_INDEX),
    vault("sync_anchor_marks", Fixed("One mark per space.")),
    vault("sync_apply_state", Fixed("One apply state row per space.")),
    vault(
        "sync_auth_envelopes",
        KeptHistory("The signed authorization log, kept so every device verifies the same chain."),
    ),
    vault("sync_auth_refetch", SYNC_PENDING),
    vault("sync_auth_selected", Fixed("One selected chain per space.")),
    vault("sync_auth_wanted", SYNC_PENDING),
    vault("sync_baseline_verdicts", SYNC_PER_ROW),
    vault("sync_bind_cutoffs", SYNC_PER_ROW),
    vault("sync_binds", SYNC_PER_ROW),
    vault("sync_capture", SYNC_PENDING),
    vault(
        "sync_checkpoint_keys",
        Fixed("One key per checkpoint kind."),
    ),
    vault("sync_contested_classes", SYNC_PENDING),
    vault(
        "sync_denied_edits",
        FollowsContent("One entry per denied row, replaced by a later denial."),
    ),
    vault("sync_devices", Fixed("One row per enrolled device.")),
    vault("sync_displaced_versions", SYNC_PER_ROW),
    vault(
        "sync_fork_evidence",
        KeptHistory("Security evidence of a forked writer, written only on a detected fork."),
    ),
    vault("sync_held_roots", SYNC_PENDING),
    vault(
        "sync_key_collisions",
        KeptHistory("Evidence of cross-space key collisions, written only on a collision."),
    ),
    vault("sync_late_changes", SYNC_PENDING),
    vault("sync_merge_base_floor", Fixed("One floor per space.")),
    vault("sync_merge_base_frontier", SYNC_PER_ROW),
    vault("sync_merge_bases", SYNC_PER_ROW),
    vault("sync_narrowing_cutoffs", SYNC_PER_ROW),
    vault(
        "sync_ops",
        KeptHistory("The signed operation log; SY7 reports its growth for the checkpoint design."),
    ),
    vault("sync_people", SYNC_PER_ROW),
    vault(
        "sync_person_access",
        KeptHistory("Capabilities per authorization revision, read to admit old operations."),
    ),
    vault("sync_recovery_kit", Fixed("One recovery kit row.")),
    vault("sync_refused_rows", SYNC_PENDING),
    vault("sync_register_versions", SYNC_PER_ROW),
    vault("sync_released_marks", Fixed("One mark per space.")),
    vault("sync_restated_groups", SYNC_PER_ROW),
    vault("sync_row_creations", SYNC_PER_ROW),
    vault("sync_rows", SYNC_PER_ROW),
    vault("sync_scopes", SYNC_PER_ROW),
    vault("sync_seeded_tables", Fixed("One row per seeded table.")),
    vault("sync_space_closures", SYNC_PER_ROW),
    vault("sync_space_joins", SYNC_PER_ROW),
    vault(
        "sync_space_keys",
        KeptHistory("The key chain per space, kept to open older operations."),
    ),
    vault("sync_space_owners", SYNC_PER_ROW),
    vault("sync_spaces", SYNC_PER_ROW),
    vault("sync_stable", Fixed("One stability mark per space.")),
    vault("sync_stale_rows", SYNC_PENDING),
    vault(
        "sync_superseded_binds",
        KeptHistory("Binds a later chain no longer orders, kept until an admin resolves them."),
    ),
    vault(
        "sync_tombstones",
        KeptHistory("Deleted row keys, kept so a deletion wins later merges; SY7 tracks growth."),
    ),
    vault(
        "sync_unique_class_rules",
        Fixed("One rule per unique class."),
    ),
    vault("sync_unique_classes", SYNC_PER_ROW),
    vault(
        "sync_version_asset_rules",
        Fixed("One rule per asset column."),
    ),
    vault("sync_version_assets", SYNC_PER_ROW),
    vault("sync_version_refs", SYNC_PER_ROW),
    vault("sync_writers", SYNC_PER_ROW),
    spool(
        "pending_usage_samples",
        SizeCap("Writers refuse samples beyond the pending sample cap."),
    ),
    spool(
        "pending_block_events",
        SizeCap("Writers refuse events beyond the pending block event cap."),
    ),
    spool(
        "native_usage_batch_receipts",
        Bound::Unbounded {
            owner: Owner::Unowned,
            reason: "One receipt per ingested native usage batch, never pruned.",
        },
    ),
];

/// Tables of a schema: base and virtual tables, without SQLite internals, full-text shadow
/// tables, and the migration ledger.
async fn schema_tables(pool: &SqlitePool) -> Result<BTreeSet<String>, String> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM pragma_table_list
         WHERE schema = 'main' AND type IN ('table', 'virtual')
           AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("list tables: {error}"))?;
    Ok(names.into_iter().collect())
}

async fn memory_pool() -> Result<SqlitePool, String> {
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .map_err(|error| format!("open in-memory database: {error}"))
}

/// The device-local tables of the vault schema and of the device stores.
async fn device_local_tables() -> Result<BTreeSet<(Store, String)>, String> {
    let vault_pool = memory_pool().await?;
    ganbaru_db::test_support::apply_migrated_template(&vault_pool).await?;
    let mut tables = BTreeSet::new();
    for name in schema_tables(&vault_pool).await? {
        if !matches!(
            VAULT_MANIFEST.classify(&name),
            Classification::Replicated | Classification::OwnedChildren
        ) {
            tables.insert((Store::Vault, name));
        }
    }
    let spool_pool = memory_pool().await?;
    sqlx::raw_sql(ganbaru_distractions::contracts::spool::SPOOL_RESET_SQL)
        .execute(&spool_pool)
        .await
        .map_err(|error| format!("create spool tables: {error}"))?;
    for name in schema_tables(&spool_pool).await? {
        tables.insert((Store::DistractionSpool, name));
    }
    Ok(tables)
}

fn registry_failures(actual: &BTreeSet<(Store, String)>) -> Vec<String> {
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in GROWTH_REGISTRY {
        let key = (entry.store, entry.table.to_string());
        if !seen.insert(key.clone()) {
            failures.push(format!(
                "duplicate entry for {:?} {}",
                entry.store, entry.table
            ));
        }
        if !actual.contains(&key) {
            failures.push(format!(
                "stale entry: {:?} {} is not a device-local table",
                entry.store, entry.table
            ));
        }
    }
    for (store, table) in actual {
        if !seen.contains(&(*store, table.clone())) {
            failures.push(format!(
                "unregistered device-local table {store:?} {table}: register its bound"
            ));
        }
    }
    failures
}

#[test]
fn every_device_local_table_registers_its_growth_bound() {
    let actual = block_on(device_local_tables()).expect("list device-local tables");
    let failures = registry_failures(&actual);
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    let unbounded: Vec<(&str, Owner)> = GROWTH_REGISTRY
        .iter()
        .filter_map(|entry| match entry.bound {
            Bound::Unbounded { owner, .. } => Some((entry.table, owner)),
            _ => None,
        })
        .collect();
    let owned = unbounded
        .iter()
        .filter(|(_, owner)| matches!(owner, Owner::Step(_)))
        .count();
    println!(
        "scoreboard row 8: {} device-local tables grow without bound ({owned} owned by a scale \
         step, {} unowned) of {} registered",
        unbounded.len(),
        unbounded.len() - owned,
        GROWTH_REGISTRY.len()
    );
    for (table, owner) in &unbounded {
        match owner {
            Owner::Step(step) => println!("  {step}: {table}"),
            Owner::Unowned => println!("  unowned: {table}"),
        }
    }
}

#[test]
fn every_growth_bound_states_its_reason_and_step() {
    for entry in GROWTH_REGISTRY {
        let reason = entry.bound.reason();
        assert!(
            reason.len() > 1
                && reason.starts_with(|first: char| first.is_ascii_uppercase())
                && reason.ends_with('.'),
            "{}: the reason must be a sentence: {reason:?}",
            entry.table
        );
        if let Bound::Unbounded {
            owner: Owner::Step(step),
            ..
        } = entry.bound
        {
            assert!(
                step.len() >= 3
                    && step.starts_with(|first: char| first.is_ascii_uppercase())
                    && step.ends_with(|last: char| last.is_ascii_digit()),
                "{}: {step:?} is not a scale step ID",
                entry.table
            );
        }
    }
}

#[test]
fn registry_failures_report_unregistered_and_stale_tables() {
    let mut actual: BTreeSet<(Store, String)> = GROWTH_REGISTRY
        .iter()
        .map(|entry| (entry.store, entry.table.to_string()))
        .collect();
    assert!(registry_failures(&actual).is_empty());

    actual.insert((Store::Vault, "new_device_table".to_string()));
    let removed = (Store::DistractionSpool, "pending_block_events".to_string());
    actual.remove(&removed);
    let failures = registry_failures(&actual);
    assert_eq!(failures.len(), 2, "{failures:?}");
    assert!(failures.iter().any(|failure| failure.contains("unregistered")
        && failure.contains("new_device_table")));
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("stale") && failure.contains("pending_block_events"))
    );
}
