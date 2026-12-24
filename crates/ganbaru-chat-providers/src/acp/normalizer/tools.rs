//! ACP tool-call and diff normalization.

use super::*;

/// The fields of a tool call that later messages about it can leave out.
const TOOL_CALL_FIELDS: [&str; 5] = ["title", "kind", "rawInput", "locations", "content"];

impl AcpRouteState {
    /// Completes the `toolCall` of a permission request with what the agent already reported
    /// about that call, because the request may name it only by its ID.
    pub(in crate::acp) fn complete_permission(&self, params: &mut Value) {
        let Some(tool) = params.get_mut("toolCall").and_then(Value::as_object_mut) else {
            return;
        };
        let Some(known) = text(tool, "toolCallId")
            .and_then(tool_call_identifier)
            .and_then(|id| self.tools.get(&id))
        else {
            return;
        };
        for (field, value) in &known.call {
            let given = tool.entry(field.clone()).or_insert(Value::Null);
            if given.is_null() {
                *given = value.clone();
            }
        }
    }
}

impl AcpEventNormalizer {
    pub(super) fn tool_update(
        &self,
        state: &mut AcpRouteState,
        update: &Map<String, Value>,
        source_type: &str,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let mut events = self.close_text_items(state)?;
        let item_id = text(update, "toolCallId")
            .and_then(tool_call_identifier)
            .ok_or_else(|| protocol_error("tool call ID"))?;
        let previous = state.tools.get(&item_id).cloned();
        let kind_name = text(update, "kind").or_else(|| {
            previous.as_ref().and_then(|previous| match previous.kind {
                CanonicalItemKind::CommandExecution => Some("execute"),
                CanonicalItemKind::FileChange => Some("edit"),
                CanonicalItemKind::WebSearch => Some("search"),
                CanonicalItemKind::Reasoning => Some("think"),
                _ => None,
            })
        });
        let kind = tool_kind(kind_name);
        let title = text(update, "title")
            .map(|value| bounded_text(value, 512))
            .or_else(|| previous.as_ref().and_then(|value| value.title.clone()));
        let status = tool_status(text(update, "status"), source_type == "tool_call");
        let detail = tool_detail(update);
        let (known_detail, mut call, mut shown) = previous
            .map(|previous| (previous.detail, previous.call, previous.shown))
            .unwrap_or_default();
        let known_detail = detail.clone().or(known_detail);
        for field in TOOL_CALL_FIELDS {
            if let Some(value) = update.get(field).filter(|value| !value.is_null()) {
                call.insert(field.to_string(), value.clone());
            }
        }
        let metadata = VersionedJson {
            schema_version: 1,
            value: json!({
                "toolKind": kind_name,
                "locations": safe_locations(update.get("locations"), &state.workspace),
                "inputShape": update.get("rawInput").map(safe_shape),
                "outputShape": update.get("rawOutput").map(safe_shape),
            }),
        };
        events.push(self.item_event(
            state,
            "session/update/tool",
            NormalizedItemInput {
                item_id: item_id.clone(),
                kind,
                status,
                title: title.clone(),
                detail_and_metadata: Some((detail, metadata)),
            },
        )?);
        for (position, content) in update
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if repeats_description(update, content)
                || repeats_command(known_detail.as_deref(), content)
            {
                continue;
            }
            let unseen = unseen_content(&mut shown, position, content);
            if let Some(event) = unseen
                .map(|content| self.tool_content(state, &item_id, kind, &content))
                .transpose()?
                .flatten()
            {
                events.push(event);
            }
        }
        let open = !matches!(status, ActivityStatus::Completed | ActivityStatus::Failed);
        if !open {
            call = Map::new();
            shown = Vec::new();
        }
        state.tools.insert(
            item_id,
            ToolState {
                kind,
                title,
                open,
                detail: known_detail,
                call,
                shown,
            },
        );
        Ok(events)
    }

    /// Completes every tool item still open as interrupted, in tool call ID order, so no tool
    /// item outlives its turn.
    pub(super) fn interrupt_open_tools(
        &self,
        state: &mut AcpRouteState,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let mut open = state
            .tools
            .drain()
            .filter(|(_, tool)| tool.open)
            .collect::<Vec<_>>();
        open.sort_by(|(left, _), (right, _)| left.cmp(right));
        open.into_iter()
            .map(|(item_id, tool)| {
                self.item_event(
                    state,
                    "session/update/tool_interrupted",
                    NormalizedItemInput {
                        item_id,
                        kind: tool.kind,
                        status: ActivityStatus::Interrupted,
                        title: tool.title,
                        detail_and_metadata: None,
                    },
                )
            })
            .collect()
    }

    fn tool_content(
        &self,
        state: &AcpRouteState,
        item_id: &str,
        kind: CanonicalItemKind,
        content: &Value,
    ) -> ChatResult<Option<CanonicalRuntimeEvent>> {
        let object = match content.as_object() {
            Some(object) => object,
            None => return Ok(None),
        };
        match text(object, "type").unwrap_or("unknown") {
            "content" => {
                let nested = object.get("content").and_then(Value::as_object);
                let delta = nested
                    .filter(|nested| text(nested, "type") == Some("text"))
                    .and_then(|nested| text(nested, "text"));
                Ok(delta
                    .map(|delta| {
                        self.event(
                            state,
                            "session/update/tool_content",
                            ProviderItemId::new(item_id.to_string()).ok(),
                            None,
                            CanonicalEvent::ContentDelta(ContentDeltaEvent {
                                item_id: item_id.to_string(),
                                stream_kind: if kind == CanonicalItemKind::FileChange {
                                    ContentStreamKind::FileChangeOutput
                                } else {
                                    ContentStreamKind::CommandOutput
                                },
                                content_index: 0,
                                delta: bounded_text(delta, MAX_PROTOCOL_TEXT_BYTES),
                            }),
                        )
                    })
                    .transpose()?)
            }
            "diff" => {
                let path =
                    text(object, "path").and_then(|path| relative_path(&state.workspace, path));
                Ok(path
                    .map(|relative_path| {
                        self.event(
                            state,
                            "session/update/diff",
                            ProviderItemId::new(item_id.to_string()).ok(),
                            None,
                            CanonicalEvent::DiffUpdated(DiffUpdatedEvent {
                                source: format!("{}-acp", self.provider_family_id),
                                files: vec![ChangedFileSummary {
                                    relative_path,
                                    previous_relative_path: None,
                                    additions: None,
                                    deletions: None,
                                    binary: false,
                                    // ACP leaves the old text out for a new file.
                                    status:
                                        if object.get("oldText").is_some_and(Value::is_string) {
                                            "modified"
                                        } else {
                                            "added"
                                        }
                                        .to_string(),
                                }],
                                provider_diff: diff_text(object),
                            }),
                        )
                    })
                    .transpose()?)
            }
            unknown => Ok(Some(self.event(
                state,
                "session/update/tool_content_unknown",
                ProviderItemId::new(item_id.to_string()).ok(),
                None,
                CanonicalEvent::Unknown(UnknownEvent {
                    source_type: format!("acp/tool_content/{unknown}"),
                    summary: format!(
                        "{} emitted an unsupported ACP tool content block",
                        self.provider_display_name
                    ),
                    safe_payload: Some(safe_shape(content)),
                }),
            )?)),
        }
    }
}

