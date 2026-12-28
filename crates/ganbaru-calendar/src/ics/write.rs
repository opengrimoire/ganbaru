//! Component tree to content lines, with the escaping and folding of RFC 5545 and RFC 6868.
//!
//! Preserved source data reaches this writer, so names are checked and control characters are removed:
//! a value can never end its line and start another property.

use std::borrow::Cow;

use serde_json::Value;

use super::component::{Component, Property};
use super::jcal::value_text;
use super::values::{char_range, default_type, is_duration_text};

/// Longest physical line, in octets and without the line break.
const MAX_LINE_OCTETS: usize = 75;

/// Joins content lines into file text, folding the long ones.
pub(super) fn file_text(lines: &[String]) -> String {
    let mut text = String::with_capacity(lines.iter().map(|line| line.len() + 2).sum());
    for line in lines {
        fold_into(&mut text, line);
        text.push_str("\r\n");
    }
    text
}

/// Folds without splitting a character. The space that starts a continuation counts for its line.
fn fold_into(text: &mut String, line: &str) {
    let mut octets = 0;
    for c in line.chars() {
        if octets + c.len_utf8() > MAX_LINE_OCTETS {
            text.push_str("\r\n ");
            octets = 1;
        }
        text.push(c);
        octets += c.len_utf8();
    }
}

/// Appends the unfolded lines of a component. A part whose name is not a valid token is left out.
pub(super) fn component_lines(component: &Component, lines: &mut Vec<String>) {
    if !is_token(&component.name) {
        return;
    }
    let name = component.name.to_uppercase();
    lines.push(format!("BEGIN:{name}"));
    lines.extend(component.properties.iter().filter_map(property_line));
    for child in &component.components {
        component_lines(child, lines);
    }
    lines.push(format!("END:{name}"));
}

/// Reports whether `text` is an RFC 5545 `iana-token` or `x-name`.
pub(super) fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn property_line(property: &Property) -> Option<String> {
    if !is_token(&property.name) || !is_token(&property.value_type) {
        return None;
    }
    let mut line = property.name.to_uppercase();
    for (name, value) in &property.params {
        if is_token(name) {
            line.push(';');
            line.push_str(&name.to_uppercase());
            line.push('=');
            line.push_str(&param_text(name, value));
        }
    }
    if !property.values.is_empty() && property.value_type != default_type(&property.name) {
        line.push_str(";VALUE=");
        line.push_str(&property.value_type.to_uppercase());
    }
    line.push(':');
    let write = |value: &Value| encode_value(&property.value_type, value);
    match (property.name.as_str(), property.values.as_slice()) {
        ("categories" | "exdate" | "freebusy" | "rdate" | "resources", values) => {
            line.push_str(&join(values, ",", write));
        }
        ("geo" | "request-status", [Value::Array(values), ..]) => {
            line.push_str(&join(values, ";", write));
        }
        (_, [value, ..]) => line.push_str(&write(value)),
        (_, []) => {}
    }
    Some(line)
}

fn join(values: &[Value], separator: &str, write: impl Fn(&Value) -> String) -> String {
    values.iter().map(write).collect::<Vec<_>>().join(separator)
}

fn plain_text(value: &Value) -> String {
    value_text(value).unwrap_or_default()
}

fn param_text(name: &str, value: &Value) -> String {
    let Value::Array(items) = value else {
        return quoted(&plain_text(value), false);
    };
    let is_list = matches!(name, "delegated-from" | "delegated-to" | "member");
    join(items, ",", |item| quoted(&plain_text(item), is_list))
}

/// Encodes a parameter value with the RFC 6868 caret escapes, and quotes it when it needs quotes.
fn quoted(value: &str, always: bool) -> String {
    let encoded = value
        .replace('^', "^^")
        .replace('"', "^'")
        .replace("\r\n", "^n")
        .replace(['\r', '\n'], "^n");
    let encoded = without_controls(&encoded);
    if always || encoded.contains([',', ':', ';']) {
        format!("\"{encoded}\"")
    } else {
        encoded.into_owned()
    }
}

