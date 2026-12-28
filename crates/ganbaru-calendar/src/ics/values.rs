//! Property value types and their decoding into the jCal (RFC 7265) representation.

use serde_json::Value;

use super::number::{json_number, leading_decimal, leading_integer};
use super::recur::decode_recur;

/// The value type a property has without a `VALUE` parameter.
pub(super) fn default_type(name: &str) -> &'static str {
    match name {
        "action" | "calscale" | "categories" | "class" | "comment" | "contact" | "description"
        | "location" | "method" | "prodid" | "related-to" | "request-status" | "resources"
        | "status" | "summary" | "transp" | "tzid" | "tzname" | "uid" | "version" => "text",
        "attach" | "tzurl" | "url" => "uri",
        "attendee" | "organizer" => "cal-address",
        "completed" | "created" | "dtend" | "dtstamp" | "dtstart" | "due" | "exdate"
        | "last-modified" | "rdate" | "recurrence-id" => "date-time",
        "duration" | "trigger" => "duration",
        "exrule" | "rrule" => "recur",
        "freebusy" => "period",
        "geo" => "float",
        "percent-complete" | "priority" | "repeat" | "sequence" => "integer",
        "tzoffsetfrom" | "tzoffsetto" => "utc-offset",
        _ => "unknown",
    }
}

/// The type an `RDATE` value shows by its form, which wins over a wrong `VALUE` parameter.
pub(super) fn detect_type(name: &str, value: &str) -> Option<&'static str> {
    if name != "rdate" || value.is_empty() {
        return None;
    }
    Some(if value.contains('/') {
        "period"
    } else if value.contains('T') {
        "date-time"
    } else {
        "date"
    })
}

/// Decodes the text after the first `:` of a property. The result has at least one value.
pub(super) fn decode_values(name: &str, kind: &str, text: &str) -> Result<Vec<Value>, String> {
    let decode_all = |delimiter| {
        split_unescaped(text, delimiter)
            .into_iter()
            .map(|part| decode_value(kind, part))
            .collect::<Result<Vec<_>, _>>()
    };
    match name {
        "categories" | "exdate" | "freebusy" | "rdate" | "resources" => decode_all(","),
        "geo" | "request-status" => Ok(vec![one_or_list(decode_all(";")?)]),
        _ => Ok(vec![decode_value(kind, text)?]),
    }
}

/// The only item of a list, or the list.
pub(super) fn one_or_list(mut items: Vec<Value>) -> Value {
    if items.len() == 1 {
        items.remove(0)
    } else {
        Value::Array(items)
    }
}

/// Splits at each delimiter that has no backslash directly before it.
pub(super) fn split_unescaped<'a>(text: &'a str, delimiter: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut from = 0;
    while let Some(found) = text.get(from..).and_then(|rest| rest.find(delimiter)) {
        let at = from + found;
        if at > 0 && text.as_bytes()[at - 1] == b'\\' {
            from = at + 1;
        } else {
            parts.push(&text[start..at]);
            start = at + delimiter.len();
            from = start;
        }
    }
    parts.push(&text[start..]);
    parts
}

fn decode_value(kind: &str, text: &str) -> Result<Value, String> {
    Ok(match kind {
        "text" => Value::from(unescape_text(text)),
        "boolean" => Value::from(text == "TRUE"),
        "float" => json_number(leading_decimal(text).unwrap_or(0.0)),
        "integer" => json_number(leading_integer(text).unwrap_or(0.0)),
        "utc-offset" => Value::from(decode_offset(text)),
        "date" => Value::from(decode_date(text)),
        "date-time" => Value::from(decode_date_time(text)),
        "period" => decode_period(text)?,
        "recur" => Value::Object(decode_recur(text)?),
        "time" => Value::from(decode_time(text)),
        _ => Value::from(text),
    })
}

/// Decodes backslash escapes of a parameter value.
pub(super) fn decode_param_text(text: &str) -> String {
    unescape_text(text)
}

fn unescape_text(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_string();
    }
    let mut decoded = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let replacement = match (c, chars.peek()) {
            ('\\', Some(next @ ('\\' | ';' | ','))) => *next,
            ('\\', Some('n' | 'N')) => '\n',
            _ => {
                decoded.push(c);
                continue;
            }
        };
        chars.next();
        decoded.push(replacement);
    }
    decoded
}

/// The characters of `text` from `start` up to `end`, as far as they exist.
pub(super) fn char_range(text: &str, start: usize, end: usize) -> &str {
    let index = |at: usize| {
        text.char_indices()
            .nth(at)
            .map_or(text.len(), |(index, _)| index)
    };
    &text[index(start)..index(end)]
}

fn decode_offset(text: &str) -> String {
    let (hours, minutes) = (char_range(text, 0, 3), char_range(text, 3, 5));
    if text.chars().count() < 6 {
        format!("{hours}:{minutes}")
    } else {
        format!("{hours}:{minutes}:{}", char_range(text, 5, 7))
    }
}

/// Writes `YYYYMMDD` as `YYYY-MM-DD`.
pub(super) fn decode_date(text: &str) -> String {
    format!(
        "{}-{}-{}",
        char_range(text, 0, 4),
        char_range(text, 4, 6),
        char_range(text, 6, 8)
    )
}

/// Writes `YYYYMMDDTHHMMSS` as `YYYY-MM-DDTHH:MM:SS`, keeping a final `Z`.
pub(super) fn decode_date_time(text: &str) -> String {
    let zone = if char_range(text, 15, 16) == "Z" {
        "Z"
    } else {
        ""
    };
    format!(
        "{}T{}:{}:{}{zone}",
        decode_date(text),
        char_range(text, 9, 11),
        char_range(text, 11, 13),
        char_range(text, 13, 15)
    )
}

fn decode_time(text: &str) -> String {
    if text.chars().count() < 6 {
        return text.to_string();
    }
    let zone = if char_range(text, 6, 7) == "Z" {
        "Z"
    } else {
        ""
    };
    format!(
        "{}:{}:{}{zone}",
        char_range(text, 0, 2),
        char_range(text, 2, 4),
        char_range(text, 4, 6)
    )
}

/// Reports whether a period end is a duration instead of a date-time.
pub(super) fn is_duration_text(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next() == Some('P') || chars.next() == Some('P')
}

fn decode_period(text: &str) -> Result<Value, String> {
    let mut parts = text.split('/');
    let start = decode_date_time(parts.next().unwrap_or_default());
    let Some(end) = parts.next() else {
        return Err(format!("invalid period value: missing \"/\" in \"{text}\""));
    };
    let end = if is_duration_text(end) {
        end.to_string()
    } else {
        decode_date_time(end)
    };
    let mut values = vec![Value::from(start), Value::from(end)];
    values.extend(parts.map(Value::from));
    Ok(Value::Array(values))
}
