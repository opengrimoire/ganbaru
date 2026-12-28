//! Dates, date-times, and durations read from jCal values.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

use super::component::Property;
use super::number::leading_integer;
use super::values::char_range;

/// How a time relates to UTC before any TZID parameter is resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TimeBase {
    /// The value ends in `Z`, or its TZID names UTC itself.
    Utc,
    /// Wall time in the zone of the TZID parameter, or of the device without one.
    Wall,
}

/// A date or date-time with out-of-range parts carried into the next larger part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct IcsTime {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    pub(super) is_date: bool,
    pub(super) base: TimeBase,
}

impl IcsTime {
    /// Reads `YYYY-MM-DD`.
    fn from_date_text(text: &str) -> Result<Self, String> {
        Ok(Self {
            year: part(text, 0, 4)?,
            month: part(text, 5, 7)?,
            day: part(text, 8, 10)?,
            hour: 0,
            minute: 0,
            second: 0,
            is_date: true,
            base: TimeBase::Wall,
        }
        .normalized())
    }

    /// Reads `YYYY-MM-DDTHH:MM:SS` with an optional `Z`.
    fn from_date_time_text(text: &str, tzid: Option<&str>) -> Result<Self, String> {
        if text.chars().count() < 19 {
            return Err(format!("invalid date-time value: \"{text}\""));
        }
        let is_utc = text.ends_with('Z') || matches!(tzid, Some("Z" | "UTC" | "GMT"));
        Ok(Self {
            year: part(text, 0, 4)?,
            month: part(text, 5, 7)?,
            day: part(text, 8, 10)?,
            hour: part(text, 11, 13)?,
            minute: part(text, 14, 16)?,
            second: part(text, 17, 19)?,
            is_date: false,
            base: if is_utc {
                TimeBase::Utc
            } else {
                TimeBase::Wall
            },
        }
        .normalized())
    }

    /// Reads a recurrence end, which is a date up to ten characters and a date-time above that.
    pub(super) fn from_until(text: &str) -> Result<Self, String> {
        if text.chars().count() > 10 {
            Self::from_date_time_text(text, None)
        } else {
            Self::from_date_text(text)
        }
    }

    fn normalized(mut self) -> Self {
        let mut day = self.day;
        if !self.is_date {
            let minute = self.minute + self.second.div_euclid(60);
            let hour = self.hour + minute.div_euclid(60);
            self.second = self.second.rem_euclid(60);
            self.minute = minute.rem_euclid(60);
            self.hour = hour.rem_euclid(24);
            day += hour.div_euclid(24);
        }
        let months = self.month - 1;
        self.year += months.div_euclid(12);
        self.month = months.rem_euclid(12) + 1;
        // Parts have at most four digits, so these loops run a bounded number of times.
        while day > days_in_month(self.year, self.month) {
            day -= days_in_month(self.year, self.month);
            self.step_month(1);
        }
        while day <= 0 {
            self.step_month(-1);
            day += days_in_month(self.year, self.month);
        }
        self.day = day;
        self
    }

    fn step_month(&mut self, by: i64) {
        let months = self.month - 1 + by;
        self.year += months.div_euclid(12);
        self.month = months.rem_euclid(12) + 1;
    }

    /// The calendar date.
    pub(super) fn date(&self) -> Result<NaiveDate, String> {
        let year = i32::try_from(self.year)
            .ok()
            .filter(|year| (0..=9999).contains(year));
        year.and_then(|year| NaiveDate::from_ymd_opt(year, self.month as u32, self.day as u32))
            .ok_or_else(|| format!("invalid iCalendar date: {}", self.date_text()))
    }

    /// The wall clock with seconds.
    pub(super) fn wall(&self) -> Result<NaiveDateTime, String> {
        let time =
            NaiveTime::from_hms_opt(self.hour as u32, self.minute as u32, self.second as u32)
                .ok_or_else(|| format!("invalid iCalendar time: {self}"))?;
        Ok(self.date()?.and_time(time))
    }

    fn date_text(&self) -> String {
        format!("{}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl std::fmt::Display for IcsTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.date_text())?;
        if self.is_date {
            return Ok(());
        }
        write!(f, "T{:02}:{:02}:{:02}", self.hour, self.minute, self.second)?;
        if self.base == TimeBase::Utc {
            f.write_str("Z")?;
        }
        Ok(())
    }
}

/// Days of a month, with the Julian leap rule through 1752.
fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 => {
            let leap = year % 4 == 0 && (year <= 1752 || year % 100 != 0 || year % 400 == 0);
            28 + i64::from(leap)
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn part(text: &str, start: usize, end: usize) -> Result<i64, String> {
    let digits = char_range(text, start, end);
    leading_integer(digits)
        .map(|value| value as i64)
        .ok_or_else(|| format!("Could not extract integer from \"{digits}\""))
}

/// A duration as its written units.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct IcsDuration {
    negative: bool,
    weeks: i64,
    days: i64,
    hours: i64,
    minutes: i64,
    seconds: i64,
}

/// Largest unit count kept, which stays far above any calendar range and inside integer arithmetic.
const MAX_DURATION_UNIT: f64 = 1e12;

impl IcsDuration {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let mut duration = Self::default();
        let mut chunks = 0;
        let mut rest = text;
        while let Some(at) = rest.find(['P', 'D', 'W', 'H', 'M', 'T', 'S']) {
            let (number, tail) = rest.split_at(at);
            let letter = &tail[..1];
            rest = &tail[1..];
            let unit = match letter {
                "T" => continue,
                "P" => {
                    duration.negative = number == "-";
                    chunks += 1;
                    continue;
                }
                "W" => &mut duration.weeks,
                "D" => &mut duration.days,
                "H" => &mut duration.hours,
                "M" => &mut duration.minutes,
                _ => &mut duration.seconds,
            };
            if number.is_empty() {
                return Err(format!(
                    "invalid duration value: Missing number before \"{letter}\""
                ));
            }
            let value = leading_integer(number).ok_or_else(|| {
                format!("invalid duration value: Invalid number \"{number}\" before \"{letter}\"")
            })?;
            *unit = value.clamp(-MAX_DURATION_UNIT, MAX_DURATION_UNIT) as i64;
            chunks += 1;
        }
        if chunks < 2 {
            return Err(format!(
                "invalid duration value: Not enough duration components in \"{rest}\""
            ));
        }
        Ok(duration)
    }

