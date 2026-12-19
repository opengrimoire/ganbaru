//! Shared pieces of the scale guard actions: the seeded clock, request builders shaped like the
//! frontend's requests, and small lookups. The scale guards build their backend calls from
//! these, so a request shape changes in one place.

use crate::benchmark::seeded_vault::{SeedOptions, names};
use ganbaru_chat_contracts::models::{ChatChannelId, ChatReplyThreadId, ChatThreadId};
use sqlx::SqlitePool;
use std::fmt::Debug;

/// Days on each side of the anchor that [`Clock::window_start`] to [`Clock::window_end`] cover.
const CALENDAR_WINDOW_DAYS: i64 = 7;

/// Unwraps `result` or fails the test with the action name and the error.
pub(super) fn done<T, E: Debug>(name: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

/// The one text value `sql` selects with `bind`.
pub(super) async fn text(pool: &SqlitePool, sql: &'static str, bind: &str) -> String {
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// The `next_cursor` of a serialized page, if it has one.
pub(super) fn next_cursor(page: &impl serde::Serialize) -> Option<String> {
    let value = serde_json::to_value(page).expect("serialize page");
    ["next_cursor", "nextCursor"]
        .iter()
        .find_map(|key| value.get(key).and_then(|cursor| cursor.as_str()))
        .map(str::to_string)
}

/// Dates and the instant the actions treat as now: noon UTC on the seed anchor.
pub(super) struct Clock {
    pub(super) anchor: chrono::NaiveDate,
    pub(super) now_ms: i64,
    pub(super) today: String,
    pub(super) week_end: String,
    pub(super) window_start: String,
    pub(super) window_end: String,
}

impl Clock {
    pub(super) fn at(options: SeedOptions) -> Self {
        let noon = options
            .anchor
            .and_hms_opt(12, 0, 0)
            .expect("anchor noon")
            .and_utc();
        let date = |days: i64| iso_date(options.anchor + chrono::Duration::days(days));
        Self {
            anchor: options.anchor,
            now_ms: noon.timestamp_millis(),
            today: date(0),
            week_end: date(6),
            window_start: date(-CALENDAR_WINDOW_DAYS),
            window_end: date(CALENDAR_WINDOW_DAYS),
        }
    }

    pub(super) fn now_utc(&self) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::from_timestamp_millis(self.now_ms).expect("anchor instant")
    }

    /// The date `days` after the anchor.
    pub(super) fn date(&self, days: i64) -> String {
        iso_date(self.anchor + chrono::Duration::days(days))
    }

    /// The date `months` after the anchor, or the last day of a shorter month.
    pub(super) fn date_in_months(&self, months: u32) -> String {
        iso_date(self.anchor + chrono::Months::new(months))
    }

    pub(super) fn rfc3339(&self) -> String {
        self.now_utc()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }
}

fn iso_date(day: chrono::NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

/// The dates the Calendar reads to show the week of `day`: Monday to Sunday with one day on each
/// side (`computeViewWindow` in `lib/calendar/utils.ts`).
pub(super) fn week_view(day: chrono::NaiveDate) -> (String, String) {
    let monday = day.week(chrono::Weekday::Mon).first_day();
    (
        iso_date(monday - chrono::Duration::days(1)),
        iso_date(monday + chrono::Duration::days(7)),
    )
}

/// The parts of a task view request that differ between actions.
pub(super) struct TaskViewQuery<'a> {
    pub(super) project_id: &'a str,
    pub(super) view: &'a str,
    pub(super) page_size: i64,
    pub(super) cursor: Option<&'a str>,
    pub(super) visible_section_ids: &'a [String],
}

/// A task view request with no filter set and the manual order.
pub(super) fn task_view_request(
    query: &TaskViewQuery<'_>,
    clock: &Clock,
) -> ganbaru_projects::ProjectTaskViewRequest {
    serde_json::from_value(serde_json::json!({
        "projectId": query.project_id,
        "view": query.view,
        "pageSize": query.page_size,
        "cursor": query.cursor,
        "columnCursors": {},
        "showArchived": false,
        "visibleSectionIds": query.visible_section_ids,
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

/// A page of the active Quick notes with no search text or tag.
pub(super) fn quick_notes_request(
    cursor: Option<&str>,
    page_size: i64,
) -> ganbaru_quick_notes::QuickNotesListRequest {
    serde_json::from_value(serde_json::json!({
        "collection": "active",
        "query": null,
        "tagId": null,
        "cursor": cursor,
        "pageSize": page_size,
    }))
    .expect("quick notes request")
}

/// A plain paragraph block update holding `content`.
pub(super) fn paragraph_update(content: &str) -> ganbaru_notes::NoteBlockUpdate {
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

/// The zone the Calendar actions render in: the zone of the first zoned event.
pub(super) async fn calendar_zone(pool: &SqlitePool) -> String {
    text(
        pool,
        "SELECT timezone FROM calendar_events WHERE timezone <> ? ORDER BY id LIMIT 1",
        "",
    )
    .await
}

/// A native Calendar window request over the dates `start` to `end` in `zone`.
pub(super) fn calendar_window_request(
    start: &str,
    end: &str,
    zone: &str,
    include_total_event_count: bool,
) -> ganbaru_calendar::reads::native_window::NativeWindowRequest {
    ganbaru_calendar::reads::native_window::NativeWindowRequest {
        window_start_date: start.to_string(),
        window_end_date: end.to_string(),
        render_zone: zone.to_string(),
        include_total_event_count,
    }
}

/// The seeded large channel, its most recently active reply thread, and the agent thread with
/// the most messages.
pub(super) struct ChatTargets {
    pub(super) channel: ChatChannelId,
    pub(super) reply_thread: ChatReplyThreadId,
    pub(super) thread: ChatThreadId,
}

/// Finds the [`ChatTargets`] of a seeded vault.
pub(super) async fn chat_targets(pool: &SqlitePool) -> ChatTargets {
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
    ChatTargets {
        channel: done("channel id", ChatChannelId::new(channel)),
        reply_thread: done("reply thread id", ChatReplyThreadId::new(reply_thread)),
        thread: done("thread id", ChatThreadId::new(thread)),
    }
}
