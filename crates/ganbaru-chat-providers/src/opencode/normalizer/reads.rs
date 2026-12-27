//! The paths of `read` calls in an organizational session.
//!
//! A `read` request names its path only in a shortened form, while the tool part of the same call
//! holds the path the tool opens. The part normally arrives first. A request without a known path
//! waits here as unresolved: the driver fetches the message once, and a part that still has no
//! input there resolves the request when it is updated.

use super::*;

/// One tool call: the message that holds its part and the call ID in that message.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct OpenCodeToolCall {
    pub message_id: String,
    pub call_id: String,
}

/// A `read` request whose path is not known yet.
#[derive(Clone, Debug)]
pub(super) struct OpenCodeUnresolvedRead {
    request_id: ProviderRequestId,
    call: OpenCodeToolCall,
    stage: ReadLookupStage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReadLookupStage {
    /// The driver has to fetch the message.
    LookupNeeded,
    /// The message was fetched, or its fetch runs, and an update of the part can still resolve
    /// the request.
    AwaitingPart,
}

/// What a fetched message says about the path of a `read` call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OpenCodeReadLookup {
    Path(String),
    /// The call exists and OpenCode has not filled in its input yet.
    InputPending,
    /// The message cannot be read or never names a path for the call.
    Unavailable,
}

impl OpenCodeReadLookup {
    /// Reads the path of `call` from a fetched message.
    pub fn from_message(message: &Value, call: &OpenCodeToolCall) -> Self {
        let part = message
            .get("parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .find(|part| {
                text(part, "type") == Some("tool")
                    && text(part, "callID") == Some(call.call_id.as_str())
            });
        let Some(part) = part else {
            return Self::Unavailable;
        };
        if let Some(path) = read_input_path(part) {
            return Self::Path(path.to_string());
        }
        let pending = text(part, "tool") == Some(READ_TOOL)
            && part
                .get("state")
                .and_then(Value::as_object)
                .and_then(|state| text(state, "status"))
                == Some("pending");
        if pending {
            Self::InputPending
        } else {
            Self::Unavailable
        }
    }
}

const READ_TOOL: &str = "read";

/// The path in the input of a `read` tool part, exactly as the model wrote it.
fn read_input_path(part: &Map<String, Value>) -> Option<&str> {
    if text(part, "tool") != Some(READ_TOOL) {
        return None;
    }
    part.get("state")?.get("input")?.get("filePath")?.as_str()
}

/// The tool call a permission request belongs to.
pub(super) fn requested_call(properties: &Map<String, Value>) -> Option<OpenCodeToolCall> {
    let tool = properties.get("tool").and_then(Value::as_object)?;
    let message_id = text(tool, "messageID")?;
    let call_id = text(tool, "callID")?;
    validate_identifier(message_id, "message ID").ok()?;
    validate_identifier(call_id, "tool call ID").ok()?;
    Some(OpenCodeToolCall {
        message_id: message_id.to_string(),
        call_id: call_id.to_string(),
    })
}

impl OpenCodeRouteState {
    /// Keeps the path of a running `read` call for its request, answers a request that waited for
    /// it, and forgets the path when the call ends.
    pub(super) fn observe_read_part(&mut self, part: &Map<String, Value>) {
        if self.organizational.is_none() {
            return;
        }
        let (Some(message_id), Some(call_id)) = (text(part, "messageID"), text(part, "callID"))
        else {
            return;
        };
        let call = OpenCodeToolCall {
            message_id: message_id.to_string(),
            call_id: call_id.to_string(),
        };
        let ended = part
            .get("state")
            .and_then(|state| state.get("status"))
            .and_then(Value::as_str)
            .is_some_and(|status| matches!(status, "completed" | "error"));
        if ended {
            self.read_paths.remove(&call);
            self.unresolved_reads.retain(|read| read.call != call);
            return;
        }
        let Some(path) = read_input_path(part) else {
            return;
        };
        self.read_paths.insert(call.clone(), path.to_string());
        let waiting = self
            .unresolved_reads
            .iter()
            .filter(|read| read.call == call)
            .map(|read| read.request_id.clone())
            .collect::<Vec<_>>();
        for request_id in waiting {
            self.resolve_read(&request_id, OpenCodeReadLookup::Path(path.to_string()));
        }
    }

    /// Registers a `read` request whose path is not known yet.
    pub(super) fn await_read_path(
        &mut self,
        request_id: ProviderRequestId,
        call: OpenCodeToolCall,
    ) {
        self.forget_unresolved_read(&request_id);
        self.unresolved_reads.push(OpenCodeUnresolvedRead {
            request_id,
            call,
            stage: ReadLookupStage::LookupNeeded,
        });
    }

    /// Drops an unresolved request and reports whether it was one.
    pub(super) fn forget_unresolved_read(&mut self, request_id: &ProviderRequestId) -> bool {
        let before = self.unresolved_reads.len();
        self.unresolved_reads
            .retain(|read| &read.request_id != request_id);
        self.unresolved_reads.len() != before
    }

    /// The `read` requests whose message the driver has to fetch, in arrival order. Each one is
    /// returned once.
    pub fn take_read_lookups(&mut self) -> Vec<(ProviderRequestId, OpenCodeToolCall)> {
        self.unresolved_reads
            .iter_mut()
            .filter(|read| read.stage == ReadLookupStage::LookupNeeded)
            .map(|read| {
                read.stage = ReadLookupStage::AwaitingPart;
                (read.request_id.clone(), read.call.clone())
            })
            .collect()
    }

    /// Answers an unresolved `read` request with what its message says. A call whose input is
    /// still pending keeps waiting for the update of its part.
    pub fn resolve_read(&mut self, request_id: &ProviderRequestId, lookup: OpenCodeReadLookup) {
        if lookup == OpenCodeReadLookup::InputPending || !self.forget_unresolved_read(request_id) {
            return;
        }
        let path = match lookup {
            OpenCodeReadLookup::Path(path) => Some(path),
            OpenCodeReadLookup::InputPending | OpenCodeReadLookup::Unavailable => None,
        };
        let allowed = self.organizational.as_ref().is_some_and(|policy| {
            policy.route(
                OpenCodePermissionRequest {
                    permission: READ_TOOL,
                    patterns: &[],
                    metadata: None,
                    read_path: path.as_deref(),
                },
                self.modes,
            ) == OpenCodePermissionRoute::Allow
        });
        self.answer_without_asking(request_id.clone(), allowed);
    }

    /// Queues the answer of a request that never reaches the person.
    pub(super) fn answer_without_asking(&mut self, request_id: ProviderRequestId, allowed: bool) {
        self.auto_answered_permissions
            .insert(request_id.as_str().to_string());
        if allowed {
            self.auto_allow_queue.push(request_id);
        } else {
            self.auto_reject_queue.push(request_id);
        }
    }

    /// Whether the session already handles a permission request, so another report of it is a
    /// repetition.
    pub(super) fn handles_permission(&self, request_id: &ProviderRequestId) -> bool {
        self.has_permission(request_id)
            || self.auto_answered_permissions.contains(request_id.as_str())
            || self
                .unresolved_reads
                .iter()
                .any(|read| &read.request_id == request_id)
    }
}
