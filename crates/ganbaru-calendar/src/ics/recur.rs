//! Recurrence rules: jCal decoding, and the canonical rule text that Calendar stores.

use std::fmt;

use serde_json::{Map, Value};

use super::number::{json_number, leading_integer, number_text, whole_number};
use super::time::IcsTime;
use super::values::{decode_date, decode_date_time, one_or_list};

const FREQUENCIES: [&str; 7] = [
    "SECONDLY", "MINUTELY", "HOURLY", "DAILY", "WEEKLY", "MONTHLY", "YEARLY",
];
const WEEKDAYS: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];

/// Reports whether `text` is a weekday name.
pub(super) fn is_weekday(text: &str) -> bool {
    WEEKDAYS.contains(&text)
}

/// The weekday name of a jCal `wkst` number, from 1 for Sunday.
pub(super) fn weekday_name(number: u64) -> Option<&'static str> {
    WEEKDAYS
        .get(usize::try_from(number).ok()?.checked_sub(1)?)
        .copied()
}

/// The allowed range of a numeric rule part.
fn part_range(name: &str) -> Option<(f64, f64)> {
    Some(match name {
        "BYSECOND" => (0.0, 60.0),
        "BYMINUTE" => (0.0, 59.0),
        "BYHOUR" => (0.0, 23.0),
        "BYMONTHDAY" => (-31.0, 31.0),
        "BYYEARDAY" | "BYSETPOS" => (-366.0, 366.0),
        "BYWEEKNO" => (-53.0, 53.0),
        "BYMONTH" => (1.0, 12.0),
        _ => return None,
    })
}

/// Decodes rule text into its jCal object. Unknown parts keep their text.
pub(super) fn decode_recur(text: &str) -> Result<Map<String, Value>, String> {
    let mut recur = Map::new();
    for part in text.split(';') {
        let mut pieces = part.split('=');
        let raw_name = pieces.next().unwrap_or_default();
        let value = pieces.next();
        let name = raw_name.to_uppercase();
        let key = raw_name.to_lowercase();
        let decoded = if name == "BYDAY" || part_range(&name).is_some() {
            decode_list(&name, value.unwrap_or_default())?
        } else {
            match name.as_str() {
                "FREQ" => {
                    let value = value.unwrap_or_default();
                    if !FREQUENCIES.contains(&value) {
                        return Err(format!(
                            "invalid frequency \"{value}\" expected: \"{}\"",
                            FREQUENCIES.join(", ")
                        ));
                    }
                    Value::from(value)
                }
                "COUNT" => json_number(strict_integer(value.unwrap_or_default())?),
                "INTERVAL" => json_number(strict_integer(value.unwrap_or_default())?.max(1.0)),
                "UNTIL" => {
                    let value = value.unwrap_or_default();
                    Value::from(if value.chars().count() > 10 {
                        decode_date_time(value)
                    } else {
                        decode_date(value)
                    })
                }
                "WKST" => {
                    let value = value.unwrap_or_default();
                    let day = WEEKDAYS
                        .iter()
                        .position(|day| *day == value)
                        .ok_or_else(|| format!("invalid WKST value \"{value}\""))?;
                    Value::from(day + 1)
                }
                _ => match value {
                    Some(value) => Value::from(value),
                    None => continue,
                },
            }
        };
        recur.insert(key, decoded);
    }
    Ok(recur)
}

fn decode_list(name: &str, text: &str) -> Result<Value, String> {
    let mut items: Vec<Value> = Vec::new();
    let range = part_range(name);
    // A numeric part has at most a few hundred distinct values, so the search stays short.
    for item in text.split(',') {
        let value = match range {
            Some(range) => json_number(decode_number(name, range, item)?),
            None if is_weekday_part(item) => Value::from(item),
            None => return Err(format!("invalid {name} value \"{item}\"")),
        };
        if !items.contains(&value) {
            items.push(value);
        }
    }
    Ok(one_or_list(items))
}

fn decode_number(name: &str, (min, max): (f64, f64), text: &str) -> Result<f64, String> {
    let number = strict_integer(text.strip_prefix('+').unwrap_or(text))?;
    // Text after the digits is ignored, but the digits alone still have to be in range.
    let checked = whole_number(text).unwrap_or(number);
    if checked < min || number < min {
        return Err(format!("{name}: invalid value \"{text}\" must be > {min}"));
    }
    if checked > max || number > max {
        return Err(format!("{name}: invalid value \"{text}\" must be < {max}"));
    }
    Ok(number)
}

