//! Bounded block event reads and their counts per bucket, source, weekday, and hour.

use std::collections::HashMap;

use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, Timelike};
use jiff::tz::TimeZone;
use sqlx::SqliteConnection;

use super::classification::{Classifier, canonical_key};
use super::{
    BlockCounts, BlockStatistics, BlockedSource, DAYS_PER_WEEK, HOURS_PER_DAY, MAX_BLOCK_SOURCES,
    Period, Placement, SourceType, StatisticsRequest, StatisticsScope, date_chunks, date_key,
    weekday_index,
};

/// Days a stored instant's own date can differ from its local date. Offsets reach from UTC-12 to
/// UTC+14, both in the stored text and in the local zone.
const INSTANT_DATE_MARGIN_DAYS: u64 = 2;

const BLOCKED: &str = "blocked";
const LIMIT_EXHAUSTED: &str = "limit_exhausted";
const TEMPORARY_ALLOWED: &str = "temporary_allowed";

/// The counted events of one span of instants, the newest first. The optional filters stay inside
/// `OR` so that the order of the instant index answers the read.
pub(super) const BLOCK_EVENTS_SQL: &str =
    "SELECT occurred_at, source_type, source_key, display_name, decision, category_id
     FROM distractions_block_events
     WHERE occurred_at >= ?1 AND occurred_at < ?2
           AND decision IN ('blocked', 'limit_exhausted', 'temporary_allowed')
           AND (?3 IS NULL OR decision = ?3)
           AND (?4 IS NULL OR source_type = ?4)
     ORDER BY occurred_at DESC
     LIMIT ?5";

#[derive(sqlx::FromRow)]
struct BlockEvent {
    occurred_at: String,
    source_type: String,
    source_key: String,
    display_name: Option<String>,
    decision: String,
    category_id: Option<String>,
}

fn local_time(occurred_at: &str, zone: &TimeZone) -> Option<NaiveDateTime> {
    let instant = DateTime::parse_from_rfc3339(occurred_at).ok()?;
    ganbaru_civil_time::instant_to_local(instant.timestamp_millis(), zone).ok()
}

struct BlockAggregate {
    buckets: Vec<BlockCounts>,
    previous_total: u64,
    sources: HashMap<(SourceType, String), (u64, Option<String>)>,
    hours: Vec<u64>,
}

impl BlockAggregate {
    fn new(period: &Period) -> Self {
        Self {
            buckets: vec![BlockCounts::default(); period.bucket_count],
            previous_total: 0,
            sources: HashMap::new(),
            hours: vec![0; DAYS_PER_WEEK * HOURS_PER_DAY],
        }
    }

    /// Counts `event`. Events arrive with the newest first, so the first name of a source stays.
    fn add(
        &mut self,
        period: &Period,
        source_type: SourceType,
        local: NaiveDateTime,
        event: BlockEvent,
    ) {
        let allowed = event.decision == TEMPORARY_ALLOWED;
        let day = match period.locate(local.date()) {
            None => return,
            Some(Placement::Previous) => {
                self.previous_total += u64::from(!allowed);
                return;
            }
            Some(Placement::Range { day }) => day,
        };
        let counts = &mut self.buckets[period.bucket_of(day)];
        match event.decision.as_str() {
            BLOCKED => counts.blocked += 1,
            LIMIT_EXHAUSTED => counts.limit_reached += 1,
            TEMPORARY_ALLOWED => counts.allowed += 1,
            _ => return,
        }
        if allowed {
            return;
        }
        self.hours[weekday_index(local.date()) * HOURS_PER_DAY + local.hour() as usize] += 1;
        let key = canonical_key(source_type, &event.source_key);
        let (count, display_name) = self.sources.entry((source_type, key)).or_default();
        *count += 1;
        if display_name.is_none() {
            *display_name = event.display_name;
        }
    }

    fn finish(self, period: &Period, truncated: bool) -> BlockStatistics {
        let mut sources: Vec<_> = self
            .sources
            .into_iter()
            .map(
                |((source_type, source_key), (count, display_name))| BlockedSource {
                    source_type,
                    source_key,
                    display_name,
                    count,
                },
            )
            .collect();
        sources.sort_unstable_by(|left, right| {
            right
                .count
                .cmp(&left.count)
                .then_with(|| left.source_key.cmp(&right.source_key))
                .then_with(|| left.source_type.cmp(&right.source_type))
        });
        sources.truncate(MAX_BLOCK_SOURCES);
        BlockStatistics {
            buckets: self.buckets,
            previous_total: period.previous_start.map(|_| self.previous_total),
            sources,
            hours: self.hours,
            truncated,
        }
    }
}

/// The spans of stored dates whose events can fall on a local date of `period`, newest first.
fn instant_chunks(period: &Period) -> Result<Vec<(NaiveDate, NaiveDate)>, String> {
    let margin = Days::new(INSTANT_DATE_MARGIN_DAYS);
    let first = period.first_day().checked_sub_days(margin);
    let last = period.today.checked_add_days(margin);
    first
        .zip(last)
        .map(|(first, last)| date_chunks(first, last))
        .ok_or_else(|| "block history is outside the supported dates".into())
}

/// Counts the block events of the scope, at most `max_events` of them. An event with an unreadable
/// time is skipped.
pub(super) async fn read(
    connection: &mut SqliteConnection,
    classifier: &mut Classifier<'_>,
    request: &StatisticsRequest<'_>,
    period: &Period,
    max_events: i64,
) -> Result<BlockStatistics, String> {
    let decision = (request.scope == StatisticsScope::Limits).then_some(LIMIT_EXHAUSTED);
    let place = request.scope.source_type().map(SourceType::as_block_event);
    let mut aggregate = BlockAggregate::new(period);
    let mut remaining = max_events;
    for (first, last) in instant_chunks(period)? {
        let end = last
            .succ_opt()
            .ok_or("block history is outside the supported dates")?;
        let events: Vec<BlockEvent> = sqlx::query_as(BLOCK_EVENTS_SQL)
            .bind(date_key(first))
            .bind(date_key(end))
            .bind(decision)
            .bind(place)
            .bind(remaining + 1)
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| format!("read block statistics: {error}"))?;
        for event in events {
            remaining -= 1;
            if remaining < 0 {
                return Ok(aggregate.finish(period, true));
            }
            let Some(source_type) = SourceType::from_block_event(&event.source_type) else {
                continue;
            };
            let Some(local) = local_time(&event.occurred_at, request.zone) else {
                continue;
            };
            let in_scope = request.scope != StatisticsScope::Categories
                || event.category_id.is_some()
                || classifier.include(source_type, &event.source_key).is_some();
            if in_scope {
                aggregate.add(period, source_type, local, event);
            }
        }
    }
    Ok(aggregate.finish(period, false))
}
