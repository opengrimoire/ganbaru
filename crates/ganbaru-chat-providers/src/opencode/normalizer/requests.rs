use super::reads::requested_call;
use super::value::*;
use super::*;

/// The ID of a permission request record.
pub(super) fn permission_request_id(
    properties: &Map<String, Value>,
) -> ChatResult<ProviderRequestId> {
    let id = identifier(properties, "id", "permission ID")?;
    ProviderRequestId::new(id.to_string()).map_err(|_| protocol_error("permission ID"))
}

/// The whole command of a shell request, or none when the request does not carry it. The patterns
/// that OpenCode derives from a command can leave out part of it.
fn command_subject(
    permission: &str,
    metadata: Option<&Map<String, Value>>,
) -> Option<ApprovalSubject> {
    let command = metadata
        .filter(|_| permission == "bash")
        .and_then(|metadata| text(metadata, "command"))
        .filter(|command| !command.trim().is_empty())?;
    let (text, truncated) = bounded_subject(command);
    Some(ApprovalSubject {
        kind: ApprovalSubjectKind::Command,
        text,
        location: None,
        truncated,
    })
}

impl OpenCodeEventNormalizer {
    pub(super) fn permission_asked(
        &self,
        state: &mut OpenCodeRouteState,
        properties: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let request_id = permission_request_id(properties)?;
        let id = request_id.as_str();
        let permission =
            text(properties, "permission").ok_or_else(|| protocol_error("permission kind"))?;
        let patterns = properties
            .get("patterns")
            .and_then(Value::as_array)
            .ok_or_else(|| protocol_error("permission patterns"))?;
        if patterns.len() > MAX_SAFE_COLLECTION_ITEMS
            || patterns.iter().any(|value| value.as_str().is_none())
        {
            return Err(protocol_error("permission patterns"));
        }
        let requested_patterns = patterns
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>();
        let organizational = state.organizational.is_some();
        let metadata = properties.get("metadata").and_then(Value::as_object);
        if let Some(policy) = state.organizational.as_ref() {
            let call = (permission == "read")
                .then(|| requested_call(properties))
                .flatten();
            let read_path = call.as_ref().and_then(|call| state.read_paths.get(call));
            if let (Some(call), None) = (&call, read_path) {
                let call = call.clone();
                state.await_read_path(request_id, call);
                return Ok(Vec::new());
            }
            let route = policy.route(
                OpenCodePermissionRequest {
                    permission,
                    patterns: &requested_patterns,
                    metadata,
                    read_path: read_path.map(String::as_str),
                },
                state.modes,
            );
            match route {
                OpenCodePermissionRoute::Ask => {}
                OpenCodePermissionRoute::Allow | OpenCodePermissionRoute::Reject => {
                    let allowed = route == OpenCodePermissionRoute::Allow;
                    state.answer_without_asking(request_id, allowed);
                    return Ok(Vec::new());
                }
            }
        }
        let mut decisions = vec![
            ApprovalDecisionOption {
                id: "once".to_string(),
                label: "Allow once".to_string(),
                decision_kind: ApprovalDecisionKind::AllowOnce,
                description: None,
            },
            ApprovalDecisionOption {
                id: "reject".to_string(),
                label: "Deny".to_string(),
                decision_kind: ApprovalDecisionKind::Deny,
                description: None,
            },
        ];
        let session_grants = if organizational {
            Vec::new()
        } else {
            always_grants(permission, properties.get("always"))
        };
        if !session_grants.is_empty() {
            decisions.insert(
                1,
                ApprovalDecisionOption {
                    id: "always".to_string(),
                    label: "Allow for session".to_string(),
                    decision_kind: ApprovalDecisionKind::AllowSession,
                    description: None,
                },
            );
        }
        let detail = patterns
            .iter()
            .filter_map(Value::as_str)
            .map(|value| bounded_text(value, 4096))
            .collect::<Vec<_>>()
            .join("\n");
        let covered =
            !organizational && state.session_rules.covers(permission, &requested_patterns);
        state.pending_permissions.insert(
            id.to_string(),
            OpenCodePendingPermission {
                permission: permission.to_string(),
                patterns: requested_patterns,
                always: session_grants
                    .iter()
                    .filter_map(|grant| match grant {
                        SessionPermissionGrant::AllowRule { rule_content, .. } => {
                            rule_content.clone()
                        }
                        _ => None,
                    })
                    .collect(),
            },
        );
        let mut events = vec![self.event_with_request(
            state,
            "permission.asked",
            None,
            None,
            Some(request_id.clone()),
            CanonicalEvent::RequestOpened(RequestOpenedEvent {
                request_id: request_id.clone(),
                kind: request_kind(permission),
                title: format!("OpenCode requested {permission}"),
                detail: (!detail.is_empty()).then_some(detail),
                allowed_decisions: decisions,
                safe_payload: safe_shape(&Value::Object(properties.clone())),
                subject: command_subject(permission, metadata),
                session_grants,
            }),
        )?];
        if covered {
            state.auto_answered_permissions.insert(id.to_string());
            state.auto_answer_queue.push(request_id.clone());
            events.push(self.event_with_request(
                state,
                "permission.session_rule",
                None,
                None,
                Some(request_id.clone()),
                CanonicalEvent::RequestResolved(RequestResolvedEvent {
                    request_id,
                    state: RequestResolutionState::Resolved,
                    decision: Some(ApprovalDecision {
                        kind: ApprovalDecisionKind::AllowOnce,
                        provider_option_id: Some(SESSION_RULE_OPTION_ID.to_string()),
                        updated_tool_input: None,
                    }),
                }),
            )?);
        }
        Ok(events)
    }

