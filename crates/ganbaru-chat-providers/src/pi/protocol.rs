//! Pi's RPC answers, checked before use: the session state, the models, the commands, and the
//! resume cursor.

use crate::event_values::{bounded_text, text};
use crate::models::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const RESUME_CURSOR_SCHEMA_VERSION: u32 = 1;
const MAX_MODELS: usize = 4_096;
const MAX_COMMANDS: usize = 512;
const MAX_COMMAND_NAME_BYTES: usize = 200;
const MAX_IDENTIFIER_BYTES: usize = 256;
/// The key of the thinking level among the options of a model.
pub(super) const EFFORT_OPTION: &str = "effort";
/// The thinking levels in Pi's order. The last two exist only for models that name them.
const THINKING_LEVELS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("minimal", "Minimal"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];
const OPTIONAL_THINKING_LEVELS: &[&str] = &["xhigh", "max"];
const DEFAULT_THINKING_LEVEL: &str = "medium";

pub(super) fn protocol_error(label: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::Protocol,
        format!("Pi sent an invalid {label}"),
        true,
    )
}

/// What `get_state` reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PiSessionState {
    pub session_id: String,
    pub model: PiCurrentModel,
    pub thinking_level: Option<String>,
    pub streaming: bool,
}

/// The model a session uses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PiCurrentModel {
    /// `provider/model`.
    pub id: String,
    pub context_limit: Option<u64>,
}

impl PiSessionState {
    pub(super) fn parse(value: &Value) -> ChatResult<Self> {
        let state = value
            .as_object()
            .ok_or_else(|| protocol_error("session state"))?;
        let session_id = text(state, "sessionId")
            .filter(|id| is_session_id(id))
            .ok_or_else(|| protocol_error("session ID"))?;
        Ok(Self {
            session_id: session_id.to_string(),
            model: PiCurrentModel::parse(state.get("model"))?,
            thinking_level: text(state, "thinkingLevel").map(str::to_string),
            streaming: is_streaming(value),
        })
    }
}

/// Whether a `get_state` answer says that the agent works.
pub(super) fn is_streaming(state: &Value) -> bool {
    state
        .get("isStreaming")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

impl PiCurrentModel {
    pub(super) fn parse(value: Option<&Value>) -> ChatResult<Self> {
        let model = value
            .and_then(Value::as_object)
            .ok_or_else(|| protocol_error("session model"))?;
        Ok(Self {
            id: model_id(model)?,
            context_limit: context_limit(model),
        })
    }
}

/// `provider/model`, where the model part may hold more slashes.
fn model_id(model: &Map<String, Value>) -> ChatResult<String> {
    let part = |key: &str| {
        text(model, key)
            .filter(|value| {
                !value.is_empty()
                    && value.len() <= MAX_IDENTIFIER_BYTES
                    && !value.chars().any(char::is_control)
            })
            .ok_or_else(|| protocol_error("model ID"))
    };
    let provider = part("provider")?;
    if provider.contains('/') {
        return Err(protocol_error("model provider"));
    }
    Ok(format!("{provider}/{}", part("id")?))
}

fn context_limit(model: &Map<String, Value>) -> Option<u64> {
    model
        .get("contextWindow")
        .and_then(Value::as_u64)
        .filter(|limit| *limit > 0)
}

/// The provider and the model that a model ID of the catalog names.
pub(super) fn split_model_id(id: &ModelId) -> ChatResult<(&str, &str)> {
    id.as_str()
        .split_once('/')
        .filter(|(provider, model)| !provider.is_empty() && !model.is_empty())
        .ok_or_else(|| ChatError::validation("modelId", "Pi model ID must be provider/model"))
}

/// The models of `get_available_models`, which lists only providers that are signed in.
pub(super) fn parse_models(value: &Value) -> ChatResult<Vec<ProviderModel>> {
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .filter(|models| models.len() <= MAX_MODELS)
        .ok_or_else(|| protocol_error("model list"))?;
    models
        .iter()
        .map(|model| {
            let model = model.as_object().ok_or_else(|| protocol_error("model"))?;
            let id = model_id(model)?;
            let mut capabilities = vec![
                ProviderCapability::FileReferences,
                ProviderCapability::Approvals,
                ProviderCapability::StructuredQuestions,
                ProviderCapability::ReasoningSummaries,
                ProviderCapability::ContextUsage,
                ProviderCapability::CostReporting,
            ];
            if accepts_images(model) {
                capabilities.push(ProviderCapability::Images);
            }
            Ok(ProviderModel {
                display_name: text(model, "name")
                    .filter(|name| !name.trim().is_empty())
                    .map_or_else(|| id.clone(), |name| bounded_text(name, 256)),
                id: ModelId::new(id).map_err(|_| protocol_error("model ID"))?,
                description: text(model, "provider").map(|provider| bounded_text(provider, 256)),
                context_limit: context_limit(model),
                availability: ModelAvailability::Available,
                capabilities,
                options: thinking_option(model).into_iter().collect(),
            })
        })
        .collect()
}

fn accepts_images(model: &Map<String, Value>) -> bool {
    model
        .get("input")
        .and_then(Value::as_array)
        .is_some_and(|kinds| kinds.iter().any(|kind| kind.as_str() == Some("image")))
}

/// The thinking levels a model offers: Pi's common levels without the ones the model hides, and
/// the highest ones only when the model names them.
fn thinking_option(model: &Map<String, Value>) -> Option<ModelOptionDefinition> {
    if model.get("reasoning").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let map = model.get("thinkingLevelMap").and_then(Value::as_object);
    let options = THINKING_LEVELS
        .iter()
        .filter(|(level, _)| {
            let entry = map.and_then(|map| map.get(*level));
            match entry {
                Some(Value::Null) => false,
                Some(Value::String(_)) => true,
                _ => !OPTIONAL_THINKING_LEVELS.contains(level),
            }
        })
        .map(|(level, label)| ModelChoiceOption {
            value: (*level).to_string(),
            label: (*label).to_string(),
            description: None,
        })
        .collect::<Vec<_>>();
    if options.len() < 2 {
        return None;
    }
    let default_value = options
        .iter()
        .find(|option| option.value == DEFAULT_THINKING_LEVEL)
        .or_else(|| options.first())
        .map(|option| option.value.clone());
    Some(ModelOptionDefinition::Choice {
        key: EFFORT_OPTION.to_string(),
        label: "Effort".to_string(),
        description: None,
        options,
        default_value,
    })
}

/// The thinking level the person chose, if any.
pub(super) fn selected_thinking_level(
    options: &[ModelOptionSelection],
) -> ChatResult<Option<&str>> {
    let Some(selection) = options.iter().find(|option| option.key == EFFORT_OPTION) else {
        return Ok(None);
    };
    match &selection.value {
        ModelOptionValue::Choice(value)
            if THINKING_LEVELS
                .iter()
                .any(|(level, _)| level == &value.as_str()) =>
        {
            Ok(Some(value))
        }
        _ => Err(ChatError::validation(
            "modelOptions",
            "Pi thinking level is invalid",
        )),
    }
}

/// A command a person can start a prompt with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PiCommand {
    pub name: String,
    pub description: Option<String>,
}

