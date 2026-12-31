//! Usage and block history of a rolling range, grouped by the current rules.
//!
//! Stored rows never change here: every read classifies the recorded sources again, so an edited
//! or deleted limit or category only changes how history is grouped. Browsers record every
//! focused host, so a source that no limit, category, or block list names is never returned.

use chrono::{Datelike, Days, NaiveDate};
use ganbaru_sync::provenance::device_labels;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use crate::usage::USAGE_RETENTION_DAYS;

mod blocks;
mod classification;
mod usage_read;

pub use classification::SourceRules;

/// Most sources one response lists. The time of the rest is summed.
pub const MAX_STATISTICS_SOURCES: usize = 200;

/// Most sources the block history of one response lists.
pub const MAX_BLOCK_SOURCES: usize = 20;

/// Most usage rows one read visits, this device's own first and the newest days first.
pub const MAX_STATISTICS_USAGE_ROWS: i64 = 250_000;

/// Most block events one read visits, the newest first.
pub const MAX_STATISTICS_BLOCK_EVENTS: i64 = 100_000;

/// Days of rows one query loads, which bounds how much of a long range is in memory at once.
const READ_CHUNK_DAYS: u64 = 28;

const DAYS_PER_WEEK: usize = 7;
const HOURS_PER_DAY: usize = 24;
const SECONDS_PER_MINUTE: i64 = 60;

/// Which sources a response covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatisticsScope {
    /// Sources that a configured limit counts.
    Limits,
    /// Websites that a limit, a category, or the block list names.
    Websites,
    /// Phone apps that a limit, a category, or the block list names.
    MobileApps,
    /// Desktop apps that a limit, a category, or the block list names.
    DesktopApps,
}

impl StatisticsScope {
    /// The only source type of the scope, or `None` when it covers every type.
    fn source_type(self) -> Option<SourceType> {
        match self {
            Self::Limits => None,
            Self::Websites => Some(SourceType::Website),
            Self::MobileApps => Some(SourceType::MobileApp),
            Self::DesktopApps => Some(SourceType::DesktopApp),
        }
    }

    /// Whether the scope covers desktop apps, whose categories depend on the installed apps.
    pub fn includes_desktop_apps(self) -> bool {
        self.source_type()
            .is_none_or(|source_type| source_type == SourceType::DesktopApp)
    }
}

/// How far back a response reaches. Every range ends today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatisticsRange {
    Week,
    Month,
    Quarter,
    Year,
}

impl StatisticsRange {
    /// Days of one bucket, and how many buckets the range holds.
    fn buckets(self) -> (u64, u64) {
        match self {
            Self::Week => (1, 7),
            Self::Month => (1, 30),
            Self::Quarter => (7, 13),
            Self::Year => (7, 52),
        }
    }
}

/// The kind of a usage source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceType {
    Website,
    DesktopApp,
    MobileApp,
}

impl SourceType {
    /// The value that usage rows store.
    fn as_usage(self) -> &'static str {
        match self {
            Self::Website => "website",
            Self::DesktopApp => "desktop-app",
            Self::MobileApp => "mobile-app",
        }
    }

    /// The value that block events store.
    fn as_block_event(self) -> &'static str {
        match self {
            Self::Website => "browser",
            Self::DesktopApp => "desktop_app",
            Self::MobileApp => "mobile_app",
        }
    }

    fn find(matches: impl Fn(Self) -> bool) -> Option<Self> {
        [Self::Website, Self::DesktopApp, Self::MobileApp]
            .into_iter()
            .find(|source_type| matches(*source_type))
    }

    fn from_usage(value: &str) -> Option<Self> {
        Self::find(|source_type| source_type.as_usage() == value)
    }

    fn from_block_event(value: &str) -> Option<Self> {
        Self::find(|source_type| source_type.as_block_event() == value)
    }
}

/// What one read needs besides the rules.
#[derive(Clone, Debug)]
pub struct StatisticsRequest<'a> {
    pub scope: StatisticsScope,
    pub range: StatisticsRange,
    /// The host, package name, or desktop identity of one block list rule of the scope, which
    /// narrows the response to the sources that this rule matches.
    pub target: Option<&'a str>,
    /// The current date in `zone`.
    pub today: NaiveDate,
    /// The zone that block event instants are read in.
    pub zone: &'a TimeZone,
    /// This device, whose samples count instead of the totals it flushed.
    pub device_id: &'a str,
}

