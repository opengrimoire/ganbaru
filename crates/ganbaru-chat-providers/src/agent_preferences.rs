//! Provider preferences that agent launches keep although they skip the user's own
//! provider configuration.
//!
//! Claude agents load no settings files, so Claude has an allowlist of preferences copied from
//! the user's file. An entry only shapes answers, thinking, limits, transport, or what the CLI
//! reports, and never widens tools, folders, servers, hooks, credentials, or where requests go.

use serde_json::{Map, Value};

/// How a preference's value is checked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreferenceType {
    /// A variable the CLI reads as set or unset, such as `1` or `true`.
    Switch,
    /// A JSON boolean.
    Boolean,
    /// A variable that holds a count of tokens, milliseconds, or characters.
    Count,
    /// A variable that holds a share from 1 to 100.
    Percentage,
    /// A JSON string of at most `max_bytes` bytes.
    Text {
        /// Longest value kept.
        max_bytes: usize,
        /// Whether the value must stay on one line without control characters.
        single_line: bool,
        /// Whether an empty string is a meaningful value rather than a missing one.
        empty_allowed: bool,
    },
}

/// Where a preference lives in the provider's user configuration file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreferenceLocation {
    /// A key, nested along the path, of the configuration document.
    Setting(&'static [&'static str]),
    /// A variable of the process environment, or of the `env` object of a Claude settings file.
    Variable(&'static str),
}

/// One allowlisted preference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentPreference {
    /// Where the preference lives.
    pub location: PreferenceLocation,
    /// How its value is checked.
    pub value_type: PreferenceType,
}

/// Longest variable value kept.
const MAX_VARIABLE_BYTES: usize = 32;
/// Longest response language name kept.
const MAX_LANGUAGE_BYTES: usize = 64;
/// Longest attribution text kept.
const MAX_ATTRIBUTION_BYTES: usize = 4096;

/// A preference at the key path `path` of the configuration document.
const fn setting(path: &'static [&'static str], value_type: PreferenceType) -> AgentPreference {
    AgentPreference {
        location: PreferenceLocation::Setting(path),
        value_type,
    }
}

const fn variable(name: &'static str, value_type: PreferenceType) -> AgentPreference {
    AgentPreference {
        location: PreferenceLocation::Variable(name),
        value_type,
    }
}

const ATTRIBUTION_TEXT: PreferenceType = PreferenceType::Text {
    max_bytes: MAX_ATTRIBUTION_BYTES,
    single_line: false,
    empty_allowed: true,
};

/// Claude preferences: settings keys join `--settings` and variables join the process
/// environment. Model and effort variables are left out because Ganbaru's model picker owns
/// them, and so is anything that changes credentials, endpoints, telemetry exporters, or the
/// shell.
pub const CLAUDE_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["language"],
        PreferenceType::Text {
            max_bytes: MAX_LANGUAGE_BYTES,
            single_line: true,
            empty_allowed: false,
        },
    ),
    setting(&["alwaysThinkingEnabled"], PreferenceType::Boolean),
    setting(&["showThinkingSummaries"], PreferenceType::Boolean),
    setting(&["attribution", "commit"], ATTRIBUTION_TEXT),
    setting(&["attribution", "pr"], ATTRIBUTION_TEXT),
    variable("CLAUDE_CODE_DISABLE_1M_CONTEXT", PreferenceType::Switch),
    variable("CLAUDE_CODE_DISABLE_THINKING", PreferenceType::Switch),
    variable(
        "CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING",
        PreferenceType::Switch,
    ),
    variable("CLAUDE_CODE_MAX_OUTPUT_TOKENS", PreferenceType::Count),
    variable("MAX_THINKING_TOKENS", PreferenceType::Count),
    variable(
        "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE",
        PreferenceType::Percentage,
    ),
    variable("API_TIMEOUT_MS", PreferenceType::Count),
    variable("BASH_DEFAULT_TIMEOUT_MS", PreferenceType::Count),
    variable("BASH_MAX_TIMEOUT_MS", PreferenceType::Count),
    variable("BASH_MAX_OUTPUT_LENGTH", PreferenceType::Count),
    variable("DISABLE_TELEMETRY", PreferenceType::Switch),
    variable("DISABLE_ERROR_REPORTING", PreferenceType::Switch),
    variable(
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        PreferenceType::Switch,
    ),
    variable(
        "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
        PreferenceType::Switch,
    ),
];

