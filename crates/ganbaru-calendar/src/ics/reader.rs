//! Bounded RFC 5545 content line reader that builds the component tree.

use std::borrow::Cow;

use serde_json::Value;

use super::component::{Component, Property};
use super::values::{decode_param_text, decode_values, default_type, detect_type};
use super::warnings::IcsWarning;

/// Longest unfolded content line, in UTF-16 units.
pub(super) const MAX_UNFOLDED_LINE_CHARS: usize = 2 * 1024 * 1024;
/// Most components in one file.
pub(super) const MAX_COMPONENT_COUNT: usize = 50_000;
/// Most properties in one file.
pub(super) const MAX_PROPERTY_COUNT: usize = 500_000;
/// Deepest component nesting, counting the root as the first level.
pub(super) const MAX_NESTING_DEPTH: usize = 32;
/// Most parameters on one content line.
pub(super) const MAX_PARAMETER_COUNT: usize = 1_000;
/// Longest inline binary attachment value, in UTF-16 units.
pub(super) const MAX_INLINE_BINARY_CHARS: usize = 1024 * 1024;

/// Reads the `VCALENDAR` components of a file.
///
/// The text may hold one `VCALENDAR`, or one other root component with `VCALENDAR` children.
pub(super) fn read_calendars(text: &str) -> Result<Vec<Component>, IcsWarning> {
    let lines = unfold(text)?;
    check_budget(&lines)?;
    let mut roots = read_components(&lines).map_err(IcsWarning::Malformed)?;
    let root = match (roots.pop(), roots.is_empty()) {
        (Some(root), true) => root,
        _ => return Err(IcsWarning::MissingCalendar),
    };
    let calendars = if root.name == "vcalendar" {
        vec![root]
    } else {
        root.components
            .into_iter()
            .filter(|component| component.name == "vcalendar")
            .collect()
    };
    if calendars.is_empty() {
        return Err(IcsWarning::MissingCalendar);
    }
    Ok(calendars)
}

/// Joins folded lines. Only LF ends a line, and a CR directly before it is dropped.
fn unfold(text: &str) -> Result<Vec<Cow<'_, str>>, IcsWarning> {
    let mut lines: Vec<Cow<'_, str>> = Vec::new();
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut current: Option<Cow<'_, str>> = None;
    let mut current_units = 0usize;
    for piece in body.split('\n') {
        let piece = piece.strip_suffix('\r').unwrap_or(piece);
        let continuation = piece.strip_prefix(' ').or_else(|| piece.strip_prefix('\t'));
        let line = match (continuation, current.take()) {
            (Some(_), None) => return Err(IcsWarning::ContinuationWithoutLine),
            (Some(rest), Some(mut line)) => {
                line.to_mut().push_str(rest);
                current_units += rest.encode_utf16().count();
                line
            }
            (None, previous) => {
                lines.extend(previous.filter(|line| !line.is_empty()));
                current_units = piece.encode_utf16().count();
                Cow::Borrowed(piece)
            }
        };
        if current_units > MAX_UNFOLDED_LINE_CHARS {
            return Err(IcsWarning::LineTooLong);
        }
        current = Some(line);
    }
    if let Some(line) = current {
        let trimmed = trim_line(&line);
        if trimmed.len() == line.len() {
            lines.extend(Some(line).filter(|line| !line.is_empty()));
        } else if !trimmed.is_empty() {
            lines.push(Cow::Owned(trimmed.to_string()));
        }
    }
    Ok(lines)
}