fn tool_kind(kind: Option<&str>) -> CanonicalItemKind {
    match kind {
        Some("execute") => CanonicalItemKind::CommandExecution,
        Some("edit" | "delete" | "move") => CanonicalItemKind::FileChange,
        Some("search" | "fetch") => CanonicalItemKind::WebSearch,
        Some("think") => CanonicalItemKind::Reasoning,
        _ => CanonicalItemKind::DynamicToolCall,
    }
}

fn tool_status(status: Option<&str>, initial: bool) -> ActivityStatus {
    match status {
        Some("completed") => ActivityStatus::Completed,
        Some("failed") => ActivityStatus::Failed,
        Some("in_progress" | "inProgress") => ActivityStatus::Active,
        Some("pending") | None if initial => ActivityStatus::Pending,
        _ => ActivityStatus::Active,
    }
}

/// What a tool works on, as its own input names it: the command, else the path.
pub(in crate::acp) fn tool_detail(tool: &Map<String, Value>) -> Option<String> {
    let input = tool.get("rawInput")?.as_object()?;
    ["command", "CommandLine", "path", "Path", "file_path"]
        .into_iter()
        .find_map(|key| input.get(key).and_then(Value::as_str))
        .map(|value| bounded_text(value, MAX_PROTOCOL_TEXT_BYTES))
}

