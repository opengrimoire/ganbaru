//! Canonical safety-mode mappings for OpenCode permission rules.

use crate::event_values::text;
use crate::models::{
    ApprovalDecisionKind, ChatError, ChatErrorCode, ChatResult, InteractionMode,
    ProviderFolderCapability, ProviderOrganizationalScope, SafetyMode, TurnModeSnapshot,
};
use crate::workspace_paths::{
    normalize_as_text, ordinary_path_under, pattern_stays_inside, resolve_inside, slash_path,
    written_below_root,
};
use ganbaru_chat_contracts::web_fetch::fetchable_url;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::VecDeque;
use std::path::{Component, Path, PathBuf};

/// Edit targets that keep asking while workspace edits are approved
/// automatically. OpenCode applies the last matching rule, `*` spans path
/// separators, and matching folds case on Windows. Edits to repository
/// metadata can make later Git runs execute programs, so they stay reviewed.
pub const REPOSITORY_METADATA_EDIT_PATTERNS: &[&str] = &[".git", ".git/*", "*/.git", "*/.git/*"];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenCodePermissionRule {
    pub permission: String,
    pub pattern: String,
    pub action: OpenCodePermissionAction,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenCodePermissionAction {
    Allow,
    Ask,
    /// OpenCode fails the call, and a `*` deny drops the tool from the model's tool list.
    Deny,
}

/// Native permissions that read and search files. OpenCode asks for each call, and
/// [`OpenCodeOrganizationalPolicy`] answers without the person after it resolves the path.
const ORGANIZATIONAL_READ_PERMISSIONS: &[&str] = &["read", "glob", "grep", "list"];

/// Native permissions an organizational run uses without a request: its own task list and
/// questions to the person.
const ORGANIZATIONAL_FREE_PERMISSIONS: &[&str] = &["todowrite", "question"];

/// Native permissions no organizational run uses: paths outside the working directory, code
/// search, subagents, skills, language servers, and agent switches. Listed last so a later rule
/// never reopens them.
const ORGANIZATIONAL_DENIED_PERMISSIONS: &[&str] = &[
    "external_directory",
    "codesearch",
    "task",
    "skill",
    "lsp",
    "plan_enter",
    "plan_exit",
    "doom_loop",
];

/// The session rules of an organizational run, which OpenCode evaluates after the agent and
/// configuration rules so the last match here decides.
///
/// Every permission starts denied. Reads and searches ask, and so do edits in Build in a scope
/// that edits, because OpenCode compares paths as text while [`OpenCodeOrganizationalPolicy`]
/// resolves them before it answers. Repository metadata edits are denied, and the shell acts as
/// [`organizational_shell_action`] decides in a scope that runs commands. Web searches run
/// without asking, and every web fetch asks, because OpenCode fetches from this device and can
/// reach its local network. Internal host tools ask unless the launch pre-approves them; OpenCode
/// names an MCP tool `<server>_<tool>`.
pub fn organizational_rules(
    scope: ProviderOrganizationalScope,
    modes: TurnModeSnapshot,
    internal_server: &str,
    pre_approved_tools: &[String],
    commands_confined: bool,
) -> ChatResult<Vec<OpenCodePermissionRule>> {
    let shell_action = if organizational_runs_commands(scope) {
        Some(organizational_shell_action(
            modes.safety_mode,
            commands_confined,
        )?)
    } else {
        None
    };
    let mut rules = vec![rule("*", OpenCodePermissionAction::Deny)];
    rules.extend(
        ORGANIZATIONAL_READ_PERMISSIONS
            .iter()
            .map(|permission| rule(permission, OpenCodePermissionAction::Ask)),
    );
    rules.extend(
        ORGANIZATIONAL_FREE_PERMISSIONS
            .iter()
            .map(|permission| rule(permission, OpenCodePermissionAction::Allow)),
    );
    if organizational_edits(scope, modes) {
        rules.push(rule("edit", OpenCodePermissionAction::Ask));
        rules.extend(REPOSITORY_METADATA_EDIT_PATTERNS.iter().map(|pattern| {
            OpenCodePermissionRule {
                permission: "edit".to_string(),
                pattern: (*pattern).to_string(),
                action: OpenCodePermissionAction::Deny,
            }
        }));
    }
    if let Some(action) = shell_action {
        rules.push(rule("bash", action));
    }
    rules.push(rule("websearch", OpenCodePermissionAction::Allow));
    rules.push(rule("webfetch", OpenCodePermissionAction::Ask));
    let server = opencode_tool_key_part(internal_server);
    rules.push(rule(&format!("{server}_*"), OpenCodePermissionAction::Ask));
    let claude_prefix = format!("mcp__{internal_server}__");
    rules.extend(
        pre_approved_tools
            .iter()
            .filter_map(|tool| tool.strip_prefix(&claude_prefix))
            .filter(|tool| !tool.is_empty())
            .map(|tool| {
                rule(
                    &format!("{server}_{}", opencode_tool_key_part(tool)),
                    OpenCodePermissionAction::Allow,
                )
            }),
    );
    rules.extend(
        ORGANIZATIONAL_DENIED_PERMISSIONS
            .iter()
            .map(|permission| rule(permission, OpenCodePermissionAction::Deny)),
    );
    Ok(rules)
}

/// How the shell of a scope that runs commands acts under `safety_mode`.
///
/// Every command asks the person in AskForApproval. When the sandbox helper confines every
/// command, ApproveForMe (which the Work on their own access level runs) and FullAccess run
/// them without asking. Unconfined commands need AskForApproval, where each approval is the
/// boundary, and a Custom mode is never proven.
pub fn organizational_shell_action(
    safety_mode: SafetyMode,
    commands_confined: bool,
) -> ChatResult<OpenCodePermissionAction> {
    match (safety_mode, commands_confined) {
        (SafetyMode::AskForApproval, _) => Ok(OpenCodePermissionAction::Ask),
        (SafetyMode::ApproveForMe | SafetyMode::FullAccess, true) => {
            Ok(OpenCodePermissionAction::Allow)
        }
        _ => Err(organizational_permission_error()),
    }
}

/// Whether the scope loads the shell.
pub fn organizational_runs_commands(scope: ProviderOrganizationalScope) -> bool {
    matches!(
        scope,
        ProviderOrganizationalScope::Folder {
            capability: ProviderFolderCapability::Execute | ProviderFolderCapability::Publish,
        } | ProviderOrganizationalScope::Scratch
    )
}

/// Whether a Build turn in the scope may propose file edits. Plan turns never edit.
pub fn organizational_edits(scope: ProviderOrganizationalScope, modes: TurnModeSnapshot) -> bool {
    modes.interaction_mode == InteractionMode::Build
        && match scope {
            ProviderOrganizationalScope::Conversation
            | ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Read,
            } => false,
            ProviderOrganizationalScope::Folder { .. } | ProviderOrganizationalScope::Scratch => {
                true
            }
        }
}

