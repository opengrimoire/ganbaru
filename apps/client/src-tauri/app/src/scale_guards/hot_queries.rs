//! Hot query plan guard: the plans of the statements hot backend actions run.
//!
//! The test opens the `tiny` seeded vault through the product's pool registry, runs the sync key
//! conversion and initializes its sync space as a vault open does, then runs each named action
//! with the statement trace on. Every traced statement is explained against the same database
//! and checked with [`plan_guard::growing_scans`]. Each full scan of a growing table must match
//! an entry of [`HOT_QUERY_SCANS`], and each entry must still match a scan.
//!
//! Plans must not depend on row counts. The vault is opened as the product opens it, whose
//! `PRAGMA optimize` may analyze the small seeded tables, so the test clears those statistics
//! with [`plan_guard::clear_statistics`] before it explains anything and prints how many rows it
//! removed. A scan that only disappears with statistics is not a fix.
//!
//! To remove an expected failure, change the query so its plan no longer scans the table, delete
//! the entry, and run the test: a leftover entry fails as stale. A new scan fails with a
//! suggested entry. The number of scans that expected failures cover, one per statement and
//! table, is scoreboard row 1 of the performance plan.

use crate::benchmark::seeded_vault::{
    SEEDED_VAULT_ID, SeedOptions, SeedProfile, names, seeded_database,
};
use crate::first_use_contracts::SqlTrace;
use ganbaru_chat_contracts::models::{ChatChannelId, ChatReplyThreadId, ChatThreadId};
use ganbaru_db::test_support::plan_guard::{
    self, GROWING_TABLES, ObservedScan, RegisteredScan, ScanVerdict,
};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use tauri::async_runtime::block_on;

/// History segments the adaptive Focus reads load. Plans do not depend on the limit value; the
/// product's own limits are private to the Focus execution module.
const ADAPTIVE_HISTORY_SEGMENTS: i64 = 80;
/// Replay opportunities the adaptive replay read loads.
const ADAPTIVE_REPLAY_OPPORTUNITIES: i64 = 50;
/// Days of the Calendar window around the anchor, as a week view with its neighbors loads.
const CALENDAR_WINDOW_DAYS: i64 = 7;
/// Rows of a page for paged reads, small enough that the `tiny` vault has a second page.
const SMALL_PAGE: i64 = 5;

const fn expected(
    step: &'static str,
    table: &'static str,
    fragment: &'static str,
    reason: &'static str,
) -> RegisteredScan {
    RegisteredScan {
        fragment,
        table,
        verdict: ScanVerdict::ExpectedFailure { step, reason },
    }
}

const fn accepted(
    table: &'static str,
    fragment: &'static str,
    reason: &'static str,
) -> RegisteredScan {
    RegisteredScan {
        fragment,
        table,
        verdict: ScanVerdict::Accepted { reason },
    }
}

/// Step label of an expected failure that no step of the scale plan owns yet.
const UNOWNED: &str = "unowned";

const RT2_CONVERSION: &str = "substr(sync_key, 1, length(?1)) = ?1";
const RT2_REASON: &str = "Sync key conversion runs at every vault open and filters with a \
                          substr prefix that no index answers; RT2 uses the range form or \
                          records completion.";
const CA1_WINDOW: &str = "WITH selected AS MATERIALIZED";
const CA1_REASON: &str = "The window filter wraps columns in functions inside an OR with three \
                          EXISTS, so every window read walks all events and their children; \
                          CA1 makes the bounds indexable.";
const CH1_CHILDREN: &str = "SELECT item.conversation_id, item.reply_thread_id, item.order_key, \
                            item.created_at, EXISTS";
const CH1_REASON: &str = "The channel page reads children per message through correlated \
                          subqueries; CH1 reads each child kind once per page.";
const CH3_REASON: &str = "No index leads with reply_thread_id on chat_conversation_items; CH3 \
                          adds (reply_thread_id, order_key, id) and splits the OR.";
const CH5_CHANNELS: &str = "WITH open_assignment_attention AS";
const CH5_REASON: &str = "The channel summary read counts messages and threads per channel \
                          through correlated reads; CH5 groups the counts in one read.";
const NO1_FINGERPRINT: &str = "SELECT 'pages' AS source, COUNT(*) AS source_count";
const NO1_REASON: &str = "Search fingerprints every Notes table before each query; NO1 \
                          fingerprints by a maintained revision.";
const NO9_RELATIONS: &str = "relation_property.data_source_id GROUP BY link.target_page_id";
const NO9_REASON: &str = "Page open resolves relation links through a view without a usable \
                          index; NO9 bounds the outline and its predicates.";
const NO11_CHUNKS: &str = "DELETE FROM notes_history_bundle_chunks WHERE parent_hash NOT IN";
const NO11_BUNDLES: &str = "DELETE FROM notes_history_bundles WHERE NOT EXISTS";
const NO11_REASON: &str = "History retention collects unreferenced bundles across the whole \
                           vault after each snapshot; NO11 scopes it to the page.";
const PR15_REASON: &str = "Kanban counts and ranks tasks per status with a lookup by status \
                           that no index leads with; PR15 loads one grouped and one ranked read.";
const MQ3A_PAGE: &str = "FROM quick_notes q WHERE q.archived = 0 AND q.trashed_at IS NULL";
const SY3A_REASON: &str = "Status counts walk sync bookkeeping on every pass; SY3a counts \
                           through the partial index without building offers.";
const WORKSPACE_REASON: &str = "The Projects workspace reads every project, group, and view on \
                                open; no scale step bounds it yet.";