/// Whether `content` only restates the description in the tool's own input.
///
/// Grok sends it as content before the command runs, where it would read as command output.
fn repeats_description(update: &Map<String, Value>, content: &Value) -> bool {
    let description = update
        .get("rawInput")
        .and_then(|input| input.get("description"))
        .and_then(Value::as_str);
    description.is_some()
        && leaves_tool_open(update)
        && content.pointer("/content/text").and_then(Value::as_str) == description
}

/// Whether `content` only restates the call's `detail` in a code block.
fn repeats_command(detail: Option<&str>, content: &Value) -> bool {
    let fenced = content
        .pointer("/content/text")
        .and_then(Value::as_str)
        .and_then(|text| text.strip_prefix("```")?.strip_suffix("```"))
        .and_then(|block| block.split_once('\n'))
        .map(|(_language, body)| body.trim());
    fenced.is_some() && fenced == detail.map(str::trim)
}

/// The part of `content` not emitted yet, recorded in `shown`.
///
/// An update replaces the whole content of its call, so an agent repeats the earlier output with
/// every addition.
fn unseen_content(shown: &mut Vec<String>, position: usize, content: &Value) -> Option<Value> {
    let Some(text) = content.pointer("/content/text").and_then(Value::as_str) else {
        return Some(content.clone());
    };
    if shown.len() <= position {
        shown.resize(position + 1, String::new());
    }
    let seen = std::mem::replace(&mut shown[position], text.to_string());
    let added = text.strip_prefix(seen.as_str()).unwrap_or(text);
    if added.is_empty() {
        return None;
    }
    let mut content = content.clone();
    content["content"]["text"] = Value::from(added);
    Some(content)
}

/// Whether the update leaves its tool call running, so it carries no final output.
fn leaves_tool_open(update: &Map<String, Value>) -> bool {
    !matches!(text(update, "status"), Some("completed" | "failed"))
}

fn safe_locations(value: Option<&Value>, workspace: &Path) -> Vec<Value> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|location| {
            let object = location.as_object()?;
            let path = text(object, "path").and_then(|path| relative_path(workspace, path))?;
            Some(json!({ "relativePath": path, "line": object.get("line") }))
        })
        .take(128)
        .collect()
}

fn relative_path(workspace: &Path, value: &str) -> Option<String> {
    let path = Path::new(value);
    let relative = if path.is_absolute() {
        path.strip_prefix(workspace).ok()?
    } else {
        path
    };
    if relative.components().any(|component| {
        matches!(
            component,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return None;
    }
    Some(relative.to_string_lossy().replace('\\', "/"))
}

fn diff_text(object: &Map<String, Value>) -> Option<String> {
    let old = object
        .get("oldText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let new = object
        .get("newText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if old.is_empty() && new.is_empty() {
        None
    } else {
        Some(bounded_text(
            &format!("Old:\n{old}\nNew:\n{new}"),
            MAX_PROTOCOL_TEXT_BYTES,
        ))
    }
}
