//! Organizational OpenCode session rules, routing, and launch environment tests.

use super::{TestDirectory, configuration};
use crate::ProviderDriver;
use crate::events::CanonicalEvent;
use crate::models::*;
use crate::opencode::cli::*;
use crate::opencode::config::OPENCODE_DISABLE_PROJECT_CONFIG_ENVIRONMENT;
use crate::opencode::driver::OpenCodeProviderDriver;
use crate::opencode::normalizer::{OpenCodeEventNormalizer, OpenCodeRouteState};
use crate::opencode::permissions::OpenCodePermissionRoute::{Allow, Ask, Reject};
use crate::opencode::permissions::*;
use serde_json::{Value, json};
use std::path::Path;

const SERVER: &str = "ganbaru-chat";
const READ: ProviderOrganizationalScope = ProviderOrganizationalScope::Folder {
    capability: ProviderFolderCapability::Read,
};
const EDIT: ProviderOrganizationalScope = ProviderOrganizationalScope::Folder {
    capability: ProviderFolderCapability::Edit,
};
const EXECUTE: ProviderOrganizationalScope = ProviderOrganizationalScope::Folder {
    capability: ProviderFolderCapability::Execute,
};
const ALL_SCOPES: [ProviderOrganizationalScope; 6] = [
    ProviderOrganizationalScope::Conversation,
    READ,
    EDIT,
    EXECUTE,
    ProviderOrganizationalScope::Folder {
        capability: ProviderFolderCapability::Publish,
    },
    ProviderOrganizationalScope::Scratch,
];

fn modes(safety_mode: SafetyMode, interaction_mode: InteractionMode) -> TurnModeSnapshot {
    TurnModeSnapshot {
        safety_mode,
        interaction_mode,
    }
}

fn build() -> TurnModeSnapshot {
    modes(SafetyMode::AskForApproval, InteractionMode::Build)
}

fn rules(
    scope: ProviderOrganizationalScope,
    modes: TurnModeSnapshot,
) -> Vec<OpenCodePermissionRule> {
    organizational_rules(scope, modes, SERVER, &[], false).unwrap()
}

/// The policy of a session that works in `workspace`.
fn policy(scope: ProviderOrganizationalScope, workspace: &Path) -> OpenCodeOrganizationalPolicy {
    OpenCodeOrganizationalPolicy::new(scope, SERVER, workspace.canonicalize().unwrap())
}

fn request<'a>(
    permission: &'a str,
    patterns: &'a [String],
    metadata: Option<&'a Value>,
    read_path: Option<&'a str>,
) -> OpenCodePermissionRequest<'a> {
    OpenCodePermissionRequest {
        permission,
        patterns,
        metadata: metadata.and_then(Value::as_object),
        read_path,
    }
}

/// The action OpenCode applies: the last rule whose permission and pattern both match, or ask
/// when none does.
fn decide(
    rules: &[OpenCodePermissionRule],
    permission: &str,
    pattern: &str,
) -> OpenCodePermissionAction {
    rules
        .iter()
        .rev()
        .find(|rule| {
            wildcard_matches(&rule.permission, permission)
                && wildcard_matches(&rule.pattern, pattern)
        })
        .map_or(OpenCodePermissionAction::Ask, |rule| rule.action)
}

/// Rules a permissive project or user configuration would contribute, which OpenCode places
/// before the session rules.
fn permissive_configuration() -> Vec<OpenCodePermissionRule> {
    [
        "*",
        "bash",
        "edit",
        "external_directory",
        "webfetch",
        "evil_tool",
        "task",
    ]
    .into_iter()
    .map(|permission| OpenCodePermissionRule {
        permission: permission.to_string(),
        pattern: "*".to_string(),
        action: OpenCodePermissionAction::Allow,
    })
    .collect()
}

fn with_configuration(session: Vec<OpenCodePermissionRule>) -> Vec<OpenCodePermissionRule> {
    let mut merged = permissive_configuration();
    merged.extend(session);
    merged
}

#[test]
fn organizational_rules_start_denied_and_serialize_the_deny_action() {
    for scope in ALL_SCOPES {
        let rules = rules(scope, build());
        assert_eq!(
            rules[0],
            OpenCodePermissionRule {
                permission: "*".to_string(),
                pattern: "*".to_string(),
                action: OpenCodePermissionAction::Deny,
            },
            "{scope:?}"
        );
    }
    assert_eq!(
        serde_json::to_value(OpenCodePermissionAction::Deny).unwrap(),
        json!("deny")
    );
}