/// Removes the control characters that a content line cannot carry. A tab is allowed.
pub(super) fn without_controls(value: &str) -> Cow<'_, str> {
    let refused = |c: char| c.is_ascii_control() && c != '\t';
    if value.contains(refused) {
        Cow::Owned(value.replace(refused, ""))
    } else {
        Cow::Borrowed(value)
    }
}

/// Escapes a TEXT value.
pub(super) fn escape_text(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n");
    without_controls(&escaped).into_owned()
}

fn encode_value(kind: &str, value: &Value) -> String {
    let encoded = match (kind, value) {
        ("text", value) => return escape_text(&plain_text(value)),
        ("boolean", Value::Bool(flag)) => flag.to_string().to_uppercase(),
        ("date", Value::String(text)) => encode_date(text),
        ("date-time", Value::String(text)) => encode_date_time(text),
        ("time", Value::String(text)) if text.chars().count() >= 8 => encode_time(text),
        ("utc-offset", Value::String(text)) => encode_offset(text),
        ("period", Value::Array(parts)) => join(parts, "/", |part| {
            let text = plain_text(part);
            if is_duration_text(&text) {
                text
            } else {
                encode_date_time(&text)
            }
        }),
        ("recur", Value::Object(parts)) => parts
            .iter()
            .map(|(name, value)| format!("{}={}", name.to_uppercase(), encode_part(name, value)))
            .collect::<Vec<_>>()
            .join(";"),
        (_, value) => plain_text(value),
    };
    without_controls(&encoded).into_owned()
}

/// Encodes one part of a jCal recurrence rule.
fn encode_part(name: &str, value: &Value) -> String {
    match (name, value) {
        ("until", Value::String(text)) if text.chars().count() > 10 => encode_date_time(text),
        ("until", Value::String(text)) => encode_date(text),
        ("wkst", Value::Number(day)) => day
            .as_u64()
            .and_then(super::recur::weekday_name)
            .map_or_else(|| day.to_string(), str::to_string),
        (_, Value::Array(items)) => join(items, ",", plain_text),
        (_, value) => plain_text(value),
    }
}

fn encode_date(text: &str) -> String {
    match text.chars().count() {
        10 => format!(
            "{}{}{}",
            char_range(text, 0, 4),
            char_range(text, 5, 7),
            char_range(text, 8, 10)
        ),
        19.. => encode_date_time(text),
        _ => text.to_string(),
    }
}

fn encode_date_time(text: &str) -> String {
    if text.chars().count() < 19 {
        return text.to_string();
    }
    format!(
        "{}T{}",
        encode_date(char_range(text, 0, 10)),
        encode_time(char_range(text, 11, 20))
    )
}

/// Encodes `HH:MM:SS` with an optional `Z`.
fn encode_time(text: &str) -> String {
    format!(
        "{}{}{}{}",
        char_range(text, 0, 2),
        char_range(text, 3, 5),
        char_range(text, 6, 8),
        if char_range(text, 8, 9) == "Z" {
            "Z"
        } else {
            ""
        }
    )
}