    pub(super) fn permission_replied(
        &self,
        state: &mut OpenCodeRouteState,
        properties: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let id = identifier(properties, "requestID", "permission reply ID")?;
        let request_id = ProviderRequestId::new(id.to_string())
            .map_err(|_| protocol_error("permission reply ID"))?;
        state.pending_permissions.remove(id);
        let unresolved = state.forget_unresolved_read(&request_id);
        if state.auto_answered_permissions.remove(id) || unresolved {
            return Ok(Vec::new());
        }
        let reply = text(properties, "reply").ok_or_else(|| protocol_error("permission reply"))?;
        let session_approved = state.session_approved_permissions.remove(id);
        let decision_kind = match reply {
            "once" if session_approved => ApprovalDecisionKind::AllowSession,
            "once" => ApprovalDecisionKind::AllowOnce,
            "always" => ApprovalDecisionKind::AllowSession,
            "reject" => ApprovalDecisionKind::Deny,
            _ => return Err(protocol_error("permission reply")),
        };
        Ok(vec![self.event_with_request(
            state,
            "permission.replied",
            None,
            None,
            Some(request_id.clone()),
            CanonicalEvent::RequestResolved(RequestResolvedEvent {
                request_id,
                state: RequestResolutionState::Resolved,
                decision: Some(ApprovalDecision {
                    kind: decision_kind,
                    provider_option_id: Some(reply.to_string()),
                    updated_tool_input: None,
                }),
            }),
        )?])
    }