/// Every full scan of a growing table that the hot actions run today.
const HOT_QUERY_SCANS: &[RegisteredScan] = &[
    // RT2: sync key conversion at vault open.
    expected(
        "RT2",
        "calendar_event_archive_import_objects",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "chat_agent_channel_memberships",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "chat_conversation_memberships",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "chat_conversation_read_cursors",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "chat_reply_thread_read_cursors",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected("RT2", "notes_comment_reactions", RT2_CONVERSION, RT2_REASON),
    expected(
        "RT2",
        "notes_data_source_properties",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "notes_data_source_property_options",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "notes_page_property_values",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected("RT2", "notes_relation_edges", RT2_CONVERSION, RT2_REASON),
    expected("RT2", "project_agents", RT2_CONVERSION, RT2_REASON),
    expected(
        "RT2",
        "project_custom_field_values",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected("RT2", "project_priorities", RT2_CONVERSION, RT2_REASON),
    expected(
        "RT2",
        "project_task_dependencies",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "project_task_event_links",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected("RT2", "project_task_people", RT2_CONVERSION, RT2_REASON),
    expected("RT2", "project_task_tag_links", RT2_CONVERSION, RT2_REASON),
    expected(
        "RT2",
        "project_view_preferences",
        RT2_CONVERSION,
        RT2_REASON,
    ),
    expected(
        "RT2",
        "chat_attachments",
        "managed_relative_path FROM chat_attachments ORDER BY id",
        "Conversion reads every Chat attachment at each vault open; RT2 records completion.",
    ),
    expected(
        "RT2",
        "chat_attachments",
        "SELECT sha256, mime_type, managed_relative_path FROM chat_attachments",
        "Conversion reads every Chat attachment a second time at each vault open; RT2 records \
         completion.",
    ),
    expected(
        "RT2",
        "project_custom_emojis",
        "FROM project_custom_emojis WHERE asset_byte_size IS NULL",
        "The Projects conversion looks for emojis without a byte size at each vault open; RT2 \
         records completion.",
    ),
    // CA1: Calendar window reads.
    expected("CA1", "calendar_events", CA1_WINDOW, CA1_REASON),
    expected("CA1", "calendar_event_attendees", CA1_WINDOW, CA1_REASON),
    expected("CA1", "calendar_event_exdates", CA1_WINDOW, CA1_REASON),
    expected(
        "CA1",
        "calendar_event_notifications",
        CA1_WINDOW,
        CA1_REASON,
    ),
    expected("CA1", "calendar_event_overrides", CA1_WINDOW, CA1_REASON),
    expected("CA1", "calendar_event_rdates", CA1_WINDOW, CA1_REASON),
    expected(
        "CA1",
        "calendar_events",
        "SELECT COUNT(*) FROM calendar_events",
        "The boot count walks every event; CA1 replaces it with a maintained or cheaper read.",
    ),
    // CA7: adaptive Focus history.
    expected(
        "CA7",
        "pomodoro_segments",
        "FROM pomodoro_segments WHERE planned_start < ? AND status IN",
        "No index on planned_start, so the adaptive history sorts all segments inside the write \
         transaction; CA7 adds a partial index.",
    ),
    expected(
        "CA7",
        "distractions_block_events",
        "FROM distractions_block_events WHERE occurred_at < ?",
        "No index on occurred_at, so the adaptive history sorts all block events; CA7 adds a \
         partial index.",
    ),
    accepted(
        "pomodoro_device_activity",
        "FROM pomodoro_device_activity WHERE device_id <> ?1",
        "The table holds one row per device of the vault, so the scan is bounded by the device \
         count.",
    ),
    // Notes.
    expected("NO1", "notes_pages", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_page_aliases", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_blocks", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_comment_threads", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_comments", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_data_sources", NO1_FINGERPRINT, NO1_REASON),
    expected("NO1", "notes_databases", NO1_FINGERPRINT, NO1_REASON),
    expected(
        "NO1",
        "notes_data_source_properties",
        NO1_FINGERPRINT,
        NO1_REASON,
    ),
    expected(
        "NO1",
        "notes_data_source_rollup_cache",
        NO1_FINGERPRINT,
        NO1_REASON,
    ),
    expected(
        "NO1",
        "notes_search_index",
        "SELECT COUNT(*) FROM notes_search_index",
        "Search counts the whole index to decide whether it is stale; NO1 tracks dirty pages.",
    ),
    expected(
        "NO2",
        "notes_blocks",
        "WITH RECURSIVE subtree(id, path, depth)",
        "Every block save loads the whole page subtree before the edit session check; NO2 checks \
         the session first.",
    ),
    expected("NO9", "notes_pages", NO9_RELATIONS, NO9_REASON),
    expected(
        "NO9",
        "notes_data_source_properties",
        NO9_RELATIONS,
        NO9_REASON,
    ),
    expected(
        "NO11",
        "notes_page_history_snapshots",
        "WITH RECURSIVE page_ancestors(snapshot_id",
        "Retention walks every snapshot and its ancestors after each new snapshot; NO11 scopes \
         it to the page.",
    ),
    expected(
        "NO11",
        "notes_history_bundle_chunks",
        NO11_CHUNKS,
        NO11_REASON,
    ),
    expected(
        "NO11",
        "notes_project_history_bundle_references",
        NO11_CHUNKS,
        NO11_REASON,
    ),
    expected(
        "NO11",
        "notes_project_history_versions",
        NO11_CHUNKS,
        NO11_REASON,
    ),
    expected("NO11", "notes_history_bundles", NO11_BUNDLES, NO11_REASON),
    expected(
        "NO11",
        "notes_project_history_versions",
        NO11_BUNDLES,
        NO11_REASON,
    ),
    expected(
        "SH9",
        "notes_folders",
        "FROM notes_folders ORDER BY project_id, name COLLATE NOCASE",
        "The search tab session lists every Notes folder with every page; SH9 builds the place \
         index once.",
    ),
    // Projects.
    expected(
        "PR2",
        "project_tasks",
        "t.archived_at IS NULL), visible AS",
        "Each List page ranks the whole matched set, completed history included; PR2 seeks by \
         the sort key.",
    ),
    expected(
        "PR10",
        "project_tasks",
        "t.start_reminder_minutes AS minutes_before",
        "The reminders read is unbounded and unindexed; PR10 adds a partial index on pending \
         reminders.",
    ),
    expected(
        "PR15",
        "project_tasks",
        "EXISTS(SELECT 1 FROM project_tasks t WHERE t.status_id",
        PR15_REASON,
    ),
    expected(
        "PR15",
        "project_tasks",
        "t.archived_at IS NULL AND t.status_id = ?)",
        PR15_REASON,
    ),
    expected(
        UNOWNED,
        "project_task_dependencies",
        "FROM project_task_dependencies WHERE blocking_task_id IN",
        "The dependency read for loaded tasks joins two IN lists with OR, which no index \
         answers; no scale step owns it yet.",
    ),
    expected(
        UNOWNED,
        "projects",
        "SELECT p.id, pl.group_id AS group_id",
        WORKSPACE_REASON,
    ),
    expected(
        UNOWNED,
        "project_groups",
        "SELECT * FROM project_groups",
        WORKSPACE_REASON,
    ),
    expected(
        UNOWNED,
        "project_views",
        "SELECT * FROM project_views",
        WORKSPACE_REASON,
    ),
    // Chat.
    expected(
        "CH1",
        "chat_agent_policy_revisions",
        CH1_CHILDREN,
        CH1_REASON,
    ),
    expected(
        "CH1",
        "chat_communication_message_revisions",
        CH1_CHILDREN,
        CH1_REASON,
    ),
    expected(
        "CH3",
        "chat_conversation_items",
        "SELECT DISTINCT message.author_participant_id FROM chat_conversation_items",
        CH3_REASON,
    ),
    expected(
        "CH3",
        "chat_conversation_items",
        "SELECT EXISTS( SELECT 1 FROM chat_conversation_items item",
        CH3_REASON,
    ),
    expected(
        "CH3",
        "chat_conversation_items",
        "SELECT id, order_key FROM chat_conversation_items WHERE reply_thread_id = ?",
        CH3_REASON,
    ),
    expected(
        "CH3",
        "chat_conversation_items",
        "SELECT order_key, id FROM chat_conversation_items WHERE reply_thread_id = ?",
        CH3_REASON,
    ),
    expected(
        "CH3",
        "chat_conversation_items",
        "SELECT thread.last_activity_at, (SELECT count(*) FROM chat_conversation_items",
        CH3_REASON,
    ),
    expected(
        "CH4",
        "chat_conversation_items",
        "SELECT item.id, item.conversation_id, item.reply_thread_id, item.created_at",
        "Personal notices filter by an unindexed created_at; CH4 adds the index for the 7-day \
         bound.",
    ),
    expected(
        "CH5",
        "chat_communication_messages",
        CH5_CHANNELS,
        CH5_REASON,
    ),
    expected("CH5", "chat_reply_threads", CH5_CHANNELS, CH5_REASON),
    // Quick notes.
    expected(
        "MQ3a",
        "quick_notes",
        MQ3A_PAGE,
        "The cursor predicate is a nested OR, so pages walk the active index from the start; \
         MQ3a uses a row-value seek.",
    ),
    // Sync bookkeeping.
    expected(
        "SY2",
        "sync_register_versions",
        "SELECT writer_id, max(clock) FROM sync_register_versions",
        "The clock check walks every register version on each pass; SY2 indexes (clock, \
         writer_id).",
    ),
    expected(
        "SY3a",
        "sync_capture",
        "SELECT count(*) FROM sync_capture",
        SY3A_REASON,
    ),
    expected(
        "SY3a",
        "sync_displaced_versions",
        "SELECT count(*) FROM sync_displaced_versions",
        SY3A_REASON,
    ),
    expected(
        "SY3a",
        "sync_rows",
        "SELECT count(*) FROM sync_rows WHERE recovery",
        SY3A_REASON,
    ),
    expected(
        "SY3a",
        "sync_rows",
        "SELECT r.table_id, count(*) FROM sync_rows r",
        SY3A_REASON,
    ),
    accepted(
        "sync_scopes",
        "SELECT EXISTS (SELECT 1 FROM sync_scopes)",
        "An unfiltered EXISTS stops at the first row.",
    ),
];

/// The statements one named action ran.
struct Action {
    name: &'static str,
    statements: Vec<String>,
}

/// Runs actions with the trace on and keeps what each ran.
struct Recorder<'a> {
    pool: &'a SqlitePool,
    actions: Vec<Action>,
}

impl Recorder<'_> {
    async fn start(&self) -> SqlTrace {
        SqlTrace::start(self.pool).await
    }

    /// Stops `trace` and records its statements under `name`. `touches` names a table the
    /// action must read or write, so an action that silently skipped its query fails.
    async fn record(&mut self, trace: SqlTrace, name: &'static str, touches: &'static str) {
        let statements = trace.finish().await.statements;
        assert!(
            statements.iter().any(|sql| sql.contains(touches)),
            "{name} ran no statement on {touches}: {statements:#?}"
        );
        self.actions.push(Action { name, statements });
    }
}

fn done<T, E: Debug>(name: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

async fn text(pool: &SqlitePool, sql: &'static str, bind: &str) -> String {
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// The `next_cursor` of a serialized page, if it has one.
fn next_cursor(page: &impl serde::Serialize) -> Option<String> {
    let value = serde_json::to_value(page).expect("serialize page");
    ["next_cursor", "nextCursor"]
        .iter()
        .find_map(|key| value.get(key).and_then(|cursor| cursor.as_str()))
        .map(str::to_string)
}

struct Clock {
    now_ms: i64,
    today: String,
    week_end: String,
    window_start: String,
    window_end: String,
}

impl Clock {
    fn at(options: SeedOptions) -> Self {
        let noon = options
            .anchor
            .and_hms_opt(12, 0, 0)
            .expect("anchor noon")
            .and_utc();
        let date = |days: i64| {
            (options.anchor + chrono::Duration::days(days))
                .format("%Y-%m-%d")
                .to_string()
        };
        Self {
            now_ms: noon.timestamp_millis(),
            today: date(0),
            week_end: date(6),
            window_start: date(-CALENDAR_WINDOW_DAYS),
            window_end: date(CALENDAR_WINDOW_DAYS),
        }
    }

    fn rfc3339(&self) -> String {
        chrono::DateTime::from_timestamp_millis(self.now_ms)
            .expect("anchor instant")
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }
}

fn task_view_request(
    view: &str,
    page_size: i64,
    cursor: Option<&str>,
    clock: &Clock,
) -> ganbaru_projects::ProjectTaskViewRequest {
    serde_json::from_value(serde_json::json!({
        "projectId": names::LARGE_PROJECT_ID,
        "view": view,
        "pageSize": page_size,
        "cursor": cursor,
        "columnCursors": {},
        "showArchived": false,
        "visibleSectionIds": [],
        "search": "",
        "statusFilter": "all",
        "sectionFilter": "all",
        "priorityFilter": "all",
        "dueFilter": "all",
        "dueRangeStart": "",
        "dueRangeEnd": "",
        "today": clock.today,
        "weekEnd": clock.week_end,
        "scheduleFilter": "all",
        "dependencyFilter": "all",
        "tagFilter": "all",
        "customFieldFilters": [],
        "sortMode": "manual",
        "sortDirection": "asc",
        "candidateEventIds": [],
    }))
    .expect("task view request")
}

fn quick_notes_request(cursor: Option<&str>) -> ganbaru_quick_notes::QuickNotesListRequest {
    serde_json::from_value(serde_json::json!({
        "collection": "active",
        "query": null,
        "tagId": null,
        "cursor": cursor,
        "pageSize": SMALL_PAGE,
    }))
    .expect("quick notes request")
}

fn paragraph_update(content: &str) -> ganbaru_notes::NoteBlockUpdate {
    serde_json::from_value(serde_json::json!({
        "type": "paragraph",
        "paragraph": {
            "rich_text": [{
                "type": "text",
                "text": { "content": content, "link": null },
                "annotations": {
                    "bold": false, "italic": false, "strikethrough": false,
                    "underline": false, "code": false, "color": "default"
                },
                "plain_text": content,
                "href": null
            }],
            "color": "default"
        }
    }))
    .expect("paragraph update")
}

async fn calendar_actions(recorder: &mut Recorder<'_>, clock: &Clock) {
    let pool = recorder.pool;
    let zone = text(
        pool,
        "SELECT timezone FROM calendar_events WHERE timezone <> ? ORDER BY id LIMIT 1",
        "",
    )
    .await;
    let request =
        |include_total_event_count| ganbaru_calendar::reads::native_window::NativeWindowRequest {
            window_start_date: clock.window_start.clone(),
            window_end_date: clock.window_end.clone(),
            render_zone: zone.clone(),
            include_total_event_count,
        };
    let trace = recorder.start().await;
    let result = ganbaru_calendar::reads::load_native_window(pool, request(true)).await;
    recorder
        .record(
            trace,
            "CA1 Calendar render window with total",
            "calendar_events",
        )
        .await;
    done("Calendar render window", result);

    let trace = recorder.start().await;
    let result = ganbaru_calendar::reads::load_native_focus_window(pool, request(false)).await;
    recorder
        .record(trace, "CA1 Calendar Focus window", "calendar_events")
        .await;
    done("Calendar Focus window", result);

    let trace = recorder.start().await;
    let result =
        ganbaru_calendar::reads::load_native_notification_window(pool, request(false)).await;
    recorder
        .record(trace, "CA1 Calendar notification window", "calendar_events")
        .await;
    done("Calendar notification window", result);

    let window = done(
        "Calendar Music window",
        ganbaru_calendar::recurrence::canonical::Window::new(
            &clock.window_start,
            &clock.window_end,
            &done("render zone", ganbaru_civil_time::zone(&zone)),
        ),
    );
    let trace = recorder.start().await;
    let mut connection = done("acquire", pool.acquire().await);
    let result = ganbaru_calendar::reads::native_window::read(
        &mut connection,
        &window,
        ganbaru_calendar::reads::native_window::WindowPurpose::Music,
        false,
    )
    .await
    .map(|_| ());
    drop(connection);
    recorder
        .record(trace, "CA1 Calendar Music window", "calendar_events")
        .await;
    done("Calendar Music window", result);
}

async fn focus_actions(recorder: &mut Recorder<'_>, clock: &Clock) {
    let pool = recorder.pool;
    let trace = recorder.start().await;
    let result = ganbaru_pomodoro::focus_read_execution_snapshot(pool, clock.now_ms)
        .await
        .map(|_| ());
    recorder
        .record(trace, "Focus execution snapshot", "pomodoro_")
        .await;
    done("Focus execution snapshot", result);

    let trace = recorder.start().await;
    let mut connection = done("acquire", pool.acquire().await);
    let result = ganbaru_calendar::reads::focus_context::resolve_for_admission(
        &mut connection,
        clock.now_ms,
        names::SEEDED_DEVICE_ID,
    )
    .await
    .map(|_| ());
    drop(connection);
    recorder
        .record(trace, "Focus Calendar admission context", "calendar_events")
        .await;
    done("Focus admission context", result);

    let before = clock.rfc3339();
    let policy = ganbaru_pomodoro::adaptive::decision::POLICY_ID;
    let trace = recorder.start().await;
    let result = ganbaru_pomodoro::load_adaptive_history_from_pool(
        pool,
        &before,
        policy,
        ADAPTIVE_HISTORY_SEGMENTS,
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "CA7 adaptive Focus history", "pomodoro_segments")
        .await;
    done("adaptive history", result);

    let trace = recorder.start().await;
    let result = ganbaru_pomodoro::load_adaptive_replay_dataset_from_pool(
        pool,
        &before,
        policy,
        ADAPTIVE_REPLAY_OPPORTUNITIES,
        ADAPTIVE_HISTORY_SEGMENTS,
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "CA7 adaptive Focus replay dataset", "pomodoro_")
        .await;
    done("adaptive replay dataset", result);
}

async fn notes_actions(recorder: &mut Recorder<'_>) {
    let pool = recorder.pool;
    let page_id = names::large_page_id(0);

    let trace = recorder.start().await;
    let result =
        ganbaru_notes::search::search_window(pool, names::LARGE_PAGE_TITLE, None, false, None)
            .await
            .map(|_| ());
    recorder
        .record(trace, "NO1 Notes search", "notes_search")
        .await;
    done("Notes search", result);

    let trace = recorder.start().await;
    let result = ganbaru_notes::reads::open_page(pool, &page_id)
        .await
        .map(|_| ());
    recorder
        .record(trace, "NO9 Notes page open", "notes_blocks")
        .await;
    done("Notes page open", result);

    let block_id = text(
        pool,
        "SELECT id FROM notes_blocks
         WHERE page_id = ? AND type = 'paragraph' AND in_trash = 0
         ORDER BY order_key, id LIMIT 1",
        &page_id,
    )
    .await;
    let trace = recorder.start().await;
    let result = ganbaru_notes::writes::update_block_if_unchanged(
        pool,
        &block_id,
        paragraph_update("Edited by the plan guard"),
        None,
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "NO2 NO11 Notes block save", "notes_blocks")
        .await;
    done("Notes block save", result);

    let trace = recorder.start().await;
    let result = ganbaru_notes::workspace_shell::load_navigation_rows(pool)
        .await
        .map(|_| ());
    recorder
        .record(trace, "SH9 Notes navigation rows", "notes_pages")
        .await;
    done("Notes navigation rows", result);

    let trace = recorder.start().await;
    let result = crate::notes::load_workspace_shell_for_first_use_contract(pool)
        .await
        .map(|_| ());
    recorder
        .record(trace, "SH9 Notes workspace shell", "notes_pages")
        .await;
    done("Notes workspace shell", result);
}

async fn projects_actions(recorder: &mut Recorder<'_>, clock: &Clock) {
    let pool = recorder.pool;
    let project = names::LARGE_PROJECT_ID;

    let trace = recorder.start().await;
    let result = ganbaru_projects::workspace::load_workspace(pool, Some(project))
        .await
        .map(|_| ());
    recorder
        .record(trace, "Projects workspace open", "projects")
        .await;
    done("Projects workspace", result);

    let trace = recorder.start().await;
    let first = ganbaru_projects::workspace::load_task_view(
        pool,
        task_view_request("list", SMALL_PAGE, None, clock),
    )
    .await;
    recorder
        .record(trace, "PR2 PR4 task List first page", "project_tasks")
        .await;
    let first = done("task List first page", first);
    let cursor = next_cursor(&first).expect("the large project has a second List page");

    let trace = recorder.start().await;
    let result = ganbaru_projects::workspace::load_task_view(
        pool,
        task_view_request("list", SMALL_PAGE, Some(&cursor), clock),
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "PR2 task List next page", "project_tasks")
        .await;
    done("task List next page", result);

    for (view, name) in [
        ("kanban", "PR15 task Kanban"),
        ("dashboard", "PR4 task dashboard"),
    ] {
        let trace = recorder.start().await;
        let result = ganbaru_projects::workspace::load_task_view(
            pool,
            task_view_request(view, SMALL_PAGE, None, clock),
        )
        .await
        .map(|_| ());
        recorder.record(trace, name, "project_tasks").await;
        done(name, result);
    }

    let (task_id, status_id, section_id, section_order_key): (String, String, String, String) =
        done(
            "pick a task",
            sqlx::query_as(
                "SELECT id, status_id, section_id, section_order_key FROM project_tasks
                 WHERE project_id = ? AND parent_task_id IS NULL AND archived_at IS NULL
                   AND section_id IS NOT NULL
                 ORDER BY section_order_key, id LIMIT 1",
            )
            .bind(project)
            .fetch_one(pool)
            .await,
        );

    let trace = recorder.start().await;
    let result = ganbaru_projects::workspace::load_task_detail(pool, &task_id)
        .await
        .map(|_| ());
    recorder
        .record(trace, "PR9 task detail", "project_tasks")
        .await;
    done("task detail", result);

    let trace = recorder.start().await;
    let result = ganbaru_projects::task_reminders::list_upcoming_task_reminders(pool, &clock.today)
        .await
        .map(|_| ());
    recorder
        .record(trace, "PR10 task reminders", "project_tasks")
        .await;
    done("task reminders", result);

    let other_status: String = done(
        "pick another status",
        sqlx::query_scalar(
            "SELECT id FROM project_statuses
             WHERE project_id = ? AND id <> ? AND deleted_at IS NULL
             ORDER BY order_key, id LIMIT 1",
        )
        .bind(project)
        .bind(&status_id)
        .fetch_one(pool)
        .await,
    );
    let bulk = ganbaru_projects::task_bulk::TaskBulkRequest {
        operation_id: "plan-guard-bulk".to_string(),
        project_id: project.to_string(),
        tasks: vec![ganbaru_projects::task_bulk::TaskFieldExpectation {
            id: task_id.clone(),
            value: Some(status_id),
        }],
        change: ganbaru_projects::task_bulk::TaskBulkChange::Status {
            status_id: other_status,
        },
    };
    let trace = recorder.start().await;
    let result = ganbaru_projects::task_bulk::apply_task_bulk(pool, &bulk)
        .await
        .map(|_| ());
    recorder
        .record(trace, "PR16 bulk status change", "project_tasks")
        .await;
    done("bulk status change", result);

    let reorder = ganbaru_projects::reorder::ProjectReorderRequest {
        operation_id: "plan-guard-reorder".to_string(),
        project_id: project.to_string(),
        direction: 1,
        item: ganbaru_projects::reorder::ReorderItem::Task {
            id: task_id,
            axis: ganbaru_projects::reorder::TaskOrderAxis::Section,
            group_id: section_id,
            parent_task_id: None,
            expected_order_key: section_order_key,
        },
    };
    let trace = recorder.start().await;
    let result = ganbaru_projects::reorder::reorder_item(pool, &reorder)
        .await
        .map(|_| ());
    recorder
        .record(trace, "PR3 task reorder", "project_tasks")
        .await;
    done("task reorder", result);
}

async fn chat_actions(recorder: &mut Recorder<'_>) {
    let pool = recorder.pool;
    let channel = text(
        pool,
        "SELECT id FROM chat_channels WHERE name = ? ORDER BY id LIMIT 1",
        names::LARGE_CHANNEL_NAME,
    )
    .await;
    let reply_thread = text(
        pool,
        "SELECT r.id FROM chat_reply_threads r
         JOIN chat_channels c ON c.conversation_id = r.conversation_id
         WHERE c.id = ? ORDER BY r.last_activity_at DESC, r.id LIMIT 1",
        &channel,
    )
    .await;
    let thread = text(
        pool,
        "SELECT id FROM chat_threads WHERE id <> ? ORDER BY message_count DESC, id LIMIT 1",
        "",
    )
    .await;

    let trace = recorder.start().await;
    let result =
        crate::chat::channels::read_channels_for_plan_guard(pool, Some(names::LARGE_PROJECT_ID))
            .await
            .map(|_| ());
    recorder
        .record(trace, "CH5 channel list", "chat_channels")
        .await;
    done("channel list", result);

    let trace = recorder.start().await;
    let result = crate::chat::organization::read_channel_page_for_plan_guard(
        pool,
        done("channel id", ChatChannelId::new(channel)),
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "CH1 channel page", "chat_conversation_items")
        .await;
    done("channel page", result);

    let trace = recorder.start().await;
    let result = crate::chat::organization::read_reply_thread_page_for_plan_guard(
        pool,
        &done("reply thread id", ChatReplyThreadId::new(reply_thread)),
    )
    .await
    .map(|_| ());
    recorder
        .record(trace, "CH3 reply thread page", "chat_conversation_items")
        .await;
    done("reply thread page", result);

    let trace = recorder.start().await;
    let result = crate::chat::organization::notices::list_personal_notices_for_plan_guard(pool)
        .await
        .map(|_| ());
    recorder
        .record(trace, "CH4 personal notices", "chat_")
        .await;
    done("personal notices", result);

    let thread = done("thread id", ChatThreadId::new(thread));
    let limit = u32::try_from(SMALL_PAGE).expect("page size");
    let trace = recorder.start().await;
    let result = ganbaru_chat::repository::reads::read_timeline_page(pool, &thread, None, limit)
        .await
        .map(|_| ());
    recorder
        .record(trace, "CH6 agent timeline page", "chat_")
        .await;
    done("agent timeline page", result);

    let trace = recorder.start().await;
    let result = ganbaru_chat::repository::reads::read_timeline_since(pool, &thread, 0, limit)
        .await
        .map(|_| ());
    recorder
        .record(trace, "CH6 agent timeline delta", "chat_")
        .await;
    done("agent timeline delta", result);
}

async fn quick_notes_actions(recorder: &mut Recorder<'_>) {
    let pool = recorder.pool;
    let trace = recorder.start().await;
    let first = ganbaru_quick_notes::list_window_from_pool(pool, quick_notes_request(None)).await;
    recorder
        .record(trace, "MQ3a Quick notes first page", "quick_notes")
        .await;
    let first = done("Quick notes first page", first);
    let cursor = next_cursor(&first).expect("the tiny vault has a second Quick notes page");

    let trace = recorder.start().await;
    let result =
        ganbaru_quick_notes::list_window_from_pool(pool, quick_notes_request(Some(&cursor)))
            .await
            .map(|_| ());
    recorder
        .record(trace, "MQ3a Quick notes next page", "quick_notes")
        .await;
    done("Quick notes next page", result);
}

async fn sync_actions(recorder: &mut Recorder<'_>, clock: &Clock, engine: &ganbaru_sync::Engine) {
    let pool = recorder.pool;
    let mut connection = done("acquire", pool.acquire().await);
    let context = done(
        "space context",
        ganbaru_sync::local::initialized_space_context(&mut connection, SEEDED_VAULT_ID).await,
    )
    .expect("the seeded vault has a personal space");
    drop(connection);
    let now_ms = u64::try_from(clock.now_ms).expect("anchor after the epoch");

    let trace = recorder.start().await;
    let mut connection = done("acquire", pool.acquire().await);
    let result = engine.status(&mut connection, &context).await.map(|_| ());
    drop(connection);
    recorder
        .record(trace, "SY3a sync status", "sync_rows")
        .await;
    done("sync status", result);

    let trace = recorder.start().await;
    let mut connection = done("acquire", pool.acquire().await);
    let result = engine
        .far_ahead_writers(&mut connection, &context, now_ms)
        .await
        .map(|_| ());
    drop(connection);
    recorder
        .record(trace, "SY2 sync clock check", "sync_register_versions")
        .await;
    done("sync clock check", result);

    let trace = recorder.start().await;
    let mut connection = done("acquire", pool.acquire().await);
    let result = engine
        .authorization(&mut connection, &context)
        .await
        .map(|_| ());
    drop(connection);
    recorder
        .record(trace, "SY4 sync authorization selection", "sync_spaces")
        .await;
    done("sync authorization selection", result);
}

/// Explains every distinct statement the actions ran and returns the scans of growing tables,
/// with the actions that ran each statement.
async fn observe(
    pool: &SqlitePool,
    actions: &[Action],
) -> (Vec<ObservedScan>, BTreeMap<String, Vec<&'static str>>) {
    let views = done("view definitions", plan_guard::view_definitions(pool).await);
    let mut statements: BTreeMap<String, (String, Vec<&'static str>)> = BTreeMap::new();
    for action in actions {
        for sql in &action.statements {
            let entry = statements
                .entry(plan_guard::normalize_sql(sql))
                .or_insert_with(|| (sql.clone(), Vec::new()));
            if !entry.1.contains(&action.name) {
                entry.1.push(action.name);
            }
        }
    }
    let mut observed = Vec::new();
    let mut actions_by_statement = BTreeMap::new();
    for (normalized, (sql, names)) in statements {
        let first_word = normalized
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if matches!(first_word.as_str(), "CREATE" | "DROP" | "ALTER") {
            continue;
        }
        let plan = done("explain", plan_guard::explain(pool, &sql).await);
        for scan in plan_guard::growing_scans(&sql, &views, &plan, GROWING_TABLES) {
            observed.push(ObservedScan {
                sql: normalized.clone(),
                table: scan.table,
                detail: scan.detail,
            });
        }
        actions_by_statement.insert(normalized, names);
    }
    (observed, actions_by_statement)
}

#[test]
fn hot_queries_scan_growing_tables_only_where_registered() {
    block_on(async {
        let options = SeedOptions::standalone(SeedProfile::Tiny);
        let seeded = done("seed the tiny vault", seeded_database(options).await);
        let registry = crate::db::vault_pools();
        let pool = done(
            "open the seeded vault",
            registry.connect_path(&seeded.path).await,
        );
        let clock = Clock::at(options);
        let mut recorder = Recorder {
            pool: &pool,
            actions: Vec::new(),
        };

        let trace = recorder.start().await;
        let result = crate::db::convert_sync_keys(&pool, &seeded.path).await;
        recorder
            .record(trace, "RT2 sync key conversion at open", "project")
            .await;
        done("sync key conversion", result);

        let engine = ganbaru_sync::Engine::vault();
        let mut connection = done("acquire", pool.acquire().await);
        let now_ms = u64::try_from(clock.now_ms).expect("anchor after the epoch");
        done(
            "initialize the sync space",
            engine
                .init_space(&mut connection, SEEDED_VAULT_ID, now_ms)
                .await,
        );
        drop(connection);

        calendar_actions(&mut recorder, &clock).await;
        focus_actions(&mut recorder, &clock).await;
        notes_actions(&mut recorder).await;
        projects_actions(&mut recorder, &clock).await;
        chat_actions(&mut recorder).await;
        quick_notes_actions(&mut recorder).await;
        sync_actions(&mut recorder, &clock, &engine).await;

        let statistics_removed = done(
            "clear statistics",
            plan_guard::clear_statistics(&pool).await,
        );
        let (observed, actions_by_statement) = observe(&pool, &recorder.actions).await;
        done(
            "close the seeded vault",
            registry.close_path(&seeded.path).await,
        );

        let expected_failures = expected_failure_scans(&observed);
        println!(
            "scoreboard row 1: {} hot query scans of growing tables are expected failures \
             ({} registry entries; {} statements over {} actions; plans read without the {} \
             sqlite_stat1 rows PRAGMA optimize left at open)",
            expected_failures.len(),
            HOT_QUERY_SCANS
                .iter()
                .filter(|entry| entry.is_expected_failure())
                .count(),
            actions_by_statement.len(),
            recorder.actions.len(),
            statistics_removed
        );
        for (step, table) in &expected_failures {
            println!("  {step}: {table}");
        }
        if let Err(failures) = plan_guard::check_registry(&observed, HOT_QUERY_SCANS) {
            let suggestions = suggested_entries(&observed, &actions_by_statement);
            panic!(
                "{}\n\nSuggested entries for unregistered scans:\n{}",
                failures.join("\n\n"),
                suggestions.join("\n")
            );
        }
    });
}

/// The step and table of each observed scan that an expected failure entry covers, one per
/// statement and table.
fn expected_failure_scans(observed: &[ObservedScan]) -> Vec<(&'static str, &'static str)> {
    let mut covered = BTreeMap::new();
    for scan in observed {
        let step = HOT_QUERY_SCANS
            .iter()
            .find_map(|entry| match entry.verdict {
                ScanVerdict::ExpectedFailure { step, .. }
                    if entry.table == scan.table
                        && scan
                            .sql
                            .contains(&plan_guard::normalize_sql(entry.fragment)) =>
                {
                    Some(step)
                }
                _ => None,
            });
        if let Some(step) = step {
            covered.insert((scan.sql.as_str(), scan.table), step);
        }
    }
    let mut scans: Vec<_> = covered
        .into_iter()
        .map(|((_, table), step)| (step, table))
        .collect();
    scans.sort_unstable();
    scans
}

/// Registry entries for the scans no entry matches, each with the shortest run of words that
/// names its statement among the statements scanning the same table, and the actions that ran
/// it in place of a step until someone assigns one.
fn suggested_entries(
    observed: &[ObservedScan],
    actions_by_statement: &BTreeMap<String, Vec<&'static str>>,
) -> Vec<String> {
    let mut suggestions = BTreeSet::new();
    for scan in observed {
        let registered = HOT_QUERY_SCANS.iter().any(|entry| {
            entry.table == scan.table
                && scan
                    .sql
                    .contains(&plan_guard::normalize_sql(entry.fragment))
        });
        if registered {
            continue;
        }
        let others: Vec<&str> = observed
            .iter()
            .filter(|other| other.table == scan.table && other.sql != scan.sql)
            .map(|other| other.sql.as_str())
            .collect();
        let actions = actions_by_statement
            .get(&scan.sql)
            .map(|names| names.join(", "))
            .unwrap_or_default();
        suggestions.insert(format!(
            "    expected(\"?\", {:?}, {:?}, \"{}; {}\"),",
            scan.table,
            distinguishing_words(&scan.sql, &others),
            actions,
            scan.detail
        ));
    }
    suggestions.into_iter().collect()
}

/// The shortest run of whole words of `sql` that none of `others` contains, or all of `sql`
/// when every run appears elsewhere.
fn distinguishing_words(sql: &str, others: &[&str]) -> String {
    let words: Vec<&str> = sql.split(' ').collect();
    for length in 2..=words.len() {
        for start in 0..=words.len() - length {
            let candidate = words[start..start + length].join(" ");
            if !others.iter().any(|other| other.contains(&candidate)) {
                return candidate;
            }
        }
    }
    sql.to_string()
}

#[test]
fn distinguishing_words_finds_the_shortest_unique_run() {
    let others = [
        "SELECT id FROM tasks WHERE title = ?",
        "SELECT id FROM pages",
    ];
    assert_eq!(
        distinguishing_words("SELECT id FROM tasks WHERE status = ?", &others),
        "WHERE status"
    );
    assert_eq!(
        distinguishing_words(
            "SELECT id FROM tasks",
            &["SELECT id FROM tasks ORDER BY id"]
        ),
        "SELECT id FROM tasks"
    );
    assert_eq!(distinguishing_words("SELECT 1", &[]), "SELECT 1");
}

#[test]
fn hot_query_entries_name_a_growing_table_a_step_and_a_sentence() {
    let mut seen = BTreeSet::new();
    for entry in HOT_QUERY_SCANS {
        assert!(
            GROWING_TABLES.contains(&entry.table),
            "{}: not a growing table, so no scan can match it",
            entry.table
        );
        assert!(
            seen.insert((entry.table, entry.fragment)),
            "{} is registered twice for {:?}",
            entry.table,
            entry.fragment
        );
        let reason = match entry.verdict {
            ScanVerdict::ExpectedFailure { step, reason } => {
                let mut letters = step.chars();
                assert!(
                    step == UNOWNED
                        || (letters
                            .next()
                            .is_some_and(|first| first.is_ascii_uppercase())
                            && letters
                                .next()
                                .is_some_and(|second| second.is_ascii_uppercase())
                            && step.chars().any(|c| c.is_ascii_digit())),
                    "{}: {step:?} is neither a scale step ID nor {UNOWNED:?}",
                    entry.table
                );
                reason
            }
            ScanVerdict::Accepted { reason } => reason,
        };
        assert!(
            reason.starts_with(|first: char| first.is_ascii_uppercase()) && reason.ends_with('.'),
            "{}: the reason must be a sentence: {reason:?}",
            entry.table
        );
    }
}