/// OpenCode's tool key form of a server or tool name: every character outside ASCII letters,
/// digits, `_`, and `-` becomes `_`.
fn opencode_tool_key_part(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// The error of an organizational OpenCode run whose boundary cannot be proven.
pub fn organizational_permission_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "OpenCode could not prove the required organizational authority boundary",
        false,
    )
}

/// A permission request of an organizational session with the fields that name its target.
#[derive(Clone, Copy, Debug)]
pub struct OpenCodePermissionRequest<'a> {
    pub permission: &'a str,
    pub patterns: &'a [String],
    pub metadata: Option<&'a Map<String, Value>>,
    /// The path in the input of the `read` call that asks, because the request itself names the
    /// path only in a shortened form.
    pub read_path: Option<&'a str>,
}

/// How the host answers a permission request of an organizational session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenCodePermissionRoute {
    Reject,
    /// Allow this one call without asking the person.
    Allow,
    Ask,
}

/// Host-side routing of an organizational session's permission requests.
///
/// The session rules make OpenCode ask for every file tool. The policy resolves the path of each
/// call and decides whether it stays inside the working directory. A request the scope cannot need
/// is rejected before it reaches the person, and nothing grants a session-wide rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenCodeOrganizationalPolicy {
    scope: ProviderOrganizationalScope,
    internal_prefix: String,
    root: PathBuf,
}

