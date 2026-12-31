//! Bounded usage reads and their totals per source, device, weekday, and limit.

use std::collections::HashMap;

use chrono::{Days, NaiveDate};
use sqlx::{AssertSqlSafe, SqliteConnection};

use super::classification::{Classifier, SourceRules};
use super::{
    DAYS_PER_WEEK, DeviceSeconds, LimitSeries, MAX_STATISTICS_SOURCES, Period, Placement,
    SECONDS_PER_MINUTE, SourceSeries, SourceType, StatisticsRequest, date_chunks, date_key,
    weekday_index,
};
use crate::limits::MAX_SOURCE_KEY_BYTES;
use crate::limits::store::CALENDAR_DATE_FILTER;
use crate::usage::USAGE_RETENTION_DAYS;

/// This device's samples of one span as one row per source and day, the newest day first. The
/// bound counts samples, and the last column tells how many of them a row sums.
pub(super) fn own_samples_sql() -> String {
    format!(
        "SELECT local_date, source_type, source_key, MAX(display_name), SUM(elapsed_seconds),
                COUNT(*)
         FROM (
             SELECT local_date, source_type, source_key, display_name, elapsed_seconds
             FROM distractions_usage_samples
             WHERE local_date >= ?1 AND local_date <= ?2 AND {CALENDAR_DATE_FILTER}
                   AND (?3 IS NULL OR source_type = ?3)
                   AND length(CAST(source_key AS BLOB)) <= ?4
             ORDER BY local_date DESC, source_type DESC, source_key DESC
             LIMIT ?5
         )
         GROUP BY local_date, source_type, source_key
         ORDER BY local_date DESC"
    )
}

/// The totals other devices flushed for one span, the newest day first.
pub(super) fn other_totals_sql() -> String {
    format!(
        "SELECT local_date, source_type, source_key, display_name, elapsed_seconds, device_id
         FROM distractions_usage_totals
         WHERE local_date >= ?1 AND local_date <= ?2 AND {CALENDAR_DATE_FILTER}
               AND (?3 IS NULL OR source_type = ?3)
               AND length(CAST(source_key AS BLOB)) <= ?4
               AND device_id <> ?6
         ORDER BY local_date DESC, device_id DESC
         LIMIT ?5"
    )
}

/// The earliest usage date of this device's samples.
pub(super) fn first_sample_sql() -> String {
    format!(
        "SELECT local_date FROM distractions_usage_samples
         WHERE local_date >= ?1 AND local_date <= ?2 AND {CALENDAR_DATE_FILTER}
               AND (?3 IS NULL OR source_type = ?3)
         ORDER BY local_date LIMIT 1"
    )
}

/// The earliest usage date of the totals of other devices.
pub(super) fn first_total_sql() -> String {
    format!(
        "SELECT local_date FROM distractions_usage_totals
         WHERE local_date >= ?1 AND local_date <= ?2 AND {CALENDAR_DATE_FILTER}
               AND (?3 IS NULL OR source_type = ?3)
               AND device_id <> ?4
         ORDER BY local_date LIMIT 1"
    )
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

/// The earliest retained date with usage of the source types of the scope, whether or not a rule
/// names the source.
pub(super) async fn tracked_since(
    connection: &mut SqliteConnection,
    request: &StatisticsRequest<'_>,
) -> Result<Option<NaiveDate>, String> {
    let earliest = request
        .today
        .checked_sub_days(Days::new(USAGE_RETENTION_DAYS))
        .ok_or("usage retention is outside the supported dates")?;
    let source_type = request.scope.source_type().map(SourceType::as_usage);
    let own: Option<String> = sqlx::query_scalar(AssertSqlSafe(first_sample_sql()))
        .bind(date_key(earliest))
        .bind(date_key(request.today))
        .bind(source_type)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| format!("find the first usage sample: {error}"))?;
    let others: Option<String> = sqlx::query_scalar(AssertSqlSafe(first_total_sql()))
        .bind(date_key(earliest))
        .bind(date_key(request.today))
        .bind(source_type)
        .bind(request.device_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| format!("find the first usage total: {error}"))?;
    Ok([own, others]
        .iter()
        .flatten()
        .filter_map(|date| parse_date(date))
        .min())
}