/// Removes white space around the last line, where some producers leave padding after the calendar.
fn trim_line(line: &str) -> &str {
    line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn exceeds_utf16(text: &str, limit: usize) -> bool {
    text.len() > limit && text.encode_utf16().count() > limit
}

fn has_prefix(line: &str, prefix: &str) -> bool {
    line.as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// Refuses a file over the counts before any tree is built.
fn check_budget(lines: &[Cow<'_, str>]) -> Result<(), IcsWarning> {
    let mut components = 0usize;
    let mut properties = 0usize;
    let mut depth = 0usize;
    for line in lines {
        if has_prefix(line, "BEGIN:") {
            components += 1;
            depth += 1;
            if components > MAX_COMPONENT_COUNT {
                return Err(IcsWarning::TooManyComponents);
            }
            if depth > MAX_NESTING_DEPTH {
                return Err(IcsWarning::NestingTooDeep);
            }
        } else if has_prefix(line, "END:") {
            depth = depth.saturating_sub(1);
        } else if !trim_line(line).is_empty() {
            properties += 1;
            if properties > MAX_PROPERTY_COUNT {
                return Err(IcsWarning::TooManyProperties);
            }
            if inline_binary_value(line)
                .is_some_and(|value| exceeds_utf16(value, MAX_INLINE_BINARY_CHARS))
            {
                return Err(IcsWarning::InlineBinaryTooLarge);
            }
        }
    }
    Ok(())
}

fn inline_binary_value(line: &str) -> Option<&str> {
    if !has_prefix(line, "ATTACH") {
        return None;
    }
    let (header, value) = line.split_once(':')?;
    let header = header.to_uppercase();
    (header.contains("VALUE=BINARY") || header.contains("ENCODING=BASE64")).then_some(value)
}

fn read_components(lines: &[Cow<'_, str>]) -> Result<Vec<Component>, String> {
    let mut roots = Vec::new();
    let mut open: Vec<Component> = Vec::new();
    let mut ended = false;
    for line in lines {
        match read_line(line)? {
            ContentLine::Begin(name) => {
                if ended {
                    return Err(outside(line));
                }
                open.push(Component::new(name));
            }
            ContentLine::End => match open.pop() {
                Some(component) => match open.last_mut() {
                    Some(parent) => parent.components.push(component),
                    None => roots.push(component),
                },
                None => ended = true,
            },
            ContentLine::Property(property) => match open.last_mut() {
                Some(component) => component.properties.push(property),
                None => return Err(outside(line)),
            },
        }
    }
    if !open.is_empty() {
        return Err("invalid ical body. component began but did not end".to_string());
    }
    Ok(roots)
}

fn outside(line: &str) -> String {
    format!("content outside a component in '{line}'")
}

enum ContentLine {
    Begin(String),
    End,
    Property(Property),
}

fn read_line(line: &str) -> Result<ContentLine, String> {
    let value_at = line.find(':');
    let params_at = line
        .find(';')
        .filter(|params| value_at.is_none_or(|value| *params < value));
    let (name, mut params, value) = match (params_at, value_at) {
        (Some(at), _) => {
            let (params, end) = read_params(&line[at..])?;
            let Some(end) = end else {
                return Err(format!("Invalid parameters in '{line}'"));
            };
            let rest = &line[at + end..];
            let Some((_, value)) = rest.split_once(':') else {
                return Err(format!("Missing parameter value in '{line}'"));
            };
            (line[..at].to_lowercase(), params, value)
        }
        (None, Some(at)) => {
            let name = line[..at].to_lowercase();
            let value = &line[at + 1..];
            match name.as_str() {
                "begin" => return Ok(ContentLine::Begin(value.to_lowercase())),
                "end" => return Ok(ContentLine::End),
                _ => (name, Vec::new(), value),
            }
        }
        (None, None) => {
            return Err(format!("invalid line (no token \";\" or \":\") \"{line}\""));
        }
    };
    let declared = params
        .iter()
        .position(|(key, _)| key == "value")
        .map(|index| params.remove(index).1)
        .and_then(|value| value.as_str().map(str::to_lowercase));
    let value_type = detect_type(&name, value)
        .map(str::to_string)
        .or(declared)
        .unwrap_or_else(|| default_type(&name).to_string());
    let values = decode_values(&name, &value_type, value)?;
    Ok(ContentLine::Property(Property {
        name,
        params,
        value_type,
        values,
    }))
}

type Params = Vec<(String, Value)>;

/// Reads the parameters of `text`, which starts at the first `;`, and returns where the last value ends.
fn read_params(text: &str) -> Result<(Params, Option<usize>), String> {
    let find = |needle: char, from: usize| {
        text.get(from..)
            .and_then(|rest| rest.find(needle))
            .map(|at| at + from)
    };
    // The next `;` or `:`, whichever is first, so a far `:` is not searched again for each parameter.
    let find_delimiter = |from: usize| {
        text.get(from..)
            .and_then(|rest| rest.find([';', ':']))
            .map(|at| at + from)
    };
    let mut count = 0usize;
    let mut params: Params = Vec::new();
    let mut last_param = 0;
    let mut position = 0;
    let mut end = None;
    while let Some(equals) = find('=', position + 1) {
        count += 1;
        if count > MAX_PARAMETER_COUNT {
            return Err(format!(
                "a content line has more than {MAX_PARAMETER_COUNT} parameters"
            ));
        }
        let name = text.get(last_param + 1..equals).unwrap_or_default();
        if name.is_empty() {
            return Err(format!("Empty parameter name in '{text}'"));
        }
        let name = name.to_lowercase();
        let is_list = matches!(name.as_str(), "delegated-from" | "delegated-to" | "member");
        let quoted = text[equals + 1..].starts_with('"');
        let (raw, value_end, next) = if quoted {
            let start = equals + 2;
            let mut close = find('"', start);
            while let Some(at) = close.filter(|at| is_list && text[at + 1..].starts_with(",\"")) {
                close = find('"', at + 3);
            }
            let Some(close) = close else {
                return Err(format!(
                    "invalid line (no matching double quote) \"{text}\""
                ));
            };
            let next = find_delimiter(close).filter(|at| text[*at..].starts_with(';'));
            if let Some(next) = next {
                last_param = next;
            }
            (&text[start..close], close, next.map(|_| close))
        } else {
            let start = equals + 1;
            let delimiter = find_delimiter(start);
            let next = delimiter.filter(|at| text[*at..].starts_with(';'));
            if let Some(next) = next {
                last_param = next;
            }
            let value_end = delimiter.unwrap_or(text.len());
            (&text[start..value_end], value_end, next)
        };
        end = Some(value_end);
        set_param(&mut params, name, raw, is_list);
        match next {
            Some(next) => position = next,
            None => break,
        }
    }
    Ok((params, end))
}

/// Stores a parameter. A repeated list parameter adds to its list, and another repeated one replaces the value.
fn set_param(params: &mut Params, name: String, raw: &str, is_list: bool) {
    let raw = decode_caret(raw);
    let value = if is_list {
        let items: Vec<Value> = super::values::split_unescaped(&raw, "\",\"")
            .into_iter()
            .map(Value::from)
            .collect();
        super::values::one_or_list(items)
    } else if name == "sent-by" {
        Value::from(raw.as_ref())
    } else {
        Value::from(decode_param_text(&raw))
    };
    let Some((_, stored)) = params.iter_mut().find(|(key, _)| *key == name) else {
        params.push((name, value));
        return;
    };
    if !is_list {
        *stored = value;
    } else if let Value::Array(items) = stored {
        items.push(value);
    } else {
        *stored = Value::Array(vec![stored.take(), value]);
    }
}

/// Decodes the RFC 6868 caret escapes of a parameter value.
fn decode_caret(value: &str) -> Cow<'_, str> {
    if !value.contains('^') {
        return Cow::Borrowed(value);
    }
    let mut decoded = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        let replacement = match (c, chars.peek()) {
            ('^', Some('\'')) => '"',
            ('^', Some('n')) => '\n',
            ('^', Some('^')) => '^',
            _ => {
                decoded.push(c);
                continue;
            }
        };
        chars.next();
        decoded.push(replacement);
    }
    Cow::Owned(decoded)
}