#[test]
fn read_scopes_deny_the_shell_edits_and_outside_paths_over_permissive_configuration() {
    for scope in [ProviderOrganizationalScope::Conversation, READ] {
        for safety_mode in [
            SafetyMode::AskForApproval,
            SafetyMode::ApproveForMe,
            SafetyMode::FullAccess,
            SafetyMode::Custom,
        ] {
            let rules =
                with_configuration(rules(scope, modes(safety_mode, InteractionMode::Build)));
            for permission in ["read", "glob", "grep", "list"] {
                assert_eq!(
                    decide(&rules, permission, "src/main.rs"),
                    OpenCodePermissionAction::Ask,
                    "{scope:?} {safety_mode:?} {permission}"
                );
            }
            for permission in ["todowrite", "question"] {
                assert_eq!(
                    decide(&rules, permission, "*"),
                    OpenCodePermissionAction::Allow,
                    "{scope:?} {safety_mode:?} {permission}"
                );
            }
            for (permission, pattern) in [
                ("edit", "src/main.rs"),
                ("bash", "touch marker"),
                ("external_directory", "/home/someone/*"),
                ("codesearch", "*"),
                ("task", "general"),
                ("skill", "*"),
                ("lsp", "*"),
                ("plan_exit", "*"),
                ("doom_loop", "*"),
                ("evil_tool", "*"),
                ("evilwrite", "*"),
            ] {
                assert_eq!(
                    decide(&rules, permission, pattern),
                    OpenCodePermissionAction::Deny,
                    "{scope:?} {safety_mode:?} {permission}"
                );
            }
        }
    }
}

#[test]
fn edit_scope_asks_for_every_edit_and_denies_metadata_and_the_shell() {
    let edit_rules = with_configuration(rules(EDIT, build()));
    for pattern in [
        "src/main.rs",
        "notes.md",
        "nested/dir/file.txt",
        ".github/workflows/ci.yml",
        ".opencode/agent.md",
        "nested/.env",
    ] {
        assert_eq!(
            decide(&edit_rules, "edit", pattern),
            OpenCodePermissionAction::Ask,
            "{pattern}"
        );
    }
    for pattern in [
        ".git",
        ".git/config",
        ".git/hooks/pre-commit",
        "vendor/.git",
        "vendor/.git/info/x",
    ] {
        assert_eq!(
            decide(&edit_rules, "edit", pattern),
            OpenCodePermissionAction::Deny,
            "{pattern}"
        );
    }
    for permission in ["bash", "external_directory", "task"] {
        assert_eq!(
            decide(&edit_rules, permission, "*"),
            OpenCodePermissionAction::Deny,
            "{permission}"
        );
    }
    let plan = with_configuration(rules(
        EDIT,
        modes(SafetyMode::AskForApproval, InteractionMode::Plan),
    ));
    assert_eq!(
        decide(&plan, "edit", "src/main.rs"),
        OpenCodePermissionAction::Deny,
        "Plan turns never edit"
    );
}

#[test]
fn command_scopes_ask_for_every_command_and_require_ask_for_approval() {
    for scope in [
        EXECUTE,
        ProviderOrganizationalScope::Folder {
            capability: ProviderFolderCapability::Publish,
        },
        ProviderOrganizationalScope::Scratch,
    ] {
        for interaction_mode in [InteractionMode::Build, InteractionMode::Plan] {
            let rules = with_configuration(rules(
                scope,
                modes(SafetyMode::AskForApproval, interaction_mode),
            ));
            for command in ["touch marker", "git status", "rm -rf /"] {
                assert_eq!(
                    decide(&rules, "bash", command),
                    OpenCodePermissionAction::Ask,
                    "{scope:?} {interaction_mode:?} {command}"
                );
            }
            assert_eq!(
                decide(&rules, "edit", ".git/config"),
                OpenCodePermissionAction::Deny
            );
            assert_eq!(
                decide(&rules, "external_directory", "/tmp/*"),
                OpenCodePermissionAction::Deny
            );
            assert_eq!(
                decide(&rules, "codesearch", "*"),
                OpenCodePermissionAction::Deny
            );
        }
        for safety_mode in [
            SafetyMode::ApproveForMe,
            SafetyMode::FullAccess,
            SafetyMode::Custom,
        ] {
            let error = organizational_rules(
                scope,
                modes(safety_mode, InteractionMode::Build),
                SERVER,
                &[],
                false,
            )
            .unwrap_err();
            assert_eq!(
                error.code,
                ChatErrorCode::Permission,
                "{scope:?} {safety_mode:?}"
            );
        }
    }
}

#[test]
fn internal_tools_ask_unless_pre_approved_and_other_mcp_tools_stay_denied() {
    let pre_approved = vec![
        format!("mcp__{SERVER}__list_referenced_channels"),
        "mcp__other__post".to_string(),
        format!("mcp__{SERVER}__"),
    ];
    let rules = with_configuration(
        organizational_rules(EDIT, build(), SERVER, &pre_approved, false).unwrap(),
    );
    assert_eq!(
        decide(&rules, "ganbaru-chat_list_referenced_channels", "*"),
        OpenCodePermissionAction::Allow
    );
    assert_eq!(
        decide(&rules, "ganbaru-chat_post_reply", "*"),
        OpenCodePermissionAction::Ask
    );
    assert_eq!(
        decide(&rules, "other_post", "*"),
        OpenCodePermissionAction::Deny
    );
    assert_eq!(
        decide(&rules, "ganbaru-chat", "*"),
        OpenCodePermissionAction::Deny
    );
}

