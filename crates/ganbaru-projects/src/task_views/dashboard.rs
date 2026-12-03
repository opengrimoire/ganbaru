//! Dashboard aggregates over the tasks a view's filters and the dashboard's slices match: counts, breakdowns by
//! dimension, bounded task lists, the due calendar, and the history of created, completed, and focused work.

use super::super::models::{
    ProjectDashboardBreakdownRow, ProjectDashboardDailyFlow, ProjectDashboardDimension,
    ProjectDashboardDueDay, ProjectDashboardFocusDay, ProjectDashboardLeadTime,
    ProjectDashboardSlices, ProjectDashboardTaskAggregates, ProjectTaskSummaryRow,
    ProjectTaskViewRequest,
};
use super::{SUMMARY_SELECT, push_base_filters};

/// Most tasks each attention list names.
const LIST_LIMIT: i64 = 20;
/// Most tasks the due calendar names.
const DUE_TASK_LIMIT: i64 = 200;
/// Days before today the due calendar window starts, so any first day of the week fits.
const DUE_WINDOW_PAST_DAYS: i64 = 6;
/// Days after today the due calendar window ends, so five weeks from the start of the current week fit.
const DUE_WINDOW_FUTURE_DAYS: i64 = 34;
/// Days, today included, the completion time distribution covers.
const LEAD_TIME_DAYS: i64 = 365;
/// Most completed tasks the completion time distribution carries.
const LEAD_TIME_LIMIT: i64 = 300;
/// Days, today included, the focus trend covers.
const FOCUS_TREND_DAYS: i64 = 84;
/// Days an in-progress task's status can stay unchanged before it counts as stalled.
const STALL_DAYS: i64 = 14;

/// Every dimension, in the order the breakdowns carry them.
const DIMENSIONS: [ProjectDashboardDimension; 5] = [
    ProjectDashboardDimension::Status,
    ProjectDashboardDimension::Priority,
    ProjectDashboardDimension::Assignee,
    ProjectDashboardDimension::Tag,
    ProjectDashboardDimension::Type,
];

/// SQL that is true when matched task `m`, joined to its status `s`, is blocked: by its status category, a blocker
/// reason, or a dependency on another task.
const BLOCKED_SQL: &str = "(s.category = 'blocked'
    OR TRIM(COALESCE(m.blocker_reason, '')) <> ''
    OR EXISTS(SELECT 1 FROM project_task_dependencies d WHERE d.blocked_task_id = m.id))";

/// SQL for when matched task `m` last entered its status: its latest status change, else its creation.
const LAST_STATUS_CHANGE_SQL: &str = "COALESCE((SELECT MAX(e.occurred_at) FROM project_task_change_events e
    WHERE e.task_id = m.id AND e.event_type IN ('created', 'status_changed', 'reopened')), m.created_at)";

/// Counts over every open and completed task the dashboard matches.
#[derive(sqlx::FromRow)]
struct CountRow {
    total: i64,
    completed: i64,
    open_estimate_minutes: i64,
    blocked: i64,
    overdue: i64,
    due_this_week: i64,
    unscheduled_due: i64,
    missing_estimate: i64,
    unassigned: i64,
    stalled: i64,
}

/// Counts of one value of a dimension.
#[derive(sqlx::FromRow)]
struct BreakdownCounts {
    key: String,
    open: i64,
    completed: i64,
    overdue: i64,
    open_estimate_minutes: i64,
}

/// A bounded list of open tasks the dashboard names.
#[derive(Clone, Copy)]
enum TaskList {
    Overdue,
    Blocked,
    Stalled,
    Unscheduled,
    Due,
}

/// The SQLite date modifier that moves a UTC timestamp to the viewer's local time.
fn local_time_modifier(request: &ProjectTaskViewRequest) -> String {
    format!("{:+} minutes", request.utc_offset_minutes)
}

fn days_modifier(days: i64) -> String {
    format!("{days:+} days")
}

