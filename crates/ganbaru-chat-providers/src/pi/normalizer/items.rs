//! Answers of the model, tool calls, compactions, and token usage.

use super::super::route::{PiContentBlock, PiOpenTool};
use super::*;
use crate::workspace_paths::path_is_in_workspace;
use std::path::Path;

const MAX_TITLE_BYTES: usize = 1_024;
/// The most parts of one answer that are read.
const MAX_CONTENT_BLOCKS: u64 = 4_096;

/// What a step did to a part of the model's answer.
enum BlockStep<'a> {
    Delta(&'a str),
    /// The whole text of the part, which ends it.
    End(&'a str),
}

impl PiNormalizer {
    /// Starts the next answer of the model. A part that the one before left open ends here.
    pub(super) fn begin_message(
        &self,
        turn: &mut PiActiveTurn,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let events = self.close_blocks(turn, "message_start", ActivityStatus::Interrupted)?;
        turn.blocks.clear();
        turn.begin_message();
        Ok(events)
    }

    pub(super) fn close_blocks(
        &self,
        turn: &PiActiveTurn,
        source: &str,
        status: ActivityStatus,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        turn.blocks
            .values()
            .filter(|block| !block.completed)
            .map(|block| self.block_event(turn, source, block, status))
            .collect()
    }

    pub(super) fn message_update(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let Some(turn) = state.turn.as_mut() else {
            return Ok(Vec::new());
        };
        let update = message
            .get("assistantMessageEvent")
            .and_then(Value::as_object)
            .ok_or_else(|| protocol_error("message update"))?;
        let (kind, step) = match text(update, "type") {
            Some("text_delta") => (
                PiBlockKind::Text,
                text(update, "delta").map(BlockStep::Delta),
            ),
            Some("text_end") => (
                PiBlockKind::Text,
                text(update, "content").map(BlockStep::End),
            ),
            Some("thinking_delta") => (
                PiBlockKind::Thinking,
                text(update, "delta").map(BlockStep::Delta),
            ),
            Some("thinking_end") => (
                PiBlockKind::Thinking,
                text(update, "content").map(BlockStep::End),
            ),
            _ => return Ok(Vec::new()),
        };
        let (Some(step), Some(index)) = (step, update.get("contentIndex").and_then(Value::as_u64))
        else {
            return Err(protocol_error("message update"));
        };
        self.block_step(turn, "message_update", index, kind, step)
    }

    /// Reads the finished answer, which is authoritative: it completes every part that did not
    /// stream to its end.
    pub(super) fn message_end(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        if !is_assistant(message) {
            return Ok(Vec::new());
        }
        let answer = message
            .get("message")
            .and_then(Value::as_object)
            .ok_or_else(|| protocol_error("message"))?;
        let mut events = Vec::new();
        if let Some(turn) = state.turn.as_mut() {
            turn.last_failure = (text(answer, "stopReason") == Some("error"))
                .then(|| failure_text(text(answer, "errorMessage")));
            let content = answer.get("content").and_then(Value::as_array);
            for (index, block) in (0_u64..).zip(content.into_iter().flatten()) {
                let Some(block) = block.as_object() else {
                    continue;
                };
                let (kind, content) = match text(block, "type") {
                    Some("text") => (PiBlockKind::Text, text(block, "text")),
                    Some("thinking") => (PiBlockKind::Thinking, text(block, "thinking")),
                    _ => continue,
                };
                if let Some(content) = content {
                    events.extend(self.block_step(
                        turn,
                        "message_end",
                        index,
                        kind,
                        BlockStep::End(content),
                    )?);
                }
            }
        }
        if let Some(usage) = usage_of(answer, state.model.context_limit) {
            events.push(self.event(
                state.turn_id(),
                "message_end",
                CanonicalEvent::ThreadUsageUpdated(usage),
            )?);
        }
        Ok(events)
    }

    fn block_step(
        &self,
        turn: &mut PiActiveTurn,
        source: &str,
        index: u64,
        kind: PiBlockKind,
        step: BlockStep<'_>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        if index >= MAX_CONTENT_BLOCKS {
            return Err(protocol_error("message content"));
        }
        let mut block = turn
            .blocks
            .get(&index)
            .cloned()
            .unwrap_or_else(|| PiContentBlock {
                item_id: turn.block_item_id(index),
                kind,
                emitted: 0,
                completed: false,
            });
        if block.completed {
            return Ok(Vec::new());
        }
        let (added, ends) = match step {
            BlockStep::Delta(delta) => (delta, false),
            // Only what did not stream is passed on.
            BlockStep::End(content) => (content.get(block.emitted..).unwrap_or_default(), true),
        };
        let mut events = Vec::new();
        if !added.is_empty() {
            if block.emitted == 0 {
                events.push(self.block_event(turn, source, &block, ActivityStatus::Active)?);
            }
            let room = MAX_TEXT_BYTES.saturating_sub(block.emitted);
            let delta = bounded_text(added, room.min(added.len()));
            if !delta.is_empty() {
                events.push(self.event(
                    Some(&turn.turn_id),
                    source,
                    CanonicalEvent::ContentDelta(ContentDeltaEvent {
                        item_id: block.item_id.clone(),
                        stream_kind: stream_of(block.kind).1,
                        content_index: 0,
                        delta,
                    }),
                )?);
            }
            block.emitted += added.len();
        }
        if ends {
            block.completed = true;
            if block.emitted > 0 {
                events.push(self.block_event(turn, source, &block, ActivityStatus::Completed)?);
            }
        }
        if block.emitted > 0 || ends {
            turn.blocks.insert(index, block);
        }
        Ok(events)
    }

    fn block_event(
        &self,
        turn: &PiActiveTurn,
        source: &str,
        block: &PiContentBlock,
        status: ActivityStatus,
    ) -> ChatResult<CanonicalRuntimeEvent> {
        self.item(
            turn,
            source,
            ItemLifecycleEvent {
                item_id: block.item_id.clone(),
                kind: stream_of(block.kind).0,
                status,
                title: None,
                detail: None,
                safe_metadata: None,
            },
        )
    }

    /// A message of an extension's command, which answers a prompt without the model.
    pub(super) fn command_message(
        &self,
        turn: &mut PiActiveTurn,
        message: &str,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let block = PiContentBlock {
            item_id: turn.next_item_id("notice"),
            kind: PiBlockKind::Text,
            emitted: message.len(),
            completed: true,
        };
        Ok(vec![
            self.block_event(turn, "notify", &block, ActivityStatus::Active)?,
            self.event(
                Some(&turn.turn_id),
                "notify",
                CanonicalEvent::ContentDelta(ContentDeltaEvent {
                    item_id: block.item_id.clone(),
                    stream_kind: ContentStreamKind::AssistantText,
                    content_index: 0,
                    delta: bounded_text(message, MAX_TEXT_BYTES),
                }),
            )?,
            self.block_event(turn, "notify", &block, ActivityStatus::Completed)?,
        ])
    }

    pub(super) fn tool_started(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let (Some(call_id), Some(tool_name)) =
            (text(message, "toolCallId"), text(message, "toolName"))
        else {
            return Err(protocol_error("tool call"));
        };
        let Some(turn) = state.turn.as_mut() else {
            return Ok(Vec::new());
        };
        let tool = PiOpenTool {
            item_id: turn.next_item_id("tool"),
            tool_name: bounded_text(tool_name, 256),
            input: message.get("args").cloned().unwrap_or(Value::Null),
        };
        let event = self.item(
            turn,
            "tool_execution_start",
            tool_item(&tool, ActivityStatus::Active, None, Map::new()),
        )?;
        turn.tools.insert(call_id.to_string(), tool);
        Ok(vec![event])
    }

    pub(super) fn tool_ended(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let workspace = state.policy.workspace().to_path_buf();
        let Some(turn) = state.turn.as_mut() else {
            return Ok(Vec::new());
        };
        let Some(tool) = text(message, "toolCallId").and_then(|id| turn.tools.remove(id)) else {
            return Ok(Vec::new());
        };
        let failed = message.get("isError").and_then(Value::as_bool) == Some(true);
        let status = match (failed, turn.interrupted) {
            (false, _) => ActivityStatus::Completed,
            (true, true) => ActivityStatus::Interrupted,
            (true, false) => ActivityStatus::Failed,
        };
        if !failed
            && matches!(tool.tool_name.as_str(), "edit" | "write")
            && let Some(path) = tool.input.get("path").and_then(Value::as_str)
            && let Some(path) = workspace_relative(path, &workspace)
        {
            turn.changed_files.insert(path);
        }
        let result = message.get("result").and_then(Value::as_object);
        let mut facts = Map::new();
        if let Some(code) = result
            .and_then(|result| result.get("structuredContent"))
            .and_then(|content| content.get("exit_code"))
            .and_then(Value::as_i64)
        {
            facts.insert("exitCode".to_string(), json!(code));
        }
        if let Some(duration) = message.get("durationMs").and_then(Value::as_u64) {
            facts.insert("durationMs".to_string(), json!(duration));
        }
        Ok(vec![self.item(
            turn,
            "tool_execution_end",
            tool_item(&tool, status, result.and_then(result_text), facts),
        )?])
    }

    pub(super) fn tool_closed(
        &self,
        turn: &PiActiveTurn,
        source: &str,
        tool: &PiOpenTool,
        status: ActivityStatus,
    ) -> ChatResult<CanonicalRuntimeEvent> {
        self.item(turn, source, tool_item(tool, status, None, Map::new()))
    }

    pub(super) fn compaction_ended(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let Some(turn) = state.turn.as_mut() else {
            return Ok(Vec::new());
        };
        if message.get("aborted").and_then(Value::as_bool) == Some(true) {
            return Ok(Vec::new());
        }
        if let Some(error) = text(message, "errorMessage") {
            // The answer to the command carries the same text and fails the turn.
            if turn.kind == PiTurnKind::Compaction {
                return Ok(Vec::new());
            }
            return Ok(vec![self.warning(
                Some(&turn.turn_id),
                "compaction_end",
                "pi_compaction_failed",
                "Pi could not compact the context",
                Some(error),
            )?]);
        }
        let item_id = turn.next_item_id("compaction");
        Ok(vec![self.item(
            turn,
            "compaction_end",
            ItemLifecycleEvent {
                item_id,
                kind: CanonicalItemKind::ContextCompaction,
                status: ActivityStatus::Completed,
                title: Some("Context compacted".to_string()),
                detail: None,
                safe_metadata: None,
            },
        )?])
    }

    fn item(
        &self,
        turn: &PiActiveTurn,
        source: &str,
        item: ItemLifecycleEvent,
    ) -> ChatResult<CanonicalRuntimeEvent> {
        let event = match item.status {
            ActivityStatus::Pending | ActivityStatus::Active => CanonicalEvent::ItemStarted(item),
            ActivityStatus::Completed | ActivityStatus::Failed | ActivityStatus::Interrupted => {
                CanonicalEvent::ItemCompleted(item)
            }
            _ => CanonicalEvent::ItemUpdated(item),
        };
        self.event(Some(&turn.turn_id), source, event)
    }
}