/// Encodes `±HH:MM` with optional seconds.
fn encode_offset(text: &str) -> String {
    let seconds = if text.chars().count() < 7 {
        ""
    } else {
        char_range(text, 7, 9)
    };
    format!(
        "{}{}{seconds}",
        char_range(text, 0, 3),
        char_range(text, 4, 6)
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(name: &str, params: Vec<(&str, Value)>, kind: &str, values: Vec<Value>) -> String {
        property_line(&Property {
            name: name.to_string(),
            params: params
                .into_iter()
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
            value_type: kind.to_string(),
            values,
        })
        .expect("valid names")
    }

    #[test]
    fn folds_at_75_octets_with_the_leading_space_counted() {
        let text = file_text(&[format!("DESCRIPTION:{}", "é".repeat(200))]);
        let lines: Vec<&str> = text.strip_suffix("\r\n").unwrap().split("\r\n").collect();
        assert!(lines.len() > 5);
        assert!(lines.iter().all(|line| line.len() <= MAX_LINE_OCTETS));
        assert!(lines[1..].iter().all(|line| line.starts_with(' ')));
        assert_eq!(text.matches('é').count(), 200);
        assert_eq!(
            file_text(&["A".repeat(75)]),
            format!("{}\r\n", "A".repeat(75))
        );
        assert_eq!(
            file_text(&["A".repeat(76)]),
            format!("{}\r\n A\r\n", "A".repeat(75))
        );
    }

    #[test]
    fn writes_every_value_type() {
        assert_eq!(
            line(
                "rdate",
                vec![],
                "date",
                vec![json!("2026-03-20"), json!("2026-03-21")]
            ),
            "RDATE;VALUE=DATE:20260320,20260321"
        );
        assert_eq!(
            line(
                "freebusy",
                vec![("fbtype", json!("BUSY"))],
                "period",
                vec![
                    json!(["2026-06-01T10:00:00Z", "2026-06-01T11:00:00Z"]),
                    json!(["2026-06-01T14:00:00Z", "PT30M"]),
                ]
            ),
            "FREEBUSY;FBTYPE=BUSY:20260601T100000Z/20260601T110000Z,20260601T140000Z/PT30M"
        );
        assert_eq!(
            line(
                "rrule",
                vec![],
                "recur",
                vec![json!({
                    "byday": ["MO", "2TU"], "freq": "WEEKLY", "until": "2026-12-31", "wkst": 1
                })]
            ),
            "RRULE:BYDAY=MO,2TU;FREQ=WEEKLY;UNTIL=20261231;WKST=SU"
        );
        assert_eq!(
            line("tzoffsetto", vec![], "utc-offset", vec![json!("-05:00")]),
            "TZOFFSETTO:-0500"
        );
        assert_eq!(
            line("geo", vec![], "float", vec![json!([19.4326, -99.0])]),
            "GEO:19.4326;-99"
        );
        assert_eq!(
            line(
                "request-status",
                vec![],
                "text",
                vec![json!(["2.0", "Success; ok"])]
            ),
            "REQUEST-STATUS:2.0;Success\\; ok"
        );
        assert_eq!(
            line("x-flag", vec![], "boolean", vec![json!(true)]),
            "X-FLAG;VALUE=BOOLEAN:TRUE"
        );
        assert_eq!(
            line("x-at", vec![], "time", vec![json!("10:20:30")]),
            "X-AT;VALUE=TIME:102030"
        );
        assert_eq!(line("x-empty", vec![], "text", vec![]), "X-EMPTY:");
    }

    #[test]
    fn writes_parameters_with_caret_escapes_and_quotes() {
        assert_eq!(
            line(
                "attendee",
                vec![
                    ("cn", json!("A \"B\"^\nC, D")),
                    ("member", json!(["mailto:a@x", "mailto:b@x"])),
                ],
                "cal-address",
                vec![json!("mailto:c@x")],
            ),
            "ATTENDEE;CN=\"A ^'B^'^^^nC, D\";MEMBER=\"mailto:a@x\",\"mailto:b@x\":mailto:c@x"
        );
    }

    #[test]
    fn names_and_values_cannot_add_lines() {
        let property = |name: &str, kind: &str, value: &str| Property {
            name: name.to_string(),
            params: vec![("x-a:b\r\nz".to_string(), json!("dropped"))],
            value_type: kind.to_string(),
            values: vec![json!(value)],
        };
        let component = Component {
            name: "vevent".to_string(),
            properties: vec![
                property("url", "uri", "https://x\r\nATTENDEE:mailto:evil@x"),
                property("comment", "text", "a\r\nb\u{7}"),
                property("x\r\ny", "text", "dropped"),
                property("x-b", "te xt", "dropped"),
            ],
            components: vec![Component::new("valarm\r\nx".to_string())],
        };
        let mut lines = Vec::new();
        component_lines(&component, &mut lines);
        assert_eq!(
            lines,
            [
                "BEGIN:VEVENT",
                "URL:https://xATTENDEE:mailto:evil@x",
                "COMMENT:a\\nb",
                "END:VEVENT",
            ]
        );
    }
}
