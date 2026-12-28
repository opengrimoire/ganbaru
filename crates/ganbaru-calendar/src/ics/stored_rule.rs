//! Stored recurrence rules as the `RRULE` text of an exported file.

use std::collections::HashMap;

use chrono::{NaiveDate, NaiveTime};
use ganbaru_civil_time::explicit_instant;
use jiff::tz::TimeZone;

use super::number::{leading_integer, number_text};
use super::recur::is_weekday;
use super::values::char_range;
use super::zones::utc_text;

const NUMERIC_PARTS: [&str; 5] = ["BYMONTHDAY", "BYMONTH", "BYSETPOS", "BYYEARDAY", "BYWEEKNO"];

/// Writes a stored rule in one part order, without default and unreadable parts.
///
/// `timed_zone` is the home zone of a timed event. RFC 5545 wants its `UNTIL` as a UTC date-time, so
/// a stored end date becomes the last second of that date in the zone.
pub(super) fn exported_rule(
    rule: &str,
    repeat_until: Option<&str>,
    timed_zone: Option<&TimeZone>,
) -> Result<String, String> {
    let parts: HashMap<&str, &str> = rule
        .split(';')
        .filter_map(|part| part.split_once('='))
        .collect();
    let part = |name: &str| parts.get(name).copied().filter(|value| !value.is_empty());
    let frequency = part("FREQ")
        .filter(|name| ["WEEKLY", "MONTHLY", "YEARLY"].contains(name))
        .unwrap_or("DAILY");
    let mut written = vec![format!("FREQ={frequency}")];
    let mut push = |name: &str, value: String| {
        if !value.is_empty() {
            written.push(format!("{name}={value}"));
        }
    };
    if let Some(interval) = part("INTERVAL")
        .and_then(leading_integer)
        .filter(|interval| *interval > 1.0)
    {
        push("INTERVAL", number_text(interval));
    }
    push("BYDAY", weekdays(part("BYDAY").unwrap_or_default()));
    for name in NUMERIC_PARTS {
        push(name, numbers(part(name).unwrap_or_default()));
    }
    if let Some(day) = part("WKST").filter(|day| *day != "MO" && is_weekday(day)) {
        push("WKST", day.to_string());
    }
    if let Some(count) = part("COUNT") {
        push(
            "COUNT",
            leading_integer(count).map_or_else(String::new, number_text),
        );
    } else if let Some(until) = part("UNTIL").or(repeat_until.filter(|until| !until.is_empty())) {
        push("UNTIL", exported_until(until, timed_zone)?);
    }
    Ok(written.join(";"))
}

fn exported_until(until: &str, timed_zone: Option<&TimeZone>) -> Result<String, String> {
    let mut compact = until.replace(['-', ':'], "");
    if compact.contains('T') {
        if !compact.ends_with('Z') {
            compact.push('Z');
        }
        return Ok(compact);
    }
    let Some(zone) = timed_zone else {
        return Ok(compact);
    };
    let last_second = NaiveDate::parse_from_str(&compact, "%Y%m%d")
        .ok()
        .zip(NaiveTime::from_hms_opt(23, 59, 59))
        .map(|(date, time)| date.and_time(time))
        .ok_or_else(|| format!("invalid recurrence end: {until}"))?;
    Ok(utc_text(explicit_instant(last_second, zone)?)?.replace(['-', ':'], ""))
}

/// Keeps readable weekdays, with the ordinal ones first.
fn weekdays(list: &str) -> String {
    let (simple, ordinal): (Vec<&str>, Vec<&str>) = list
        .split(',')
        .map(str::trim)
        .filter(|item| {
            let digits = item.chars().count().saturating_sub(2);
            let ordinal = char_range(item, 0, digits);
            let ordinal = ordinal.strip_prefix('-').unwrap_or(ordinal);
            is_weekday(char_range(item, digits, digits + 2))
                && ordinal.bytes().all(|byte| byte.is_ascii_digit())
                && (digits == 0 || !ordinal.is_empty())
        })
        .partition(|item| item.len() == 2);
    [ordinal, simple].concat().join(",")
}

fn numbers(list: &str) -> String {
    list.split(',')
        .filter_map(leading_integer)
        .map(number_text)
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(rule: &str, until: Option<&str>, zone: Option<&str>) -> String {
        let zone = zone.map(|name| ganbaru_civil_time::zone(name).expect("zone"));
        exported_rule(rule, until, zone.as_ref()).expect("export rule")
    }

    #[test]
    fn parts_have_one_order_and_defaults_are_left_out() {
        assert_eq!(
            export(
                "COUNT=4;WKST=MO;BYMONTH=6, 7;BYDAY=TU,-1FR,XX,-MO;INTERVAL=1;FREQ=MONTHLY",
                None,
                None
            ),
            "FREQ=MONTHLY;BYDAY=-1FR,TU;BYMONTH=6,7;COUNT=4"
        );
        assert_eq!(
            export("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYMONTHDAY=x", None, None),
            "FREQ=WEEKLY;INTERVAL=2;WKST=SU"
        );
        assert_eq!(export("FREQ=HOURLY", None, None), "FREQ=DAILY");
    }

    #[test]
    fn a_count_wins_over_an_end_date() {
        assert_eq!(
            export(
                "FREQ=DAILY;UNTIL=20260501;COUNT=3",
                Some("2026-05-01"),
                None
            ),
            "FREQ=DAILY;COUNT=3"
        );
    }

    #[test]
    fn the_end_of_a_timed_rule_is_a_utc_date_time() {
        let mexico = Some("America/Mexico_City");
        for (rule, until) in [
            ("FREQ=DAILY", Some("2021-05-09")),
            ("FREQ=DAILY;UNTIL=20210509", None),
        ] {
            assert_eq!(
                export(rule, until, mexico),
                "FREQ=DAILY;UNTIL=20210510T045959Z"
            );
        }
        assert_eq!(
            export("FREQ=DAILY;UNTIL=20210509T120000", None, mexico),
            "FREQ=DAILY;UNTIL=20210509T120000Z"
        );
        assert_eq!(
            export("FREQ=YEARLY", Some("2028-05-13"), None),
            "FREQ=YEARLY;UNTIL=20280513"
        );
        assert!(exported_rule("FREQ=DAILY;UNTIL=soon", None, Some(&TimeZone::UTC)).is_err());
    }
}