/// The earliest retained date with usage of the sources of the target. `usage` holds the first
/// date of the period, so this visits only older rows, at most `max_rows` of them, the oldest days
/// first. Reaching that bound marks `usage` as truncated.
pub(super) async fn target_tracked_since(
    connection: &mut SqliteConnection,
    classifier: &mut Classifier<'_>,
    request: &StatisticsRequest<'_>,
    period: &Period,
    usage: &mut UsageAggregate,
    max_rows: i64,
) -> Result<Option<NaiveDate>, String> {
    let earliest = request
        .today
        .checked_sub_days(Days::new(USAGE_RETENTION_DAYS))
        .ok_or("usage retention is outside the supported dates")?;
    let before_period = period
        .first_day()
        .pred_opt()
        .ok_or("usage retention is outside the supported dates")?;
    let mut remaining = max_rows;
    for span in date_chunks(earliest, before_period).into_iter().rev() {
        let mut first = None;
        let mut find = |source_type: &str, source_key: &str, local_date: &str| {
            let included = SourceType::from_usage(source_type)
                .and_then(|source_type| classifier.include(source_type, source_key))
                .is_some();
            if included {
                first = first.into_iter().chain(parse_date(local_date)).min();
            }
        };
        for (local_date, source_type, source_key, _, _, samples) in
            own_samples(connection, request, span, remaining + 1).await?
        {
            remaining -= samples;
            find(&source_type, &source_key, &local_date);
        }
        if remaining >= 0 {
            for (local_date, source_type, source_key, ..) in
                other_totals(connection, request, span, remaining + 1).await?
            {
                remaining -= 1;
                find(&source_type, &source_key, &local_date);
            }
        }
        if remaining < 0 {
            usage.truncated = true;
        }
        if first.is_some() {
            return Ok(first);
        }
        if remaining < 0 {
            break;
        }
    }
    Ok(usage.first_date)
}

/// One recorded source and day of one device.
struct UsageRow<'a> {
    local_date: &'a str,
    source_type: &'a str,
    source_key: &'a str,
    display_name: Option<String>,
    device_id: &'a str,
    seconds: i64,
}

/// Usage of one included source inside the range.
#[derive(Clone, Debug, Default)]
struct SourceUsage {
    display_name: Option<String>,
    /// Seconds per bucket, empty until the range holds usage of the source.
    seconds: Vec<i64>,
}

/// Usage of the included sources. Source positions are the ones of the [`Classifier`].
pub(super) struct UsageAggregate {
    sources: Vec<SourceUsage>,
    devices: HashMap<String, i64>,
    /// Seconds per day of the range of each limit, empty until the limit counts any.
    limit_days: Vec<Vec<i64>>,
    /// The earliest date with usage of an included source, in the range or the period before it.
    first_date: Option<NaiveDate>,
    pub previous_seconds: i64,
    pub weekday_seconds: [i64; DAYS_PER_WEEK],
    pub truncated: bool,
}

/// Adds `seconds` at `position` of a series that is allocated on first use.
fn add_at(series: &mut Vec<i64>, length: usize, position: usize, seconds: i64) {
    if series.is_empty() {
        series.resize(length, 0);
    }
    series[position] = series[position].saturating_add(seconds);
}

fn sum(series: &[i64]) -> i64 {
    series
        .iter()
        .fold(0, |total, seconds| total.saturating_add(*seconds))
}

impl UsageAggregate {
    fn new(limits: usize) -> Self {
        Self {
            sources: Vec::new(),
            devices: HashMap::new(),
            limit_days: vec![Vec::new(); limits],
            first_date: None,
            previous_seconds: 0,
            weekday_seconds: [0; DAYS_PER_WEEK],
            truncated: false,
        }
    }