    pub(super) fn total_seconds(&self) -> i64 {
        let days = self.days + 7 * self.weeks;
        let seconds = self.seconds + 60 * self.minutes + 3600 * self.hours + 86_400 * days;
        if self.negative { -seconds } else { seconds }
    }
}

impl std::fmt::Display for IcsDuration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.total_seconds() == 0 {
            return f.write_str("PT0S");
        }
        f.write_str(if self.negative { "-P" } else { "P" })?;
        let has_time = self.hours != 0 || self.minutes != 0 || self.seconds != 0;
        if self.weeks != 0 && self.days == 0 && !has_time {
            return write!(f, "{}W", self.weeks);
        }
        if self.weeks != 0 || self.days != 0 {
            write!(f, "{}D", self.weeks * 7 + self.days)?;
        }
        if has_time {
            f.write_str("T")?;
            for (value, unit) in [(self.hours, 'H'), (self.minutes, 'M'), (self.seconds, 'S')] {
                if value != 0 {
                    write!(f, "{value}{unit}")?;
                }
            }
        }
        Ok(())
    }
}

/// A property value with date, duration, and recurrence texts checked and typed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TypedValue {
    Time(IcsTime),
    Duration(IcsDuration),
    /// A checked value whose text form is all the projection needs.
    Text(String),
    Json(Value),
}

impl TypedValue {
    /// The plain text of any value.
    pub(super) fn into_text(self) -> String {
        match self {
            Self::Time(time) => time.to_string(),
            Self::Duration(duration) => duration.to_string(),
            Self::Text(text) => text,
            Self::Json(Value::Array(items)) => items
                .iter()
                .map(|item| super::jcal::value_text(item).unwrap_or_default())
                .collect::<Vec<_>>()
                .join(","),
            Self::Json(value) => super::jcal::value_text(&value).unwrap_or_default(),
        }
    }
}

/// Reads the first value of a property.
pub(super) fn first_value(property: &Property) -> Result<Option<TypedValue>, String> {
    property
        .values
        .first()
        .map(|value| typed_value(property, value))
        .transpose()
}

/// Reads every value of a property as a time, skipping values of another type.
pub(super) fn time_values(property: &Property) -> Result<Vec<IcsTime>, String> {
    let mut times = Vec::new();
    for value in &property.values {
        if let TypedValue::Time(time) = typed_value(property, value)? {
            times.push(time);
        }
    }
    Ok(times)
}

/// The first value when it is a time.
pub(super) fn first_time(property: &Property) -> Result<Option<IcsTime>, String> {
    Ok(match first_value(property)? {
        Some(TypedValue::Time(time)) => Some(time),
        _ => None,
    })
}

fn typed_value(property: &Property, value: &Value) -> Result<TypedValue, String> {
    let tzid = property.param("tzid");
    Ok(match (property.value_type.as_str(), value) {
        ("date", Value::String(text)) => TypedValue::Time(IcsTime::from_date_text(text)?),
        ("date-time", Value::String(text)) => {
            TypedValue::Time(IcsTime::from_date_time_text(text, tzid)?)
        }
        ("duration", Value::String(text)) => TypedValue::Duration(IcsDuration::parse(text)?),
        ("utc-offset", Value::String(text)) => TypedValue::Text(normalized_offset(text)?),
        ("period", Value::Array(parts)) => TypedValue::Text(period_text(parts, tzid)?),
        ("recur", Value::Object(recur)) => {
            TypedValue::Text(super::recur::RecurRule::read(recur)?.to_string())
        }
        (_, value) => TypedValue::Json(value.clone()),
    })
}

fn period_text(parts: &[Value], tzid: Option<&str>) -> Result<String, String> {
    let text = |index: usize| parts.get(index).and_then(Value::as_str).unwrap_or_default();
    let start = IcsTime::from_date_time_text(text(0), tzid)?;
    let end = if super::values::is_duration_text(text(1)) {
        IcsDuration::parse(text(1))?.to_string()
    } else {
        IcsTime::from_date_time_text(text(1), tzid)?.to_string()
    };
    Ok(format!("{start}/{end}"))
}

/// Writes an offset as `±HH:MM`, wrapped into the range that real zones use.
fn normalized_offset(text: &str) -> Result<String, String> {
    const WRAP_SECONDS: i64 = 97_200;
    let positive = text.starts_with('+');
    let size = 60 * part(text, 4, 6)? + 3600 * part(text, 1, 3)?;
    let mut seconds = if positive { size } else { -size };
    while seconds < -43_200 {
        seconds += WRAP_SECONDS;
    }
    while seconds > 50_400 {
        seconds -= WRAP_SECONDS;
    }
    let is_negative = if seconds == 0 { !positive } else { seconds < 0 };
    let minutes = seconds.abs() / 60;
    Ok(format!(
        "{}{:02}:{:02}",
        if is_negative { '-' } else { '+' },
        minutes / 60,
        minutes % 60
    ))
}

/// Writes a date as `YYYY-MM-DD` with a four digit year.
pub(super) fn date_text(date: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}