fn strict_integer(text: &str) -> Result<f64, String> {
    leading_integer(text).ok_or_else(|| format!("Could not extract integer from \"{text}\""))
}

/// Reports whether `text` is a weekday with an optional ordinal from 1 to 53.
fn is_weekday_part(text: &str) -> bool {
    let Some((ordinal, day)) = split_weekday(text) else {
        return false;
    };
    if !WEEKDAYS.contains(&day) {
        return false;
    }
    let digits = ordinal.strip_prefix(['+', '-']).unwrap_or(ordinal);
    digits.is_empty()
        || (digits.bytes().all(|byte| byte.is_ascii_digit())
            && !digits.starts_with('0')
            && digits.parse::<u8>().is_ok_and(|ordinal| ordinal <= 53))
}

fn split_weekday(text: &str) -> Option<(&str, &str)> {
    text.split_at_checked(text.len().checked_sub(2)?)
}

/// A checked rule. Its text form is the canonical rule that Calendar stores.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RecurRule {
    frequency: &'static str,
    interval: f64,
    /// Canonical part names with their non-empty lists, in output order.
    parts: Vec<(&'static str, String)>,
    week_start: Option<&'static str>,
    count: Option<f64>,
    until: Option<IcsTime>,
}

impl RecurRule {
    /// Reads a jCal rule. Frequencies below a day become daily, and time parts are dropped.
    pub(super) fn read(recur: &Map<String, Value>) -> Result<Self, String> {
        let frequency = recur.get("freq").and_then(Value::as_str);
        let number = |key: &str| recur.get(key).and_then(Value::as_f64);
        let mut parts = Vec::new();
        for (name, key) in [
            ("BYDAY", "byday"),
            ("BYMONTHDAY", "bymonthday"),
            ("BYMONTH", "bymonth"),
            ("BYSETPOS", "bysetpos"),
            ("BYYEARDAY", "byyearday"),
            ("BYWEEKNO", "byweekno"),
        ] {
            let items = match recur.get(key) {
                Some(Value::Array(items)) => items.as_slice(),
                Some(item) => std::slice::from_ref(item),
                None => continue,
            };
            let texts: Vec<String> = items.iter().filter_map(super::jcal::value_text).collect();
            let list = if name == "BYDAY" {
                weekday_list(&texts)
            } else {
                texts.join(",")
            };
            if !list.is_empty() {
                parts.push((name, list));
            }
        }
        Ok(Self {
            frequency: ["WEEKLY", "MONTHLY", "YEARLY"]
                .into_iter()
                .find(|name| Some(*name) == frequency)
                .unwrap_or("DAILY"),
            interval: number("interval").unwrap_or(1.0),
            parts,
            week_start: number("wkst")
                .and_then(|day| WEEKDAYS.get((day as usize).checked_sub(1)?).copied()),
            count: number("count").filter(|count| *count != 0.0),
            until: recur
                .get("until")
                .and_then(Value::as_str)
                .map(IcsTime::from_until)
                .transpose()?,
        })
    }

    /// The end of the rule, unless a count ends it.
    pub(super) fn repeat_until(&self) -> Option<String> {
        let until = self.until.filter(|_| self.count.is_none())?;
        let text = until.to_string();
        Some(if until.is_date || text.ends_with('Z') {
            text
        } else {
            format!("{text}Z")
        })
    }
}

/// Puts ordinal weekdays first. A weekday with a plus sign is not kept.
fn weekday_list(items: &[String]) -> String {
    let (simple, ordinal): (Vec<&str>, Vec<&str>) = items
        .iter()
        .map(String::as_str)
        .filter(|item| !item.starts_with('+'))
        .partition(|item| item.len() == 2);
    [ordinal, simple].concat().join(",")
}

impl fmt::Display for RecurRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FREQ={}", self.frequency)?;
        if self.interval > 1.0 {
            write!(f, ";INTERVAL={}", number_text(self.interval))?;
        }
        for (name, list) in &self.parts {
            write!(f, ";{name}={list}")?;
        }
        if let Some(day) = self.week_start.filter(|day| *day != "MO") {
            write!(f, ";WKST={day}")?;
        }
        if let Some(count) = self.count {
            write!(f, ";COUNT={}", number_text(count))?;
        } else if let Some(until) = self.repeat_until() {
            write!(f, ";UNTIL={}", until.replace(['-', ':'], ""))?;
        }
        Ok(())
    }
}