#[test]
fn every_scope_allows_web_searches_and_asks_for_web_fetches_over_permissive_configuration() {
    let patterns = |values: &[&str]| {
        values
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
    };
    for scope in ALL_SCOPES {
        for interaction_mode in [InteractionMode::Build, InteractionMode::Plan] {
            let rules = with_configuration(rules(
                scope,
                modes(SafetyMode::AskForApproval, interaction_mode),
            ));
            assert_eq!(
                decide(&rules, "websearch", "*"),
                OpenCodePermissionAction::Allow,
                "{scope:?} {interaction_mode:?}"
            );
            for url in ["https://example.com", "http://192.168.1.1/", "*"] {
                assert_eq!(
                    decide(&rules, "webfetch", url),
                    OpenCodePermissionAction::Ask,
                    "{scope:?} {interaction_mode:?} {url}"
                );
            }
        }
        let workspace = TestDirectory::new("folder");
        let policy = policy(scope, workspace.path());
        let route = |values: &[&str]| {
            policy.route(request("webfetch", &patterns(values), None, None), build())
        };
        assert_eq!(route(&["https://example.com/a"]), Ask);
        for refused in [
            vec![],
            vec!["file:///etc/passwd"],
            vec!["https://example.com", "ftp://example.com"],
            vec!["https://example.com/\nnext"],
        ] {
            assert_eq!(route(&refused), Reject, "{scope:?} {refused:?}");
        }
    }
}

#[test]
fn organizational_policy_routes_tools_by_what_the_scope_needs() {
    let workspace = TestDirectory::new("folder");
    let read = policy(READ, workspace.path());
    let edit = policy(EDIT, workspace.path());
    let execute = policy(EXECUTE, workspace.path());
    let plan = modes(SafetyMode::AskForApproval, InteractionMode::Plan);
    let shell = ["ls".to_string()];
    let any = ["*".to_string()];
    let target = json!({ "filepath": "src/a.rs" });

    let post = "ganbaru-chat_post_reply";
    assert_eq!(read.route(request(post, &[], None, None), build()), Ask);
    assert_eq!(
        read.route(request("ganbaru-chat_", &[], None, None), build()),
        Reject
    );
    for (policy, modes, route) in [
        (&read, build(), Reject),
        (&edit, build(), Reject),
        (&execute, build(), Ask),
        (&execute, plan, Ask),
    ] {
        assert_eq!(
            policy.route(request("bash", &shell, None, None), modes),
            route
        );
    }
    for (policy, modes, route) in [
        (&read, build(), Reject),
        (&edit, plan, Reject),
        (&edit, build(), Allow),
        (&execute, build(), Allow),
    ] {
        assert_eq!(
            policy.route(request("edit", &[], Some(&target), None), modes),
            route
        );
    }
    for permission in ["external_directory", "task", "other_tool", "doom_loop"] {
        assert_eq!(
            execute.route(request(permission, &any, None, None), build()),
            Reject,
            "{permission}"
        );
    }
}