/// Opens a query with the `matched` set: the view's filters and every slice except the one of `ignored`.
fn push_matched_cte(
    query: &mut sqlx::QueryBuilder<sqlx::Sqlite>,
    request: &ProjectTaskViewRequest,
    ignored: Option<ProjectDashboardDimension>,
) {
    query.push(
        "WITH matched AS (
           SELECT t.* FROM project_tasks t
           JOIN project_statuses s ON s.id = t.status_id
           WHERE",
    );
    push_base_filters(query, request, true, None);
    push_slices(query, &request.dashboard_slices, ignored);
    query.push(")");
}

fn push_slices(
    query: &mut sqlx::QueryBuilder<sqlx::Sqlite>,
    slices: &ProjectDashboardSlices,
    ignored: Option<ProjectDashboardDimension>,
) {
    let applies = |dimension| ignored != Some(dimension);
    if let Some(status_id) = slices
        .status_id
        .as_deref()
        .filter(|_| applies(ProjectDashboardDimension::Status))
    {
        query.push(" AND t.status_id = ").push_bind(status_id);
    }
    if let Some(priority) = slices
        .priority
        .as_deref()
        .filter(|_| applies(ProjectDashboardDimension::Priority))
    {
        query.push(" AND t.priority = ").push_bind(priority);
    }
    if let Some(task_type) = slices
        .task_type
        .as_deref()
        .filter(|_| applies(ProjectDashboardDimension::Type))
    {
        query.push(" AND t.task_type = ").push_bind(task_type);
    }
    match slices
        .assignee
        .as_deref()
        .filter(|_| applies(ProjectDashboardDimension::Assignee))
    {
        Some("") => {
            query.push(
                " AND NOT EXISTS(SELECT 1 FROM project_task_assignees a WHERE a.task_id = t.id)",
            );
        }
        Some(person_id) => {
            query
                .push(" AND EXISTS(SELECT 1 FROM project_task_assignees a WHERE a.task_id = t.id AND a.person_id = ")
                .push_bind(person_id)
                .push(")");
        }
        None => {}
    }
    match slices
        .tag_id
        .as_deref()
        .filter(|_| applies(ProjectDashboardDimension::Tag))
    {
        Some("") => {
            query.push(
                " AND NOT EXISTS(SELECT 1 FROM project_task_tag_links tl WHERE tl.task_id = t.id)",
            );
        }
        Some(tag_id) => {
            query
                .push(" AND EXISTS(SELECT 1 FROM project_task_tag_links tl WHERE tl.task_id = t.id AND tl.tag_id = ")
                .push_bind(tag_id)
                .push(")");
        }
        None => {}
    }
}

/// Pushes SQL that is true when matched task `m`, open and joined to its status `s`, is in progress, not blocked,
/// and has kept its status for the stall threshold.
fn push_stalled(query: &mut sqlx::QueryBuilder<sqlx::Sqlite>, request: &ProjectTaskViewRequest) {
    query
        .push("(s.category = 'active' AND NOT ")
        .push(BLOCKED_SQL)
        .push(" AND date(")
        .push(LAST_STATUS_CHANGE_SQL)
        .push(", ")
        .push_bind(local_time_modifier(request))
        .push(") <= date(")
        .push_bind(&request.today)
        .push(", ")
        .push_bind(days_modifier(-STALL_DAYS))
        .push("))");
}