impl OpenCodeOrganizationalPolicy {
    /// Builds the policy of a session that works in `root`, which must be canonical.
    pub fn new(scope: ProviderOrganizationalScope, internal_server: &str, root: PathBuf) -> Self {
        Self {
            scope,
            internal_prefix: format!("{}_", opencode_tool_key_part(internal_server)),
            root,
        }
    }

    /// The route of a request in a turn with `modes`.
    ///
    /// An internal host tool, a shell command in a scope that runs commands, and a web fetch of
    /// http or https URLs ask the person. A read or search inside the working directory is
    /// allowed. An edit follows [`Self::edit_route`]. Everything else is rejected, as is a file
    /// tool without a path that can be checked.
    pub fn route(
        &self,
        request: OpenCodePermissionRequest<'_>,
        modes: TurnModeSnapshot,
    ) -> OpenCodePermissionRoute {
        let OpenCodePermissionRequest {
            permission,
            patterns,
            metadata,
            read_path,
        } = request;
        if permission.len() > self.internal_prefix.len()
            && permission.starts_with(&self.internal_prefix)
        {
            return OpenCodePermissionRoute::Ask;
        }
        let path = metadata
            .and_then(|metadata| metadata.get("path"))
            .filter(|path| !path.is_null());
        // An absent search path means the working directory.
        let search_inside = || {
            path.is_none_or(|path| {
                path.as_str()
                    .is_some_and(|path| self.resolve(path).is_some())
            })
        };
        let inside = match permission {
            "bash" if organizational_runs_commands(self.scope) => {
                return OpenCodePermissionRoute::Ask;
            }
            "webfetch" if !patterns.is_empty() && patterns.iter().all(|url| fetchable_url(url)) => {
                return OpenCodePermissionRoute::Ask;
            }
            "edit" if organizational_edits(self.scope, modes) => {
                return self.edit_route(patterns, metadata);
            }
            "read" => read_path.is_some_and(|path| self.resolve(path).is_some()),
            "glob" => {
                search_inside()
                    && metadata
                        .and_then(|metadata| text(metadata, "pattern"))
                        .or_else(|| patterns.first().map(String::as_str))
                        .is_some_and(|pattern| {
                            let base = path.and_then(Value::as_str).unwrap_or(".");
                            self.glob_stays_inside(base, pattern)
                        })
            }
            "grep" => search_inside(),
            "list" => path.is_some() && search_inside(),
            _ => false,
        };
        if inside {
            OpenCodePermissionRoute::Allow
        } else {
            OpenCodePermissionRoute::Reject
        }
    }

    /// The route of an edit in a scope and turn that edit.
    ///
    /// Every target must resolve inside the working directory and outside repository metadata. An
    /// edit whose targets are all plain, visible paths is allowed. A target under a hidden name or
    /// through a link that stays inside asks the person, because hidden paths hold provider and
    /// tool configuration that can change what later runs execute.
    fn edit_route(
        &self,
        patterns: &[String],
        metadata: Option<&Map<String, Value>>,
    ) -> OpenCodePermissionRoute {
        let Some(targets) = metadata.and_then(edit_targets) else {
            return OpenCodePermissionRoute::Reject;
        };
        if patterns
            .iter()
            .any(|pattern| names_repository_metadata(pattern))
        {
            return OpenCodePermissionRoute::Reject;
        }
        let mut route = OpenCodePermissionRoute::Allow;
        for target in targets {
            let Some(resolved) = self.resolve(target) else {
                return OpenCodePermissionRoute::Reject;
            };
            let written =
                written_below_root(&self.root, &normalize_as_text(&self.root.join(target)));
            let resolved = resolved.strip_prefix(&self.root).ok();
            if [written.as_deref(), resolved]
                .into_iter()
                .flatten()
                .any(|path| names_repository_metadata(&slash_path(path)))
            {
                return OpenCodePermissionRoute::Reject;
            }
            let ordinary = written
                .as_deref()
                .and_then(Path::to_str)
                .is_some_and(|written| ordinary_path_under(&self.root, written));
            if !ordinary {
                route = OpenCodePermissionRoute::Ask;
            }
        }
        route
    }