/// Usage and block history of one scope and range.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsStatistics {
    pub scope: StatisticsScope,
    pub range: StatisticsRange,
    /// Today.
    pub local_date: String,
    pub bucket_days: u64,
    /// The first local date of each bucket, oldest first.
    pub buckets: Vec<String>,
    /// The earliest retained date with any usage of the source types of the scope, or of the
    /// sources that the target rule matches.
    pub tracked_since_local_date: Option<String>,
    /// The longest used first, at most [`MAX_STATISTICS_SOURCES`].
    pub sources: Vec<SourceSeries>,
    /// Seconds per bucket of the included sources that `sources` leaves out.
    pub other_seconds: Vec<i64>,
    /// Seconds in the period before the range, or `None` when retention does not hold all of it.
    pub previous_seconds: Option<i64>,
    /// The longest used first.
    pub devices: Vec<DeviceSeconds>,
    /// Seconds per weekday, Monday first.
    pub weekday_seconds: [i64; DAYS_PER_WEEK],
    /// How many days of each weekday the range holds since tracking started.
    pub weekday_days: [u64; DAYS_PER_WEEK],
    /// Every configured limit in stored order, for the limits scope only.
    pub limits: Vec<LimitSeries>,
    pub blocks: BlockStatistics,
    /// Whether a read bound left usage out.
    pub truncated: bool,
}

/// Usage of one website or app.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSeries {
    pub source_type: SourceType,
    pub source_key: String,
    pub display_name: Option<String>,
    /// The first category that covers the source.
    pub category: Option<String>,
    /// Seconds per bucket.
    pub seconds: Vec<i64>,
}

/// Usage that one device recorded.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSeconds {
    pub device_id: String,
    pub label: Option<String>,
    pub this_device: bool,
    pub seconds: i64,
}

/// Usage that the current definition of one limit counts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitSeries {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub minutes_per_day: Option<i64>,
    pub minutes_per_week: Option<i64>,
    /// Seconds per bucket.
    pub seconds: Vec<i64>,
    /// Days of the range over the current daily time, or `None` without one.
    pub days_over_daily_limit: Option<usize>,
}

/// Block events of the scope.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockStatistics {
    pub buckets: Vec<BlockCounts>,
    /// Blocks in the period before the range, or `None` without such a period.
    pub previous_total: Option<u64>,
    /// The most blocked first, at most [`MAX_BLOCK_SOURCES`].
    pub sources: Vec<BlockedSource>,
    /// Blocks per weekday and local hour, Monday at midnight first.
    pub hours: Vec<u64>,
    /// Whether a read bound left events out.
    pub truncated: bool,
}

/// Block events by decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockCounts {
    pub blocked: u64,
    pub limit_reached: u64,
    pub allowed: u64,
}

/// How often one website or app was blocked, also by a limit.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedSource {
    pub source_type: SourceType,
    pub source_key: String,
    pub display_name: Option<String>,
    pub count: u64,
}

/// Where a date falls in a [`Period`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placement {
    /// The day of the range, counted from its first one.
    Range {
        day: usize,
    },
    Previous,
}

/// The dates of one range and of the equally long period before it.
#[derive(Clone, Debug)]
struct Period {
    today: NaiveDate,
    start: NaiveDate,
    /// The first day of the previous period, when retention holds all of it.
    previous_start: Option<NaiveDate>,
    bucket_days: u64,
    bucket_count: usize,
}

impl Period {
    fn new(range: StatisticsRange, today: NaiveDate) -> Result<Self, String> {
        let (bucket_days, bucket_count) = range.buckets();
        let days = bucket_days * bucket_count;
        let first_day_of = |days: u64| {
            today
                .checked_sub_days(Days::new(days - 1))
                .ok_or("statistics range is outside the supported dates")
        };
        Ok(Self {
            today,
            start: first_day_of(days)?,
            previous_start: (days * 2 <= USAGE_RETENTION_DAYS)
                .then(|| first_day_of(days * 2))
                .transpose()?,
            bucket_days,
            bucket_count: usize::try_from(bucket_count).map_err(|error| error.to_string())?,
        })
    }

    /// The first day any part of a response reads.
    fn first_day(&self) -> NaiveDate {
        self.previous_start.unwrap_or(self.start)
    }

    fn days(&self) -> impl Iterator<Item = NaiveDate> {
        let today = self.today;
        self.start.iter_days().take_while(move |day| *day <= today)
    }

    fn day_count(&self) -> usize {
        self.bucket_count * self.days_per_bucket()
    }

    fn days_per_bucket(&self) -> usize {
        self.bucket_days as usize
    }