    /// Counts `row`. Rows arrive with the newest first, so the first name of a source stays.
    fn add(&mut self, classifier: &mut Classifier<'_>, period: &Period, row: UsageRow<'_>) {
        let Some(source_type) = SourceType::from_usage(row.source_type) else {
            return;
        };
        let Some(date) = parse_date(row.local_date) else {
            return;
        };
        let Some(placement) = period.locate(date) else {
            return;
        };
        let Some(position) = classifier.include(source_type, row.source_key) else {
            return;
        };
        self.first_date = Some(self.first_date.map_or(date, |first| first.min(date)));
        let day = match placement {
            Placement::Previous => {
                self.previous_seconds = self.previous_seconds.saturating_add(row.seconds);
                return;
            }
            Placement::Range { day } => day,
        };
        if self.sources.len() <= position {
            self.sources.resize_with(position + 1, SourceUsage::default);
        }
        let source = &mut self.sources[position];
        add_at(
            &mut source.seconds,
            period.bucket_count,
            period.bucket_of(day),
            row.seconds,
        );
        if source.display_name.is_none() {
            source.display_name = row.display_name;
        }
        for &limit in &classifier.sources()[position].limits {
            add_at(
                &mut self.limit_days[limit],
                period.day_count(),
                day,
                row.seconds,
            );
        }
        let weekday = &mut self.weekday_seconds[weekday_index(date)];
        *weekday = weekday.saturating_add(row.seconds);
        match self.devices.get_mut(row.device_id) {
            Some(seconds) => *seconds = seconds.saturating_add(row.seconds),
            None => {
                self.devices.insert(row.device_id.to_owned(), row.seconds);
            }
        }
    }

    /// The usage of each device, the longest used first.
    pub fn device_seconds(
        &self,
        own_device_id: &str,
        labels: &HashMap<String, String>,
    ) -> Vec<DeviceSeconds> {
        let mut devices: Vec<_> = self
            .devices
            .iter()
            .map(|(device_id, &seconds)| DeviceSeconds {
                device_id: device_id.clone(),
                label: labels.get(device_id).cloned(),
                this_device: device_id == own_device_id,
                seconds,
            })
            .collect();
        devices.sort_unstable_by(|left, right| {
            right
                .seconds
                .cmp(&left.seconds)
                .then_with(|| left.device_id.cmp(&right.device_id))
        });
        devices
    }

    /// The usage each configured limit counts, in stored order.
    pub fn limit_series(&self, rules: &SourceRules, period: &Period) -> Vec<LimitSeries> {
        rules
            .limits()
            .iter()
            .zip(&self.limit_days)
            .map(|(limit, days)| {
                let mut seconds = vec![0; period.bucket_count];
                for (bucket, days) in seconds
                    .iter_mut()
                    .zip(days.chunks(period.days_per_bucket()))
                {
                    *bucket = sum(days);
                }
                LimitSeries {
                    id: limit.id.clone(),
                    name: limit.name.clone(),
                    enabled: limit.enabled,
                    minutes_per_day: limit.minutes_per_day,
                    minutes_per_week: limit.minutes_per_week,
                    seconds,
                    days_over_daily_limit: limit.minutes_per_day.map(|minutes| {
                        days.iter()
                            .filter(|&&used| used > minutes * SECONDS_PER_MINUTE)
                            .count()
                    }),
                }
            })
            .collect()
    }

    /// The sources used in the range, the longest used first and then in key order, and the
    /// seconds per bucket of the ones past [`MAX_STATISTICS_SOURCES`].
    pub fn into_source_series(
        self,
        classifier: &Classifier<'_>,
        period: &Period,
    ) -> (Vec<SourceSeries>, Vec<i64>) {
        let mut used: Vec<_> = self
            .sources
            .into_iter()
            .zip(classifier.sources())
            .map(|(usage, source)| (sum(&usage.seconds), usage, source))
            .filter(|(total, _, _)| *total > 0)
            .collect();
        used.sort_unstable_by(|(left_total, _, left), (right_total, _, right)| {
            right_total
                .cmp(left_total)
                .then_with(|| left.key.cmp(&right.key))
                .then_with(|| left.source_type.cmp(&right.source_type))
        });
        let mut other = vec![0_i64; period.bucket_count];
        for (_, usage, _) in used.iter().skip(MAX_STATISTICS_SOURCES) {
            for (total, seconds) in other.iter_mut().zip(&usage.seconds) {
                *total = total.saturating_add(*seconds);
            }
        }
        let sources = used
            .into_iter()
            .take(MAX_STATISTICS_SOURCES)
            .map(|(_, usage, source)| SourceSeries {
                source_type: source.source_type,
                source_key: source.key.clone(),
                display_name: usage.display_name,
                category: source.category.map(str::to_owned),
                seconds: usage.seconds,
            })
            .collect();
        (sources, other)
    }
}