    /// The path a tool reaches through `raw`, or none when it can leave the working directory.
    ///
    /// OpenCode applies `..` as text and the operating system applies it after links, so both
    /// readings must stay inside.
    fn resolve(&self, raw: &str) -> Option<PathBuf> {
        resolve_inside(&self.root, raw)?;
        let normalized = normalize_as_text(&self.root.join(raw));
        resolve_inside(&self.root, normalized.to_str()?)
    }

    /// Whether a file name pattern of a search in `base` stays inside the working directory. The
    /// part before the first wildcard must resolve inside.
    fn glob_stays_inside(&self, base: &str, pattern: &str) -> bool {
        const WILDCARDS: [char; 4] = ['*', '?', '[', '{'];
        let path = Path::new(pattern);
        if path.is_relative() && !pattern_stays_inside(&self.root, pattern) {
            return false;
        }
        let fixed = path
            .components()
            .take_while(|component| !component.as_os_str().to_string_lossy().contains(WILDCARDS))
            .collect::<PathBuf>();
        !path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
            && Path::new(base)
                .join(fixed)
                .to_str()
                .is_some_and(|fixed| self.resolve(fixed).is_some())
    }
}

/// Every path an edit request writes or removes, or none when one of them is missing. A patch
/// lists its files and their move targets, and the other edit tools name one path.
fn edit_targets(metadata: &Map<String, Value>) -> Option<Vec<&str>> {
    let Some(files) = metadata.get("files") else {
        return text(metadata, "filepath").map(|path| vec![path]);
    };
    let mut targets = Vec::new();
    for file in files.as_array()? {
        let file = file.as_object()?;
        targets.push(text(file, "filePath")?);
        if let Some(moved) = file.get("movePath").filter(|path| !path.is_null()) {
            targets.push(moved.as_str()?);
        }
    }
    (!targets.is_empty()).then_some(targets)
}

/// Whether a path written with `/` names repository metadata at any depth.
fn names_repository_metadata(path: &str) -> bool {
    REPOSITORY_METADATA_EDIT_PATTERNS
        .iter()
        .any(|metadata| wildcard_matches(metadata, path))
}

pub fn permission_override(mode: SafetyMode) -> Option<Vec<OpenCodePermissionRule>> {
    (mode != SafetyMode::Custom).then(|| permission_rules(mode))
}

pub fn permission_rules(mode: SafetyMode) -> Vec<OpenCodePermissionRule> {
    let broad_action = match mode {
        SafetyMode::FullAccess => OpenCodePermissionAction::Allow,
        SafetyMode::AskForApproval | SafetyMode::ApproveForMe | SafetyMode::Custom => {
            OpenCodePermissionAction::Ask
        }
    };
    let mut rules = vec![rule("*", broad_action)];
    if mode == SafetyMode::AskForApproval {
        rules.push(rule("edit", OpenCodePermissionAction::Allow));
        rules.extend(REPOSITORY_METADATA_EDIT_PATTERNS.iter().map(|pattern| {
            OpenCodePermissionRule {
                permission: "edit".to_string(),
                pattern: (*pattern).to_string(),
                action: OpenCodePermissionAction::Ask,
            }
        }));
    }
    if mode != SafetyMode::FullAccess {
        for permission in [
            "bash",
            "webfetch",
            "websearch",
            "codesearch",
            "external_directory",
            "doom_loop",
        ] {
            rules.push(rule(permission, OpenCodePermissionAction::Ask));
        }
        rules.push(rule("question", OpenCodePermissionAction::Allow));
    }
    rules
}

/// Maps a Chat approval decision to the OpenCode permission reply.
///
/// Allow for session replies `once` because OpenCode persists `always` as a project rule; the
/// driver remembers the session approval in [`OpenCodeSessionRules`] instead.
pub fn permission_reply(decision: ApprovalDecisionKind) -> &'static str {
    match decision {
        ApprovalDecisionKind::AllowOnce | ApprovalDecisionKind::AllowSession => "once",
        ApprovalDecisionKind::Deny | ApprovalDecisionKind::Cancel => "reject",
    }
}