/// Whether `value` fits a variable of `value_type`.
pub fn checked_variable(value_type: PreferenceType, value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_VARIABLE_BYTES || value.contains('\0') {
        return false;
    }
    match value_type {
        PreferenceType::Switch => value.chars().all(|c| c.is_ascii_alphanumeric()),
        PreferenceType::Count => value.parse::<u64>().is_ok(),
        PreferenceType::Percentage => value
            .parse::<u8>()
            .is_ok_and(|share| (1..=100).contains(&share)),
        PreferenceType::Boolean | PreferenceType::Text { .. } => false,
    }
}

/// The value of a setting of `value_type`, when it has that type and passes its bounds.
fn checked_setting(value_type: PreferenceType, value: &Value) -> Option<Value> {
    match value_type {
        PreferenceType::Boolean => value.as_bool().map(Value::Bool),
        PreferenceType::Text {
            max_bytes,
            single_line,
            empty_allowed,
        } => {
            let text = value.as_str()?;
            let fits = text.len() <= max_bytes
                && !text.contains('\0')
                && (!single_line || !text.chars().any(char::is_control))
                && (empty_allowed || !text.trim().is_empty());
            fits.then(|| Value::String(text.to_string()))
        }
        PreferenceType::Switch | PreferenceType::Count | PreferenceType::Percentage => None,
    }
}

/// String, number, and boolean values as a CLI reads them from an `env` object.
pub fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

/// The value at `path` of a JSON document.
fn value_at<'a>(document: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(document, |value, key| value.get(*key))
}

/// Sets `value` at `path`, creating missing parent objects.
fn insert_at(document: &mut Map<String, Value>, path: &[&str], value: Value) {
    let Some((leaf, parents)) = path.split_last() else {
        return;
    };
    let mut target = document;
    for key in parents {
        let entry = target
            .entry((*key).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let Some(object) = entry.as_object_mut() else {
            return;
        };
        target = object;
    }
    target.insert((*leaf).to_string(), value);
}

/// The allowlisted settings of `document`, nested as in the document, keeping only values that
/// pass their check.
pub fn allowlisted_settings(
    document: &Value,
    preferences: &[AgentPreference],
) -> Map<String, Value> {
    let mut kept = Map::new();
    for preference in preferences {
        let PreferenceLocation::Setting(path) = preference.location else {
            continue;
        };
        if let Some(value) =
            value_at(document, path).and_then(|value| checked_setting(preference.value_type, value))
        {
            insert_at(&mut kept, path, value);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preferences_name_each_location_once() {
        for (index, preference) in CLAUDE_PREFERENCES.iter().enumerate() {
            assert!(
                CLAUDE_PREFERENCES[index + 1..]
                    .iter()
                    .all(|other| other.location != preference.location),
                "{:?}",
                preference.location
            );
        }
    }

    #[test]
    fn settings_keep_documented_types_and_bounds_only() {
        let language = CLAUDE_PREFERENCES[0].value_type;
        assert_eq!(
            checked_setting(language, &json!("Spanish")),
            Some(json!("Spanish"))
        );
        assert_eq!(checked_setting(language, &json!("a\nb")), None);
        assert_eq!(checked_setting(language, &json!("  ")), None);
        assert_eq!(checked_setting(language, &json!("x".repeat(65))), None);
        assert_eq!(
            checked_setting(ATTRIBUTION_TEXT, &json!("")),
            Some(json!(""))
        );
        assert_eq!(
            checked_setting(ATTRIBUTION_TEXT, &json!("Line\n\nTrailer")),
            Some(json!("Line\n\nTrailer"))
        );
        assert_eq!(checked_setting(ATTRIBUTION_TEXT, &json!("a\0b")), None);
        assert_eq!(
            checked_setting(PreferenceType::Boolean, &json!("true")),
            None
        );
    }

    #[test]
    fn variables_keep_values_of_their_type_only() {
        assert!(checked_variable(PreferenceType::Switch, "1"));
        assert!(!checked_variable(PreferenceType::Switch, "1; rm"));
        assert!(checked_variable(PreferenceType::Count, "8000"));
        assert!(!checked_variable(PreferenceType::Count, "-5"));
        assert!(checked_variable(PreferenceType::Percentage, "100"));
        assert!(!checked_variable(PreferenceType::Percentage, "0"));
        assert!(!checked_variable(PreferenceType::Count, ""));
    }

    #[test]
    fn allowlisted_settings_skip_other_keys_and_wrong_types() {
        let document = json!({
            "alwaysThinkingEnabled": true,
            "showThinkingSummaries": "yes",
            "attribution": { "commit": "", "other": "x" },
            "permissions": { "allow": ["Bash(*)"] },
        });
        assert_eq!(
            Value::Object(allowlisted_settings(&document, CLAUDE_PREFERENCES)),
            json!({ "alwaysThinkingEnabled": true, "attribution": { "commit": "" } })
        );
    }
}