/// The commands of `get_commands` that work outside Pi's own terminal interface.
///
/// The commands that Pi itself ships as extensions manage its terminal interface.
pub(super) fn parse_commands(value: &Value) -> ChatResult<Vec<PiCommand>> {
    let commands = value
        .get("commands")
        .and_then(Value::as_array)
        .ok_or_else(|| protocol_error("command list"))?;
    Ok(commands
        .iter()
        .take(MAX_COMMANDS)
        .filter_map(Value::as_object)
        .filter(|command| {
            command
                .get("sourceInfo")
                .and_then(|info| info.get("source"))
                .and_then(Value::as_str)
                != Some("builtin")
        })
        .filter_map(|command| {
            let name = text(command, "name")?;
            (!name.is_empty()
                && name.len() <= MAX_COMMAND_NAME_BYTES
                && !name
                    .chars()
                    .any(|character| character.is_control() || character.is_whitespace()))
            .then(|| PiCommand {
                name: name.to_string(),
                description: text(command, "description")
                    .filter(|description| !description.trim().is_empty())
                    .map(|description| bounded_text(description, 1_024)),
            })
        })
        .collect())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PiResumeCursor {
    session_id: String,
}

pub(super) fn resume_cursor(session_id: &str) -> VersionedJson {
    VersionedJson {
        schema_version: RESUME_CURSOR_SCHEMA_VERSION,
        value: json!(PiResumeCursor {
            session_id: session_id.to_string(),
        }),
    }
}

/// The session a cursor names.
pub(super) fn parse_resume_cursor(cursor: &VersionedJson) -> ChatResult<String> {
    if cursor.schema_version != RESUME_CURSOR_SCHEMA_VERSION {
        return Err(ChatError::validation(
            "resumeCursor",
            "Pi resume cursor version is unsupported",
        ));
    }
    serde_json::from_value::<PiResumeCursor>(cursor.value.clone())
        .ok()
        .map(|cursor| cursor.session_id)
        .filter(|id| is_session_id(id))
        .ok_or_else(|| ChatError::validation("resumeCursor", "Pi resume cursor is invalid"))
}

/// Whether `value` can only be read as an ID where Pi also accepts the path of a session file.
pub(super) fn is_session_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}