/// Date, source type, source key, display name, seconds, and how many samples the row sums.
type SampleGroup = (String, String, String, Option<String>, i64, i64);
/// Date, source type, source key, display name, seconds, and device.
type DeviceTotal = (String, String, String, Option<String>, i64, String);

async fn own_samples(
    connection: &mut SqliteConnection,
    request: &StatisticsRequest<'_>,
    (first, last): (NaiveDate, NaiveDate),
    max_samples: i64,
) -> Result<Vec<SampleGroup>, String> {
    sqlx::query_as(AssertSqlSafe(own_samples_sql()))
        .bind(date_key(first))
        .bind(date_key(last))
        .bind(request.scope.source_type().map(SourceType::as_usage))
        .bind(MAX_SOURCE_KEY_BYTES as i64)
        .bind(max_samples)
        .fetch_all(connection)
        .await
        .map_err(|error| format!("read own usage statistics: {error}"))
}

async fn other_totals(
    connection: &mut SqliteConnection,
    request: &StatisticsRequest<'_>,
    (first, last): (NaiveDate, NaiveDate),
    max_totals: i64,
) -> Result<Vec<DeviceTotal>, String> {
    sqlx::query_as(AssertSqlSafe(other_totals_sql()))
        .bind(date_key(first))
        .bind(date_key(last))
        .bind(request.scope.source_type().map(SourceType::as_usage))
        .bind(MAX_SOURCE_KEY_BYTES as i64)
        .bind(max_totals)
        .bind(request.device_id)
        .fetch_all(connection)
        .await
        .map_err(|error| format!("read usage statistics of other devices: {error}"))
}

/// Aggregates this device's samples and then the totals of every other device, at most `max_rows`
/// rows together. The totals this device flushed are left out because its samples count that usage.
pub(super) async fn read(
    connection: &mut SqliteConnection,
    classifier: &mut Classifier<'_>,
    request: &StatisticsRequest<'_>,
    period: &Period,
    max_rows: i64,
) -> Result<UsageAggregate, String> {
    let chunks = date_chunks(period.first_day(), period.today);
    let mut aggregate = UsageAggregate::new(classifier.limit_count());
    let mut remaining = max_rows;
    for &span in &chunks {
        let rows = own_samples(connection, request, span, remaining + 1).await?;
        for (local_date, source_type, source_key, display_name, seconds, samples) in rows {
            remaining -= samples;
            aggregate.add(
                classifier,
                period,
                UsageRow {
                    local_date: &local_date,
                    source_type: &source_type,
                    source_key: &source_key,
                    display_name,
                    device_id: request.device_id,
                    seconds,
                },
            );
        }
        // The query asks for one sample past the bound, which proves that more are stored.
        if remaining < 0 {
            aggregate.truncated = true;
            return Ok(aggregate);
        }
    }
    for &span in &chunks {
        let rows = other_totals(connection, request, span, remaining + 1).await?;
        for (local_date, source_type, source_key, display_name, seconds, device_id) in rows {
            remaining -= 1;
            if remaining < 0 {
                aggregate.truncated = true;
                return Ok(aggregate);
            }
            aggregate.add(
                classifier,
                period,
                UsageRow {
                    local_date: &local_date,
                    source_type: &source_type,
                    source_key: &source_key,
                    display_name,
                    device_id: &device_id,
                    seconds,
                },
            );
        }
    }
    Ok(aggregate)
}