pub(super) async fn dashboard_aggregates(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<ProjectDashboardTaskAggregates, String> {
    let counts = dashboard_counts(pool, request).await?;
    let mut breakdowns = Vec::new();
    for dimension in DIMENSIONS {
        breakdowns.extend(dashboard_breakdown(pool, request, dimension).await?);
    }
    Ok(ProjectDashboardTaskAggregates {
        total: counts.total,
        completed: counts.completed,
        open_estimate_minutes: counts.open_estimate_minutes,
        blocked: counts.blocked,
        overdue: counts.overdue,
        due_this_week: counts.due_this_week,
        unscheduled_due: counts.unscheduled_due,
        missing_estimate: counts.missing_estimate,
        unassigned: counts.unassigned,
        stalled: counts.stalled,
        breakdowns,
        overdue_task_ids: dashboard_task_ids(pool, request, TaskList::Overdue).await?,
        blocked_task_ids: dashboard_task_ids(pool, request, TaskList::Blocked).await?,
        stalled_task_ids: dashboard_task_ids(pool, request, TaskList::Stalled).await?,
        unscheduled_task_ids: dashboard_task_ids(pool, request, TaskList::Unscheduled).await?,
        due_days: dashboard_due_days(pool, request).await?,
        due_task_ids: dashboard_task_ids(pool, request, TaskList::Due).await?,
        daily_flow: dashboard_daily_flow(pool, request).await?,
        lead_times: dashboard_lead_times(pool, request).await?,
        focus_days: dashboard_focus_days(pool, request).await?,
    })
}

async fn dashboard_counts(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<CountRow, String> {
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query.push(
        " SELECT
            COUNT(*) AS total,
            COALESCE(SUM(s.terminal <> 0), 0) AS completed,
            COALESCE(SUM(CASE WHEN s.terminal = 0 THEN COALESCE(m.estimate_minutes, 0) ELSE 0 END), 0) AS open_estimate_minutes,
            COALESCE(SUM(s.terminal = 0 AND ",
    );
    query.push(BLOCKED_SQL);
    query
        .push("), 0) AS blocked, COALESCE(SUM(s.terminal = 0 AND m.due_date < ")
        .push_bind(&request.today)
        .push("), 0) AS overdue, COALESCE(SUM(s.terminal = 0 AND m.due_date >= ")
        .push_bind(&request.today)
        .push(" AND m.due_date <= ")
        .push_bind(&request.week_end)
        .push(
            "), 0) AS due_this_week,
            COALESCE(SUM(s.terminal = 0 AND m.due_date IS NOT NULL AND NOT EXISTS(SELECT 1 FROM project_task_event_links el WHERE el.task_id = m.id AND el.link_kind = 'scheduled')), 0) AS unscheduled_due,
            COALESCE(SUM(s.terminal = 0 AND m.estimate_minutes IS NULL), 0) AS missing_estimate,
            COALESCE(SUM(s.terminal = 0 AND NOT EXISTS(SELECT 1 FROM project_task_assignees a WHERE a.task_id = m.id)), 0) AS unassigned,
            COALESCE(SUM(s.terminal = 0 AND ",
        );
    push_stalled(&mut query, request);
    query.push("), 0) AS stalled FROM matched m JOIN project_statuses s ON s.id = m.status_id");
    query
        .build_query_as::<CountRow>()
        .fetch_one(pool)
        .await
        .map_err(|e| format!("load project dashboard counts: {e}"))
}

/// Counts per value of one dimension over the tasks every other slice matches; a task with several assignees or tags
/// counts once under each.
async fn dashboard_breakdown(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
    dimension: ProjectDashboardDimension,
) -> Result<Vec<ProjectDashboardBreakdownRow>, String> {
    let (key, join) = match dimension {
        ProjectDashboardDimension::Status => ("m.status_id", ""),
        ProjectDashboardDimension::Priority => ("m.priority", ""),
        ProjectDashboardDimension::Type => ("m.task_type", ""),
        ProjectDashboardDimension::Assignee => (
            "COALESCE(a.person_id, '')",
            " LEFT JOIN project_task_assignees a ON a.task_id = m.id",
        ),
        ProjectDashboardDimension::Tag => (
            "COALESCE(tl.tag_id, '')",
            " LEFT JOIN project_task_tag_links tl ON tl.task_id = m.id",
        ),
    };
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, Some(dimension));
    query
        .push(" SELECT ")
        .push(key)
        .push(
            " AS key,
            COALESCE(SUM(s.terminal = 0), 0) AS open,
            COALESCE(SUM(s.terminal <> 0), 0) AS completed,
            COALESCE(SUM(s.terminal = 0 AND m.due_date < ",
        )
        .push_bind(&request.today)
        .push(
            "), 0) AS overdue,
            COALESCE(SUM(CASE WHEN s.terminal = 0 THEN COALESCE(m.estimate_minutes, 0) ELSE 0 END), 0) AS open_estimate_minutes
          FROM matched m JOIN project_statuses s ON s.id = m.status_id",
        )
        .push(join)
        .push(" GROUP BY 1 ORDER BY 1");
    let rows = query
        .build_query_as::<BreakdownCounts>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard breakdown: {e}"))?;
    Ok(rows
        .into_iter()
        .map(|row| ProjectDashboardBreakdownRow {
            dimension,
            key: row.key,
            open: row.open,
            completed: row.completed,
            overdue: row.overdue,
            open_estimate_minutes: row.open_estimate_minutes,
        })
        .collect())
}

fn push_due_window(query: &mut sqlx::QueryBuilder<sqlx::Sqlite>, request: &ProjectTaskViewRequest) {
    query
        .push("m.due_date >= date(")
        .push_bind(&request.today)
        .push(", ")
        .push_bind(days_modifier(-DUE_WINDOW_PAST_DAYS))
        .push(") AND m.due_date <= date(")
        .push_bind(&request.today)
        .push(", ")
        .push_bind(days_modifier(DUE_WINDOW_FUTURE_DAYS))
        .push(")");
}

async fn dashboard_task_ids(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
    list: TaskList,
) -> Result<Vec<String>, String> {
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query.push(
        " SELECT m.id FROM matched m JOIN project_statuses s ON s.id = m.status_id
          WHERE s.terminal = 0 AND ",
    );
    let limit = match list {
        TaskList::Overdue => {
            query
                .push("m.due_date < ")
                .push_bind(&request.today)
                .push(" ORDER BY m.due_date DESC, m.due_time IS NULL, m.due_time DESC, m.id");
            LIST_LIMIT
        }
        TaskList::Blocked => {
            query
                .push(BLOCKED_SQL)
                .push(" ORDER BY m.updated_at DESC, m.id");
            LIST_LIMIT
        }
        TaskList::Stalled => {
            push_stalled(&mut query, request);
            query
                .push(" ORDER BY ")
                .push(LAST_STATUS_CHANGE_SQL)
                .push(", m.id");
            LIST_LIMIT
        }
        TaskList::Unscheduled => {
            query.push(
                "m.due_date IS NOT NULL AND NOT EXISTS(SELECT 1 FROM project_task_event_links el
                       WHERE el.task_id = m.id AND el.link_kind = 'scheduled')
                     ORDER BY m.due_date, m.due_time IS NULL, m.due_time, m.id",
            );
            LIST_LIMIT
        }
        TaskList::Due => {
            push_due_window(&mut query, request);
            query.push(
                " ORDER BY m.due_date, m.due_time IS NULL, m.due_time, m.milestone DESC, m.id",
            );
            DUE_TASK_LIMIT
        }
    };
    query.push(" LIMIT ").push_bind(limit);
    query
        .build_query_scalar::<String>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard task list: {e}"))
}

async fn dashboard_due_days(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<Vec<ProjectDashboardDueDay>, String> {
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query.push(
        " SELECT m.due_date AS date, COUNT(*) AS open,
            COALESCE(SUM(m.milestone <> 0 OR m.task_type = 'milestone'), 0) AS milestones
          FROM matched m JOIN project_statuses s ON s.id = m.status_id
          WHERE s.terminal = 0 AND ",
    );
    push_due_window(&mut query, request);
    query.push(" GROUP BY m.due_date ORDER BY m.due_date");
    query
        .build_query_as::<ProjectDashboardDueDay>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard due days: {e}"))
}

async fn dashboard_daily_flow(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<Vec<ProjectDashboardDailyFlow>, String> {
    let local = local_time_modifier(request);
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query
        .push(" SELECT day AS date, SUM(created) AS created, SUM(completed) AS completed FROM (SELECT date(m.created_at, ")
        .push_bind(local.clone())
        .push(") AS day, 1 AS created, 0 AS completed FROM matched m UNION ALL SELECT date(m.completed_at, ")
        .push_bind(local)
        .push(
            "), 0, 1 FROM matched m JOIN project_statuses s ON s.id = m.status_id
             WHERE s.terminal <> 0 AND m.completed_at IS NOT NULL)
             WHERE day <= ",
        )
        .push_bind(&request.today)
        .push(" GROUP BY day ORDER BY day");
    query
        .build_query_as::<ProjectDashboardDailyFlow>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard flow: {e}"))
}

async fn dashboard_lead_times(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<Vec<ProjectDashboardLeadTime>, String> {
    let local = local_time_modifier(request);
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query
        .push(" SELECT m.id AS task_id, date(m.completed_at, ")
        .push_bind(local.clone())
        .push(
            ") AS completed_date,
            MAX(julianday(m.completed_at) - julianday(m.created_at), 0.0) AS days
          FROM matched m JOIN project_statuses s ON s.id = m.status_id
          WHERE s.terminal <> 0 AND m.completed_at IS NOT NULL AND date(m.completed_at, ",
        )
        .push_bind(local)
        .push(") > date(")
        .push_bind(&request.today)
        .push(", ")
        .push_bind(days_modifier(-LEAD_TIME_DAYS))
        .push(") ORDER BY m.completed_at DESC, m.id LIMIT ")
        .push_bind(LEAD_TIME_LIMIT);
    query
        .build_query_as::<ProjectDashboardLeadTime>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard completion times: {e}"))
}

/// Focus minutes per local date on Calendar events linked to the matched tasks, each finished focus interval counted
/// once whatever the number of its tasks, without its pauses.
async fn dashboard_focus_days(
    pool: &sqlx::SqlitePool,
    request: &ProjectTaskViewRequest,
) -> Result<Vec<ProjectDashboardFocusDay>, String> {
    let local = local_time_modifier(request);
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("");
    push_matched_cte(&mut query, request, None);
    query
        .push(
            " SELECT day AS date, CAST(ROUND(SUM(focused)) AS INTEGER) AS minutes FROM (
                SELECT date(seg.actual_start, ",
        )
        .push_bind(local.clone())
        .push(
            ") AS day,
                MAX((julianday(seg.actual_end) - julianday(seg.actual_start)) * 1440.0
                  - COALESCE((SELECT SUM((julianday(COALESCE(p.ended_at, seg.actual_end)) - julianday(p.started_at)) * 1440.0)
                              FROM pomodoro_pauses p WHERE p.segment_id = seg.id), 0.0), 0.0) AS focused
                FROM pomodoro_segments seg
                WHERE seg.phase = 'focus' AND seg.actual_end IS NOT NULL
                  AND seg.event_id IN (SELECT el.event_id FROM project_task_event_links el JOIN matched m ON m.id = el.task_id)
                  AND date(seg.actual_start, ",
        )
        .push_bind(local)
        .push(") > date(")
        .push_bind(&request.today)
        .push(", ")
        .push_bind(days_modifier(-FOCUS_TREND_DAYS))
        .push(")) GROUP BY day ORDER BY day");
    query
        .build_query_as::<ProjectDashboardFocusDay>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard focus time: {e}"))
}

/// The summaries of the tasks the dashboard names, in no particular order.
pub(super) async fn dashboard_task_summaries(
    pool: &sqlx::SqlitePool,
    project_id: &str,
    aggregates: &ProjectDashboardTaskAggregates,
) -> Result<Vec<ProjectTaskSummaryRow>, String> {
    let mut task_ids = std::collections::BTreeSet::new();
    for list in [
        &aggregates.overdue_task_ids,
        &aggregates.blocked_task_ids,
        &aggregates.stalled_task_ids,
        &aggregates.unscheduled_task_ids,
        &aggregates.due_task_ids,
    ] {
        task_ids.extend(list.iter().map(String::as_str));
    }
    task_ids.extend(
        aggregates
            .lead_times
            .iter()
            .map(|lead| lead.task_id.as_str()),
    );
    if task_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT ");
    query
        .push(SUMMARY_SELECT)
        .push(" FROM project_tasks t WHERE t.project_id = ")
        .push_bind(project_id)
        .push(" AND t.id IN (");
    let mut separated = query.separated(", ");
    for task_id in task_ids {
        separated.push_bind(task_id);
    }
    separated.push_unseparated(")");
    query
        .build_query_as::<ProjectTaskSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project dashboard tasks: {e}"))
}
