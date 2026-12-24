//! Bounded values that drivers take from provider messages into Chat events.

use crate::models::{ChatError, ChatErrorCode, ChatResult, UtcTimestamp, VersionedJson};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const MAX_COLLECTION_ITEMS: usize = 256;
const MAX_STRING_BYTES: usize = 4_096;
const MAX_DEPTH: usize = 6;

pub(crate) fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

/// `value` cut to `max_bytes` at a character boundary.
pub(crate) fn bounded_text(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_string()
}

/// Largest subject text shown in an approval panel. Longer values are cut and marked.
const MAX_SUBJECT_BYTES: usize = 16 * 1024;

/// The text of an approval subject and whether it was cut to [`MAX_SUBJECT_BYTES`].
pub(crate) fn bounded_subject(value: &str) -> (String, bool) {
    (
        bounded_text(value, MAX_SUBJECT_BYTES),
        value.len() > MAX_SUBJECT_BYTES,
    )
}

/// A copy of `value` that is safe to keep: bounded in size and depth, and without entries whose
/// names suggest a secret.
pub(crate) fn safe_shape(value: &Value) -> VersionedJson {
    VersionedJson {
        schema_version: 1,
        value: safe_value(value, 0),
    }
}

fn safe_value(value: &Value, depth: usize) -> Value {
    if depth >= MAX_DEPTH {
        return Value::String("[nested]".to_string());
    }
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(value) => Value::String(bounded_text(value, MAX_STRING_BYTES)),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .take(MAX_COLLECTION_ITEMS)
                .map(|value| safe_value(value, depth + 1))
                .collect(),
        ),
        Value::Object(values) => Value::Object(
            values
                .iter()
                .take(MAX_COLLECTION_ITEMS)
                .filter(|(key, _)| !sensitive_key(key))
                .map(|(key, value)| (key.clone(), safe_value(value, depth + 1)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
    }
}

fn sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "authorization",
        "password",
        "token",
        "secret",
        "credential",
        "api_key",
    ]
    .iter()
    .any(|needle| key.contains(needle))
}

pub(crate) fn now_utc() -> ChatResult<UtcTimestamp> {
    let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    UtcTimestamp::new(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Internal,
            "the time of an event is invalid",
            false,
        )
    })
}