fn tool_item(
    tool: &PiOpenTool,
    status: ActivityStatus,
    detail: Option<String>,
    facts: Map<String, Value>,
) -> ItemLifecycleEvent {
    let (kind, subject) = match tool.tool_name.as_str() {
        "bash" | "powershell" => (CanonicalItemKind::CommandExecution, "command"),
        "edit" | "write" => (CanonicalItemKind::FileChange, "path"),
        name if name.starts_with("mcp__") => (CanonicalItemKind::McpToolCall, "path"),
        _ => (CanonicalItemKind::DynamicToolCall, "path"),
    };
    let title = tool
        .input
        .get(subject)
        .and_then(Value::as_str)
        .filter(|subject| !subject.trim().is_empty())
        .unwrap_or(&tool.tool_name);
    let mut metadata = facts;
    metadata.insert("tool".to_string(), json!(tool.tool_name));
    metadata.insert("input".to_string(), safe_shape(&tool.input).value);
    ItemLifecycleEvent {
        item_id: tool.item_id.clone(),
        kind,
        status,
        title: Some(bounded_text(title, MAX_TITLE_BYTES)),
        detail,
        safe_metadata: Some(VersionedJson {
            schema_version: 1,
            value: Value::Object(metadata),
        }),
    }
}

/// The text of a tool result.
fn result_text(result: &Map<String, Value>) -> Option<String> {
    let parts = result
        .get("content")?
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|part| text(part, "text"))
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| bounded_text(&parts.join("\n"), MAX_TEXT_BYTES))
}