    fn locate(&self, date: NaiveDate) -> Option<Placement> {
        if date > self.today {
            return None;
        }
        match usize::try_from((date - self.start).num_days()) {
            Ok(day) => Some(Placement::Range { day }),
            Err(_) => self
                .previous_start
                .is_some_and(|start| date >= start)
                .then_some(Placement::Previous),
        }
    }

    fn bucket_of(&self, day: usize) -> usize {
        day / self.days_per_bucket()
    }
}

/// Inclusive date spans from `first` through `last`, the newest first, each at most
/// [`READ_CHUNK_DAYS`] long.
fn date_chunks(first: NaiveDate, last: NaiveDate) -> Vec<(NaiveDate, NaiveDate)> {
    let mut chunks = Vec::new();
    let mut end = Some(last);
    while let Some(chunk_end) = end.filter(|end| *end >= first) {
        let start = chunk_end
            .checked_sub_days(Days::new(READ_CHUNK_DAYS - 1))
            .map_or(first, |start| start.max(first));
        chunks.push((start, chunk_end));
        end = start.pred_opt();
    }
    chunks
}

fn date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn weekday_index(date: NaiveDate) -> usize {
    date.weekday().num_days_from_monday() as usize
}

/// How many days of each weekday `period` holds on or after `tracked_since`.
fn weekday_days(period: &Period, tracked_since: Option<NaiveDate>) -> [u64; DAYS_PER_WEEK] {
    let mut days = [0; DAYS_PER_WEEK];
    if let Some(tracked_since) = tracked_since {
        for day in period.days().filter(|day| *day >= tracked_since) {
            days[weekday_index(day)] += 1;
        }
    }
    days
}

/// Rows one read may visit.
#[derive(Clone, Copy, Debug)]
struct ReadBounds {
    usage_rows: i64,
    block_events: i64,
}

const READ_BOUNDS: ReadBounds = ReadBounds {
    usage_rows: MAX_STATISTICS_USAGE_ROWS,
    block_events: MAX_STATISTICS_BLOCK_EVENTS,
};

/// Reads the statistics of `request` under the current `rules`: this device's own samples plus the
/// totals of every other device. It writes nothing. Run it in one transaction so that every part
/// of the response describes the same rows.
pub async fn load(
    connection: &mut SqliteConnection,
    rules: &SourceRules,
    request: &StatisticsRequest<'_>,
) -> Result<DistractionsStatistics, String> {
    load_bounded(connection, rules, request, READ_BOUNDS).await
}

async fn load_bounded(
    connection: &mut SqliteConnection,
    rules: &SourceRules,
    request: &StatisticsRequest<'_>,
    bounds: ReadBounds,
) -> Result<DistractionsStatistics, String> {
    let period = Period::new(request.range, request.today)?;
    let mut classifier = rules.classifier(request.scope, request.target)?;
    let mut usage = usage_read::read(
        connection,
        &mut classifier,
        request,
        &period,
        bounds.usage_rows,
    )
    .await?;
    let tracked_since = if request.target.is_some() {
        usage_read::target_tracked_since(
            connection,
            &mut classifier,
            request,
            &period,
            &mut usage,
            bounds.usage_rows,
        )
        .await?
    } else {
        usage_read::tracked_since(connection, request).await?
    };
    let blocks = blocks::read(
        connection,
        &mut classifier,
        request,
        &period,
        bounds.block_events,
    )
    .await?;
    let labels = device_labels(connection)
        .await
        .map_err(|error| format!("read device labels: {error}"))?;
    let truncated = usage.truncated || classifier.is_truncated();
    let limits = if request.scope == StatisticsScope::Limits {
        usage.limit_series(rules, &period)
    } else {
        Vec::new()
    };
    let devices = usage.device_seconds(request.device_id, &labels);
    let weekday_seconds = usage.weekday_seconds;
    let previous_seconds = period.previous_start.map(|_| usage.previous_seconds);
    let (sources, other_seconds) = usage.into_source_series(&classifier, &period);
    Ok(DistractionsStatistics {
        scope: request.scope,
        range: request.range,
        local_date: date_key(period.today),
        bucket_days: period.bucket_days,
        buckets: period
            .days()
            .step_by(period.days_per_bucket())
            .map(date_key)
            .collect(),
        tracked_since_local_date: tracked_since.map(date_key),
        sources,
        other_seconds,
        previous_seconds,
        devices,
        weekday_seconds,
        weekday_days: weekday_days(&period, tracked_since),
        limits,
        blocks,
        truncated,
    })
}

#[cfg(test)]
mod tests;