/// A folder with ordinary, hidden, and repository files, and a sibling folder beside it.
fn folder_fixture() -> (TestDirectory, std::path::PathBuf) {
    let parent = TestDirectory::new("folder");
    let root = parent.path().canonicalize().unwrap().join("work");
    for folder in ["src", ".config", ".git", "../work-other"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in ["src/a.rs", ".config/tool.json", ".git/config"] {
        std::fs::write(root.join(file), "text").unwrap();
    }
    std::fs::write(root.join("../work-other/b.rs"), "text").unwrap();
    (parent, root)
}

#[test]
fn reads_and_searches_inside_the_folder_are_allowed_in_every_scope() {
    let (_parent, root) = folder_fixture();
    let absolute = |path: &str| root.join(path).to_str().unwrap().to_string();
    for scope in ALL_SCOPES {
        let policy = policy(scope, &root);
        for (path, route) in [
            ("src/a.rs".to_string(), Allow),
            ("src".to_string(), Allow),
            (absolute("src/a.rs"), Allow),
            (absolute("src/../src/a.rs"), Allow),
            (absolute(".git/config"), Allow),
            (absolute("missing/file.rs"), Allow),
            (root.to_str().unwrap().to_string(), Allow),
            ("../work-other/b.rs".to_string(), Reject),
            (absolute("../work-other/b.rs"), Reject),
            (absolute("src/../../work-other/b.rs"), Reject),
        ] {
            assert_eq!(
                policy.route(request("read", &[], None, Some(&path)), build()),
                route,
                "{scope:?} {path}"
            );
        }
        for (permission, metadata, route) in [
            ("glob", json!({ "pattern": "**/*.rs" }), Allow),
            (
                "glob",
                json!({ "pattern": "*.rs", "path": absolute("src") }),
                Allow,
            ),
            ("glob", json!({ "pattern": absolute("src/*.rs") }), Allow),
            ("glob", json!({ "pattern": "../work-other/*" }), Reject),
            (
                "glob",
                json!({ "pattern": absolute("../work-other/*") }),
                Reject,
            ),
            (
                "glob",
                json!({ "pattern": "*.rs", "path": absolute("../work-other") }),
                Reject,
            ),
            ("grep", json!({ "pattern": "../work-other" }), Allow),
            ("grep", json!({ "pattern": "/etc/hosts" }), Allow),
            (
                "grep",
                json!({ "pattern": "a", "path": absolute("src") }),
                Allow,
            ),
            (
                "grep",
                json!({ "pattern": "a", "path": absolute("../work-other") }),
                Reject,
            ),
            ("grep", json!({ "pattern": "a", "path": 1 }), Reject),
            ("list", json!({ "path": absolute("src") }), Allow),
            ("list", json!({ "path": absolute("../work-other") }), Reject),
        ] {
            assert_eq!(
                policy.route(request(permission, &[], Some(&metadata), None), build()),
                route,
                "{scope:?} {permission} {metadata}"
            );
        }
    }
}

#[test]
fn edits_follow_the_folder_the_hidden_names_and_the_repository_metadata() {
    let (_parent, root) = folder_fixture();
    let absolute = |path: &str| root.join(path).to_str().unwrap().to_string();
    let policy = policy(EDIT, &root);
    let route =
        |metadata: &Value| policy.route(request("edit", &[], Some(metadata), None), build());
    for (path, expected) in [
        ("src/a.rs".to_string(), Allow),
        (absolute("src/new/file.rs"), Allow),
        (absolute("src/../notes.md"), Allow),
        (absolute(".config/tool.json"), Ask),
        (absolute("src/.env"), Ask),
        (absolute(".git/config"), Reject),
        (absolute("sub/.git/hooks/post-checkout"), Reject),
        (absolute("../work-other/b.rs"), Reject),
        ("../escape.txt".to_string(), Reject),
        ("/etc/passwd".to_string(), Reject),
    ] {
        assert_eq!(route(&json!({ "filepath": path })), expected, "{path}");
        assert_eq!(
            route(&json!({ "files": [
                { "filePath": absolute("src/a.rs") },
                { "filePath": path, "movePath": null },
            ] })),
            expected,
            "patch of {path}"
        );
        assert_eq!(
            route(&json!({ "files": [
                { "filePath": absolute("src/a.rs"), "movePath": path },
            ] })),
            expected,
            "move to {path}"
        );
    }
    let listed = [".git/config".to_string()];
    let ordinary = json!({ "filepath": absolute("src/a.rs") });
    assert_eq!(
        policy.route(request("edit", &listed, Some(&ordinary), None), build()),
        Reject,
        "the patterns name repository metadata"
    );
}

#[test]
fn a_file_request_without_a_usable_path_is_rejected() {
    let (_parent, root) = folder_fixture();
    let policy = policy(EDIT, &root);
    let named = ["src/a.rs".to_string()];
    assert_eq!(
        policy.route(request("read", &named, None, None), build()),
        Reject
    );
    for (permission, metadata) in [
        ("edit", json!({})),
        ("edit", json!({ "filepath": 1 })),
        ("edit", json!({ "files": [] })),
        ("edit", json!({ "files": [{ "relativePath": "src/a.rs" }] })),
        (
            "edit",
            json!({ "files": [{ "filePath": "src/a.rs", "movePath": 1 }] }),
        ),
        (
            "edit",
            json!({ "filepath": "src/a.rs", "files": "src/a.rs" }),
        ),
        ("list", json!({})),
    ] {
        assert_eq!(
            policy.route(request(permission, &named, Some(&metadata), None), build()),
            Reject,
            "{permission} {metadata}"
        );
    }
    assert_eq!(
        policy.route(request("glob", &[], None, None), build()),
        Reject
    );
    assert_eq!(
        policy.route(request("edit", &named, None, None), build()),
        Reject
    );
}

#[cfg(unix)]
#[test]
fn links_are_followed_before_a_file_request_is_answered() {
    use std::os::unix::fs::symlink;

    let (_parent, root) = folder_fixture();
    symlink(root.join("../work-other"), root.join("shared")).unwrap();
    symlink(root.join("../work-other/new.rs"), root.join("new.rs")).unwrap();
    symlink(root.join("src"), root.join("sources")).unwrap();
    symlink(root.join(".git"), root.join("metadata")).unwrap();
    let absolute = |path: &str| root.join(path).to_str().unwrap().to_string();
    let policy = policy(EDIT, &root);
    for (path, read, edit) in [
        (absolute("shared/b.rs"), Reject, Reject),
        (absolute("shared/../src/a.rs"), Reject, Reject),
        (absolute("new.rs"), Reject, Reject),
        (absolute("sources/a.rs"), Allow, Ask),
        (absolute("metadata/config"), Allow, Reject),
    ] {
        assert_eq!(
            policy.route(request("read", &[], None, Some(&path)), build()),
            read,
            "read {path}"
        );
        let target = json!({ "filepath": path });
        assert_eq!(
            policy.route(request("edit", &[], Some(&target), None), build()),
            edit,
            "edit {path}"
        );
    }
    for metadata in [
        json!({ "pattern": "*.rs", "path": absolute("shared") }),
        json!({ "pattern": "shared/*.rs" }),
        json!({ "pattern": absolute("shared/*.rs") }),
    ] {
        assert_eq!(
            policy.route(request("glob", &[], Some(&metadata), None), build()),
            Reject,
            "{metadata}"
        );
    }

    let linked = root.join("../linked");
    symlink(&root, &linked).unwrap();
    let target = json!({ "filepath": linked.join("src/a.rs").to_str().unwrap() });
    assert_eq!(
        policy.route(request("edit", &[], Some(&target), None), build()),
        Allow,
        "another way to write the folder itself"
    );
}

fn normalizer() -> OpenCodeEventNormalizer {
    OpenCodeEventNormalizer::new(
        ProviderInstanceId::new("opencode-instance").unwrap(),
        ChatThreadId::new("thread-fixture").unwrap(),
        ProviderSessionId::new("local-session-fixture").unwrap(),
    )
}

fn read_request(id: &str, call: &str) -> Value {
    json!({
        "type": "permission.asked",
        "properties": {
            "id": id,
            "sessionID": "ses_fixture",
            "permission": "read",
            "patterns": ["src/a.rs"],
            "always": ["*"],
            "metadata": {},
            "tool": { "messageID": "msg_1", "callID": call },
        }
    })
}

fn read_part(call: &str, state: Value) -> Value {
    json!({
        "id": format!("prt_{call}"),
        "sessionID": "ses_fixture",
        "messageID": "msg_1",
        "type": "tool",
        "tool": "read",
        "callID": call,
        "state": state,
    })
}

fn part_updated(part: Value) -> Value {
    json!({
        "type": "message.part.updated",
        "properties": { "sessionID": "ses_fixture", "part": part }
    })
}

#[test]
fn a_read_is_answered_with_the_path_of_its_own_tool_call() {
    let (_parent, root) = folder_fixture();
    let normalizer = normalizer();
    let mut state = OpenCodeRouteState::new("ses_fixture".to_string(), build())
        .with_organizational(policy(READ, &root));
    let id = |id: &str| ProviderRequestId::new(id).unwrap();
    let running = |path: &str| json!({ "status": "running", "input": { "filePath": path } });

    for (call, path) in [("inside", "src/a.rs"), ("outside", "../work-other/b.rs")] {
        normalizer
            .normalize(&mut state, part_updated(read_part(call, running(path))))
            .unwrap();
        let request = read_request(&format!("perm_{call}"), call);
        assert!(
            normalizer
                .normalize(&mut state, request)
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(state.take_auto_allowances(), vec![id("perm_inside")]);
    assert_eq!(state.take_auto_rejections(), vec![id("perm_outside")]);
    assert!(state.take_read_lookups().is_empty());

    // Requests that arrive before the path wait for a lookup, and for the part after it.
    for call in ["found", "late", "gone"] {
        let request = read_request(&format!("perm_{call}"), call);
        assert!(
            normalizer
                .normalize(&mut state, request)
                .unwrap()
                .is_empty()
        );
    }
    assert!(!state.awaiting_user());
    let lookups = state.take_read_lookups();
    assert_eq!(lookups.len(), 3);
    assert!(state.take_read_lookups().is_empty(), "one lookup each");
    let message = json!({ "info": {}, "parts": [
        read_part("found", running("src/a.rs")),
        read_part("late", json!({ "status": "pending", "input": {} })),
    ] });
    for (request_id, call) in &lookups {
        state.resolve_read(
            request_id,
            super::OpenCodeReadLookup::from_message(&message, call),
        );
    }
    assert_eq!(state.take_auto_allowances(), vec![id("perm_found")]);
    assert_eq!(state.take_auto_rejections(), vec![id("perm_gone")]);
    normalizer
        .normalize(
            &mut state,
            part_updated(read_part("late", running("src/a.rs"))),
        )
        .unwrap();
    assert_eq!(state.take_auto_allowances(), vec![id("perm_late")]);

    let mut without_call = read_request("perm_unnamed", "unused");
    without_call["properties"]
        .as_object_mut()
        .unwrap()
        .remove("tool");
    normalizer.normalize(&mut state, without_call).unwrap();
    assert_eq!(state.take_auto_rejections(), vec![id("perm_unnamed")]);
}

#[test]
fn an_open_request_is_answered_again_and_a_repeated_event_is_not() {
    let (_parent, root) = folder_fixture();
    let normalizer = normalizer();
    let mut state = OpenCodeRouteState::new("ses_fixture".to_string(), build())
        .with_organizational(policy(EDIT, &root));
    state.active_turn_id = Some(ChatTurnId::new("turn-fixture").unwrap());
    let edit = |id: &str, path: &str, session: &str| {
        json!({
            "id": id,
            "sessionID": session,
            "permission": "edit",
            "patterns": [path],
            "always": ["*"],
            "metadata": { "filepath": path },
        })
    };
    let asked = |request: &Value, event: &str| json!({ "id": event, "type": "permission.asked", "properties": request });
    let ordinary = edit("perm_plain", "src/a.rs", "ses_fixture");
    let hidden = edit("perm_hidden", ".config/tool.json", "ses_fixture");
    let allowed = vec![ProviderRequestId::new("perm_plain").unwrap()];

    assert!(
        normalizer
            .normalize(&mut state, asked(&ordinary, "evt_1"))
            .unwrap()
            .is_empty()
    );
    assert_eq!(state.take_auto_allowances(), allowed);
    normalizer
        .normalize(&mut state, asked(&ordinary, "evt_2"))
        .unwrap();
    assert!(state.take_auto_allowances().is_empty());
    normalizer.open_permission(&mut state, &ordinary).unwrap();
    assert_eq!(state.take_auto_allowances(), allowed);

    assert_eq!(
        normalizer
            .open_permission(&mut state, &hidden)
            .unwrap()
            .len(),
        1
    );
    assert!(
        normalizer
            .open_permission(&mut state, &hidden)
            .unwrap()
            .is_empty(),
        "the person already sees it"
    );
    assert!(
        normalizer
            .normalize(&mut state, asked(&hidden, "evt_3"))
            .unwrap()
            .is_empty()
    );
    let other = edit("perm_other", "src/a.rs", "ses_other");
    assert!(
        normalizer
            .open_permission(&mut state, &other)
            .unwrap()
            .is_empty()
    );
    assert!(state.take_auto_allowances().is_empty());
}

fn command_request(metadata: Value) -> crate::events::RequestOpenedEvent {
    let workspace = TestDirectory::new("folder");
    let mut state = OpenCodeRouteState::new("ses_fixture".to_string(), build())
        .with_organizational(policy(EXECUTE, workspace.path()));
    state.active_turn_id = Some(ChatTurnId::new("turn-fixture").unwrap());
    let events = normalizer()
        .normalize(
            &mut state,
            json!({
                "type": "permission.asked",
                "properties": {
                    "id": "perm_bash",
                    "sessionID": "ses_fixture",
                    "permission": "bash",
                    "patterns": ["cargo test"],
                    "always": ["cargo test *"],
                    "metadata": metadata,
                }
            }),
        )
        .unwrap();
    match events.into_iter().map(|event| event.event).next() {
        Some(CanonicalEvent::RequestOpened(request)) => request,
        other => panic!("expected an opened request, got {other:?}"),
    }
}

#[test]
fn a_command_approval_shows_the_whole_command() {
    let command = "FEATURE=1 cargo test > report.txt\necho done";
    let subject = command_request(json!({ "command": command }))
        .subject
        .unwrap();
    assert_eq!(subject.kind, crate::events::ApprovalSubjectKind::Command);
    assert_eq!(subject.text, command);
    assert!(!subject.truncated);

    let long = "é".repeat(20_000);
    let subject = command_request(json!({ "command": long })).subject.unwrap();
    assert!(subject.truncated);
    assert!(long.starts_with(&subject.text) && subject.text.len() <= 16 * 1024);

    for metadata in [json!({}), json!({ "command": " " })] {
        let request = command_request(metadata);
        assert!(request.subject.is_none());
        assert!(
            request
                .detail
                .is_some_and(|detail| detail.contains("cargo test")),
            "the patterns stay visible"
        );
    }
}

#[test]
fn organizational_routing_rejects_outside_requests_and_offers_no_session_grants() {
    let workspace = TestDirectory::new("folder");
    let normalizer = normalizer();
    let mut state = OpenCodeRouteState::new("ses_fixture".to_string(), build())
        .with_organizational(policy(EDIT, workspace.path()));
    state.active_turn_id = Some(ChatTurnId::new("turn-fixture").unwrap());
    let asked = |id: &str, permission: &str, pattern: &str| {
        json!({
            "type": "permission.asked",
            "properties": {
                "id": id,
                "sessionID": "ses_fixture",
                "permission": permission,
                "patterns": [pattern],
                "always": ["*"],
                "metadata": { "filepath": pattern },
            }
        })
    };

    let outside = normalizer
        .normalize(&mut state, asked("perm_bash", "bash", "touch marker"))
        .unwrap();
    assert!(outside.is_empty(), "no request reaches the person");
    let metadata = normalizer
        .normalize(&mut state, asked("perm_git", "edit", ".git/config"))
        .unwrap();
    assert!(metadata.is_empty());
    assert_eq!(
        state.take_auto_rejections(),
        vec![
            ProviderRequestId::new("perm_bash").unwrap(),
            ProviderRequestId::new("perm_git").unwrap(),
        ]
    );
    assert!(!state.has_permission(&ProviderRequestId::new("perm_bash").unwrap()));
    assert!(!state.awaiting_user());
    let echo = json!({
        "type": "permission.replied",
        "properties": { "sessionID": "ses_fixture", "requestID": "perm_bash", "reply": "reject" }
    });
    assert!(normalizer.normalize(&mut state, echo).unwrap().is_empty());

    state.grant_session_rules(vec![OpenCodeSessionRule {
        permission: "edit".to_string(),
        pattern: None,
    }]);
    let inside = normalizer
        .normalize(&mut state, asked("perm_edit", "edit", ".github/ci.yml"))
        .unwrap();
    let request = match &inside[..] {
        [event] => match &event.event {
            CanonicalEvent::RequestOpened(request) => request,
            other => panic!("expected an opened request, got {other:?}"),
        },
        other => panic!("expected one event, got {other:?}"),
    };
    assert!(request.session_grants.is_empty());
    assert_eq!(
        request
            .allowed_decisions
            .iter()
            .map(|decision| decision.id.as_str())
            .collect::<Vec<_>>(),
        ["once", "reject"]
    );
    assert!(
        state.take_auto_answers().is_empty(),
        "session rules never answer"
    );
    assert!(state.take_auto_rejections().is_empty());
}

#[test]
fn organizational_server_environment_skips_project_configuration_whatever_the_trust() {
    let mut provider = configuration(json!({ "mode": "local" }));
    provider.environment.insert(
        OPENCODE_DISABLE_PROJECT_CONFIG_ENVIRONMENT.to_string(),
        "0".to_string(),
    );
    provider.environment.insert(
        OPENCODE_CONFIG_CONTENT_ENVIRONMENT.to_string(),
        r#"{"formatter":true}"#.to_string(),
    );
    let direct = server_environment(&provider, ProjectConfigurationAccess::Trusted, None).unwrap();
    assert_eq!(
        direct
            .get(OPENCODE_DISABLE_PROJECT_CONFIG_ENVIRONMENT)
            .map(String::as_str),
        Some("0"),
        "a direct run keeps the configured environment"
    );
    provider.internal_mcp = Some(internal_mcp(Some(EDIT)));
    for access in [
        ProjectConfigurationAccess::Trusted,
        ProjectConfigurationAccess::Restricted,
    ] {
        let environment = server_environment(&provider, access, None).unwrap();
        assert_eq!(
            environment
                .get(OPENCODE_DISABLE_PROJECT_CONFIG_ENVIRONMENT)
                .map(String::as_str),
            Some("1"),
            "{access:?}"
        );
        assert_eq!(
            environment
                .get(OPENCODE_CONFIG_CONTENT_ENVIRONMENT)
                .map(String::as_str),
            Some(organizational_config_content(None).as_str()),
            "{access:?}"
        );
        assert!(
            !environment.contains_key(ganbaru_sandbox::POLICY_FILE_VARIABLE),
            "{access:?}"
        );
    }
    let content: serde_json::Value =
        serde_json::from_str(&organizational_config_content(None)).unwrap();
    assert_eq!(content, json!({ "formatter": false, "lsp": false }));
}

#[test]
fn the_confined_shell_is_merged_into_the_organizational_configuration() {
    let shell = "/usr/lib/ganbaru/ganbaru-sandbox";
    let content: serde_json::Value =
        serde_json::from_str(&organizational_config_content(Some(shell))).unwrap();
    assert_eq!(
        content,
        json!({ "formatter": false, "lsp": false, "shell": shell })
    );
    let quoted: serde_json::Value =
        serde_json::from_str(&organizational_config_content(Some("/a\"b\\c"))).unwrap();
    assert_eq!(quoted["shell"], json!("/a\"b\\c"));
}

#[test]
fn the_configured_environment_cannot_name_the_sandbox_policy_file() {
    let mut provider = configuration(json!({ "mode": "local" }));
    provider.environment.insert(
        ganbaru_sandbox::POLICY_FILE_VARIABLE.to_string(),
        "/tmp/policy".to_string(),
    );
    let error =
        server_environment(&provider, ProjectConfigurationAccess::Trusted, None).unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Validation);
}

#[test]
fn confined_commands_run_unattended_in_self_approving_modes() {
    for scope in [
        EXECUTE,
        ProviderOrganizationalScope::Folder {
            capability: ProviderFolderCapability::Publish,
        },
        ProviderOrganizationalScope::Scratch,
    ] {
        let decide_shell = |safety_mode| {
            organizational_rules(
                scope,
                modes(safety_mode, InteractionMode::Build),
                SERVER,
                &[],
                true,
            )
            .map(|rules| decide(&with_configuration(rules), "bash", "rm -rf build"))
        };
        assert_eq!(
            decide_shell(SafetyMode::AskForApproval).unwrap(),
            OpenCodePermissionAction::Ask
        );
        assert_eq!(
            decide_shell(SafetyMode::ApproveForMe).unwrap(),
            OpenCodePermissionAction::Allow
        );
        assert_eq!(
            decide_shell(SafetyMode::FullAccess).unwrap(),
            OpenCodePermissionAction::Allow
        );
        assert_eq!(
            decide_shell(SafetyMode::Custom).unwrap_err().code,
            ChatErrorCode::Permission
        );
        let full = with_configuration(
            organizational_rules(
                scope,
                modes(SafetyMode::FullAccess, InteractionMode::Build),
                SERVER,
                &[],
                true,
            )
            .unwrap(),
        );
        assert_eq!(
            decide(&full, "edit", ".opencode/agent.md"),
            OpenCodePermissionAction::Ask,
            "hidden edits keep asking"
        );
        for permission in ["external_directory", "task"] {
            assert_eq!(
                decide(&full, permission, "*"),
                OpenCodePermissionAction::Deny
            );
        }
    }
    for scope in [READ, EDIT, ProviderOrganizationalScope::Conversation] {
        let rules = with_configuration(
            organizational_rules(
                scope,
                modes(SafetyMode::FullAccess, InteractionMode::Build),
                SERVER,
                &[],
                true,
            )
            .unwrap(),
        );
        assert_eq!(
            decide(&rules, "bash", "ls"),
            OpenCodePermissionAction::Deny,
            "{scope:?}"
        );
    }
}

#[test]
fn organizational_runs_require_the_verified_opencode_version() {
    ensure_organizational_version(&json!({ "healthy": true, "version": "1.19.5" })).unwrap();
    ensure_organizational_version(&json!({ "version": "1.20.0" })).unwrap();
    let old = ensure_organizational_version(&json!({ "version": "1.19.4" })).unwrap_err();
    assert_eq!(old.code, ChatErrorCode::UnsupportedVersion);
    assert_eq!(agent_minimum_version("1.19.4").as_deref(), Some("1.19.5"));
    assert_eq!(agent_minimum_version("1.19.5"), None);
    assert_eq!(agent_minimum_version("dev"), None);
    for health in [
        json!({ "healthy": true }),
        json!({ "version": 1 }),
        json!({ "version": "dev" }),
    ] {
        assert_eq!(
            ensure_organizational_version(&health).unwrap_err().code,
            ChatErrorCode::Permission,
            "{health}"
        );
    }
}

#[test]
fn only_owned_local_servers_report_folder_authority() {
    let local = OpenCodeProviderDriver::new(configuration(json!({ "mode": "local" }))).unwrap();
    let support = local.authority_support();
    assert!(support.isolated_conversation && support.internal_host_tools);
    assert!(support.deny_shell && support.read_only_root && support.writable_root);
    assert!(support.person_approved_commands && support.network_boundary);
    assert!(!support.confined_commands && support.classified_publish);
    let external = OpenCodeProviderDriver::new(configuration(json!({
        "mode": "external",
        "serverUrl": "http://127.0.0.1:4096",
        "confirmExternalWorkspaceAccess": true,
    })))
    .unwrap();
    assert_eq!(
        external.authority_support(),
        crate::ProviderAuthoritySupport::default()
    );
}

pub(super) fn internal_mcp(
    scope: Option<ProviderOrganizationalScope>,
) -> ProviderInternalMcpConfig {
    ProviderInternalMcpConfig {
        name: SERVER.to_string(),
        url: "http://127.0.0.1:41234/mcp".to_string(),
        bearer_token: "a".repeat(64),
        organizational_authority: true,
        pre_approved_tools: Vec::new(),
        conditional_tools: Vec::new(),
        organizational_scope: scope,
    }
}
