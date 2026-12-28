//! The mapping between the Chat behavior preferences and their `chat.behavior.*` paths.

use super::value_at;
use crate::vault::VaultConfigPatch;
use ganbaru_chat_contracts::config::ChatBehaviorPreferences;
use serde_json::Value;

/// The registry path whose keys hold the Chat behavior preferences.
const CHAT_BEHAVIOR_PREFERENCE_PATH: &str = "chat.behavior";

/// One preference patch per field of `behavior`, at `chat.behavior.<field>`.
pub(crate) fn behavior_patches(
    behavior: &ChatBehaviorPreferences,
) -> Result<Vec<VaultConfigPatch>, String> {
    let serialized =
        serde_json::to_value(behavior).map_err(|error| format!("encode Chat behavior: {error}"))?;
    let Value::Object(fields) = serialized else {
        return Err("Chat behavior is not an object".to_owned());
    };
    let base = CHAT_BEHAVIOR_PREFERENCE_PATH
        .split('.')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Ok(fields
        .into_iter()
        .map(|(field, value)| VaultConfigPatch {
            path: base.iter().cloned().chain(std::iter::once(field)).collect(),
            remove: false,
            value,
        })
        .collect())
}

/// The Chat behavior preferences held in a composed preference view. The view holds only
/// values the registry accepts, so a missing key reads as its default.
pub(crate) fn behavior_from_view(view: &Value) -> ChatBehaviorPreferences {
    value_at(view, CHAT_BEHAVIOR_PREFERENCE_PATH)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}