fn rule(permission: &str, action: OpenCodePermissionAction) -> OpenCodePermissionRule {
    OpenCodePermissionRule {
        permission: permission.to_string(),
        pattern: "*".to_string(),
        action,
    }
}

/// Session approvals one live OpenCode session remembers before the oldest is dropped.
pub const MAX_OPENCODE_SESSION_RULES: usize = 64;

/// One "allow for session" approval kept in driver memory for a live session.
///
/// OpenCode stores an `always` reply as a project-wide rule that outlives the Chat session, so
/// Ganbaru replies `once` and answers later matching requests itself. A rule without a pattern
/// covers every request for its permission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenCodeSessionRule {
    pub permission: String,
    pub pattern: Option<String>,
}

/// Bounded, insertion-ordered session approvals for one live OpenCode session.
#[derive(Clone, Debug, Default)]
pub struct OpenCodeSessionRules {
    rules: VecDeque<OpenCodeSessionRule>,
}

impl OpenCodeSessionRules {
    /// Adds rules, ignoring duplicates, and returns how many of the oldest rules were dropped to
    /// stay within [`MAX_OPENCODE_SESSION_RULES`].
    pub fn grant(&mut self, rules: impl IntoIterator<Item = OpenCodeSessionRule>) -> usize {
        let mut dropped = 0;
        for rule in rules {
            if self.rules.contains(&rule) {
                continue;
            }
            self.rules.push_back(rule);
            while self.rules.len() > MAX_OPENCODE_SESSION_RULES {
                self.rules.pop_front();
                dropped += 1;
            }
        }
        dropped
    }

    /// Whether remembered approvals cover a request for `permission` over every one of
    /// `patterns`. A request without patterns is covered only by a rule without a pattern.
    pub fn covers(&self, permission: &str, patterns: &[String]) -> bool {
        let mut rules = self
            .rules
            .iter()
            .filter(|rule| rule.permission == permission);
        if patterns.is_empty() {
            return rules.any(|rule| rule.pattern.is_none());
        }
        let rules = rules.collect::<Vec<_>>();
        patterns.iter().all(|value| {
            rules.iter().any(|rule| {
                rule.pattern
                    .as_deref()
                    .is_none_or(|pattern| wildcard_matches(pattern, value))
            })
        })
    }

    /// Number of remembered rules.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.rules.len()
    }
}

/// Matches OpenCode permission wildcards: `*` spans any text including path separators, `?`
/// matches one character, and a trailing ` *` also matches the bare command. Matching folds case
/// on Windows, as OpenCode does.
pub fn wildcard_matches(pattern: &str, value: &str) -> bool {
    let pattern = fold_case(pattern);
    let value = fold_case(value);
    if let Some(prefix) = pattern.strip_suffix(" *")
        && glob_matches(prefix, &value)
    {
        return true;
    }
    glob_matches(&pattern, &value)
}

fn fold_case(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_string()
    }
}

/// Iterative glob match with single-star backtracking, linear in practice and quadratic at worst.
fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.chars().collect::<Vec<_>>();
    let value = value.chars().collect::<Vec<_>>();
    let (mut pattern_index, mut value_index) = (0, 0);
    let mut backtrack: Option<(usize, usize)> = None;
    while value_index < value.len() {
        match pattern.get(pattern_index) {
            Some('*') => {
                backtrack = Some((pattern_index, value_index));
                pattern_index += 1;
            }
            Some(&character) if character == '?' || character == value[value_index] => {
                pattern_index += 1;
                value_index += 1;
            }
            _ => match backtrack {
                Some((star, matched)) => {
                    pattern_index = star + 1;
                    value_index = matched + 1;
                    backtrack = Some((star, matched + 1));
                }
                None => return false,
            },
        }
    }
    pattern[pattern_index..]
        .iter()
        .all(|character| *character == '*')
}