    pub(super) fn question_asked(
        &self,
        state: &mut OpenCodeRouteState,
        properties: &Map<String, Value>,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let id = identifier(properties, "id", "question request ID")?;
        let questions = properties
            .get("questions")
            .and_then(Value::as_array)
            .ok_or_else(|| protocol_error("questions"))?;
        if questions.is_empty() || questions.len() > MAX_QUESTIONS {
            return Err(protocol_error("questions"));
        }
        let mut normalized_questions = Vec::with_capacity(questions.len());
        let mut mappings = Vec::with_capacity(questions.len());
        for (index, question) in questions.iter().enumerate() {
            let question = question
                .as_object()
                .ok_or_else(|| protocol_error("question"))?;
            let prompt = text(question, "question")
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| protocol_error("question prompt"))?;
            let options = question
                .get("options")
                .and_then(Value::as_array)
                .ok_or_else(|| protocol_error("question options"))?;
            if options.len() > MAX_OPTIONS {
                return Err(protocol_error("question options"));
            }
            let mut normalized_options = Vec::with_capacity(options.len());
            let mut option_labels = Vec::with_capacity(options.len());
            for (option_index, option) in options.iter().enumerate() {
                let option = option
                    .as_object()
                    .ok_or_else(|| protocol_error("question option"))?;
                let label = text(option, "label")
                    .filter(|label| !label.trim().is_empty())
                    .ok_or_else(|| protocol_error("question option label"))?;
                option_labels.push(bounded_text(label, 512));
                normalized_options.push(UserInputOption {
                    id: format!("option-{option_index}"),
                    label: bounded_text(label, 512),
                    description: text(option, "description")
                        .map(|description| bounded_text(description, 2048)),
                });
            }
            let question_id = format!("question-{index}");
            let free_form_allowed = question
                .get("custom")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            mappings.push(OpenCodeQuestionMapping {
                id: question_id.clone(),
                option_labels,
                free_form_allowed,
            });
            normalized_questions.push(UserInputQuestion {
                id: question_id,
                header: text(question, "header").map(|header| bounded_text(header, 256)),
                question: bounded_text(prompt, 4096),
                options: normalized_options,
                multiple: question
                    .get("multiple")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                free_form_allowed,
                required: true,
            });
        }
        let request_id = ProviderRequestId::new(id.to_string())
            .map_err(|_| protocol_error("question request ID"))?;
        if state.active_turn_id.is_none() {
            // OpenCode woke itself up: no user turn owns the question, so it is shown as a
            // notice and rejected rather than opened as a request that starts work.
            state.unprompted_question_ids.insert(id.to_string());
            state.unprompted_questions.push(request_id);
            let detail = normalized_questions
                .first()
                .map(|question| question.question.clone());
            return Ok(vec![self.event(
                state,
                "question.asked",
                None,
                None,
                CanonicalEvent::RuntimeWarning(NotificationEvent {
                    code: "opencode_question_outside_turn".to_string(),
                    title: "OpenCode asked a question while no turn was running".to_string(),
                    detail,
                }),
            )?]);
        }
        state.pending_questions.insert(id.to_string(), mappings);
        Ok(vec![self.event_with_request(
            state,
            "question.asked",
            None,
            None,
            Some(request_id.clone()),
            CanonicalEvent::UserInputRequested(UserInputRequestedEvent {
                request_id,
                questions: normalized_questions,
            }),
        )?])
    }

    pub(super) fn question_replied(
        &self,
        state: &mut OpenCodeRouteState,
        properties: &Map<String, Value>,
        rejected: bool,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let id = identifier(properties, "requestID", "question reply ID")?;
        if state.unprompted_question_ids.remove(id) {
            return Ok(Vec::new());
        }
        state.pending_questions.remove(id);
        let answers = if rejected {
            Vec::new()
        } else {
            properties
                .get("answers")
                .and_then(Value::as_array)
                .ok_or_else(|| protocol_error("question answers"))?
                .iter()
                .enumerate()
                .map(|(index, answer)| {
                    let selected = answer
                        .as_array()
                        .ok_or_else(|| protocol_error("question answer"))?
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(|value| bounded_text(value, 512))
                                .ok_or_else(|| protocol_error("question answer value"))
                        })
                        .collect::<ChatResult<Vec<_>>>()?;
                    Ok(UserInputAnswer {
                        question_id: format!("question-{index}"),
                        selected_option_ids: selected,
                        free_form_text: None,
                        attachment_ids: Vec::new(),
                    })
                })
                .collect::<ChatResult<Vec<_>>>()?
        };
        let request_id = ProviderRequestId::new(id.to_string())
            .map_err(|_| protocol_error("question reply ID"))?;
        Ok(vec![self.event_with_request(
            state,
            if rejected {
                "question.rejected"
            } else {
                "question.replied"
            },
            None,
            None,
            Some(request_id.clone()),
            CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
                request_id,
                state: if rejected {
                    RequestResolutionState::Interrupted
                } else {
                    RequestResolutionState::Resolved
                },
                answers,
            }),
        )?])
    }
}

/// Session grants that the OpenCode "always" reply approves, one rule per pattern.
///
/// Returns no grants, so the prompt withholds Allow for session, when the patterns are absent,
/// empty, too many to list, or not all short strings that the prompt can show in full.
fn always_grants(permission: &str, always: Option<&Value>) -> Vec<SessionPermissionGrant> {
    let Some(patterns) = always.and_then(Value::as_array) else {
        return Vec::new();
    };
    if patterns.len() > MAX_SESSION_GRANT_PATTERNS {
        return Vec::new();
    }
    patterns
        .iter()
        .map(|pattern| {
            pattern
                .as_str()
                .filter(|pattern| pattern.len() <= MAX_SESSION_GRANT_PATTERN_BYTES)
                .map(|pattern| SessionPermissionGrant::AllowRule {
                    tool_name: permission.to_string(),
                    rule_content: Some(pattern.to_string()),
                })
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}