/// A path inside the workspace, relative to it and with `/` between its parts.
fn workspace_relative(path: &str, workspace: &Path) -> Option<String> {
    if !path_is_in_workspace(path, workspace) {
        return None;
    }
    let absolute = workspace.join(path);
    let relative = match absolute.strip_prefix(workspace) {
        Ok(relative) => relative.to_path_buf(),
        // The path reached the workspace through a link.
        Err(_) => std::fs::canonicalize(&absolute)
            .ok()?
            .strip_prefix(workspace)
            .ok()?
            .to_path_buf(),
    };
    let parts = relative
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The tokens of one model request, unless it used none.
fn usage_of(
    answer: &Map<String, Value>,
    context_limit: Option<u64>,
) -> Option<ThreadUsageUpdatedEvent> {
    let usage = answer.get("usage")?.as_object()?;
    let count = |key: &str| usage.get(key).and_then(Value::as_u64);
    let context_tokens = count("totalTokens").filter(|total| *total > 0)?;
    Some(ThreadUsageUpdatedEvent {
        input_tokens: count("input"),
        output_tokens: count("output"),
        cached_input_tokens: count("cacheRead"),
        cache_write_input_tokens: count("cacheWrite"),
        context_tokens: Some(context_tokens),
        context_limit,
        cost: usage
            .get("cost")
            .and_then(|cost| cost.get("total"))
            .and_then(Value::as_f64)
            .filter(|amount| amount.is_finite() && *amount > 0.0)
            .map(|amount| ProviderAttributedCost {
                amount,
                currency: "USD".to_string(),
                provider_reported: true,
            }),
        count_scope: Some(UsageCountScope::Request),
    })
}
