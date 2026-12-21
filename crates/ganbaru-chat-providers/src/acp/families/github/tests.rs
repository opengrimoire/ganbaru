use super::*;
use crate::acp::tests::support::{TestDirectory, github_configuration};
use crate::vendor_cli::ensure_supported_version;

fn configuration(environment: &[(&str, &str)]) -> ProviderInstanceConfig {
    let mut configuration = github_configuration(Path::new("/unused"));
    configuration.environment = environment
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    configuration
}

fn conversation(pre_approved: &[&str]) -> ProviderInternalMcpConfig {
    ProviderInternalMcpConfig {
        name: "ganbaru-chat".to_string(),
        url: "http://127.0.0.1:41234/mcp".to_string(),
        bearer_token: "token".to_string(),
        organizational_authority: true,
        pre_approved_tools: pre_approved
            .iter()
            .map(|tool| format!("mcp__ganbaru-chat__{tool}"))
            .collect(),
        conditional_tools: Vec::new(),
        organizational_scope: Some(ProviderOrganizationalScope::Conversation),
    }
}

#[test]
fn the_version_is_read_only_from_the_line_of_the_cli() {
    let output = "GitHub Copilot CLI 1.0.129.\nRun 'copilot update' to check for updates.\n";
    assert_eq!(reported_version(output).as_deref(), Some("1.0.129"));
    // An older AWS tool has the same program name.
    assert_eq!(reported_version("copilot version: v1.34.1\n"), None);
    assert_eq!(reported_version(""), None);
    for (version, accepted) in [("1.0.126", false), ("1.0.127", true), ("2.0.0", false)] {
        let admitted = ensure_supported_version(&GITHUB_PROFILE.family, version);
        assert_eq!(admitted.is_ok(), accepted, "{version}");
    }
}

#[test]
fn launch_arguments_keep_the_transport_the_session_and_the_approvals() {
    for refused in [
        "--acp",
        "--port=3000",
        "--allow-all-tools",
        "--allow_all_tools",
        "--Yolo",
        "--allow-tool=shell",
        "--available-tools",
        "--model=auto",
        "--resume",
        "-p",
        "-i",
        "-C",
        "--",
    ] {
        assert!(
            github_launch_arguments(&[refused.to_string()], None).is_err(),
            "{refused}"
        );
    }
    let configured = ["--add-dir".to_string(), "/srv/notes".to_string()];
    assert_eq!(
        github_launch_arguments(&configured, None).unwrap(),
        ["--acp", "--stdio", "--add-dir", "/srv/notes"]
    );
}

#[test]
fn a_conversation_leaves_the_model_only_the_tools_of_ganbaru() {
    let server = conversation(&["post_note"]);
    assert_eq!(
        github_launch_arguments(&[], Some(&server)).unwrap(),
        [
            "--acp",
            "--stdio",
            "--available-tools=ganbaru-chat",
            "--disable-builtin-mcps",
            "--allow-tool=ganbaru-chat(post_note)",
        ]
    );
}

#[test]
fn the_general_git_tokens_pass_only_from_the_configuration() {
    let environment = process_environment_for(&configuration(&[]), &GITHUB_PROFILE).unwrap();
    for name in ["GH_TOKEN", "GITHUB_TOKEN", "COPILOT_GITHUB_TOKEN"] {
        assert!(!environment.contains_key(name), "{name}");
    }
    let named = configuration(&[("GH_TOKEN", "token")]);
    let environment = process_environment_for(&named, &GITHUB_PROFILE).unwrap();
    assert_eq!(
        environment.get("GH_TOKEN").map(String::as_str),
        Some("token")
    );
}

#[test]
fn the_environment_moves_the_home_and_never_the_approvals() {
    let directory = TestDirectory::new("github");
    let mut moved = configuration(&[]);
    moved.provider_home = Some(directory.path().to_string_lossy().into_owned());
    let environment = process_environment_for(&moved, &GITHUB_PROFILE).unwrap();
    assert_eq!(
        environment.get("COPILOT_HOME").map(Path::new),
        Some(directory.path())
    );
    for home in ["relative", "/srv/../etc"] {
        moved.provider_home = Some(home.to_string());
        assert!(
            process_environment_for(&moved, &GITHUB_PROFILE).is_err(),
            "{home}"
        );
    }
    let widened = configuration(&[("COPILOT_ALLOW_ALL", "true")]);
    let refused = process_environment_for(&widened, &GITHUB_PROFILE).unwrap_err();
    assert_eq!(refused.field.as_deref(), Some("environment"));
}

#[test]
fn the_configuration_decides_who_answers_for_a_session() {
    let group = |environment: &[(&str, &str)]| {
        github_continuation_group(
            &configuration(environment),
            &AcpProviderSettings::default(),
            None,
        )
        .unwrap()
    };
    let provider = [("COPILOT_PROVIDER_BASE_URL", "http://localhost:11434")];
    assert_eq!(
        GITHUB_PROFILE.auth_source(&configuration(&[])),
        Some(ProviderAuthSource::AccountLogin)
    );
    assert_eq!(
        GITHUB_PROFILE.auth_source(&configuration(&provider)),
        Some(ProviderAuthSource::ModelProvider)
    );
    assert_eq!(
        GITHUB_PROFILE.auth_source(&configuration(&[("GH_TOKEN", "token")])),
        Some(ProviderAuthSource::ApiKey)
    );
    assert_eq!(group(&[]), group(&[("LANG", "C")]));
    assert_ne!(group(&[]), group(&[("GH_TOKEN", "token")]));
    assert_ne!(group(&provider), group(&[("GH_TOKEN", "token")]));
}

#[test]
fn prompt_usage_takes_the_cached_tokens_out_of_the_input() {
    let usage = github_prompt_usage(
        &json!({
            "stopReason": "end_turn",
            "usage": {
                "inputTokens": 1200, "outputTokens": 30, "totalTokens": 1230,
                "thoughtTokens": 10, "cachedReadTokens": 200, "cachedWriteTokens": 50
            }
        }),
        None,
    )
    .unwrap();
    assert_eq!(usage.input_tokens, Some(950));
    assert_eq!(usage.output_tokens, Some(30));
    assert_eq!(usage.cached_input_tokens, Some(200));
    assert_eq!(usage.cache_write_input_tokens, Some(50));
    assert_eq!(usage.count_scope, Some(UsageCountScope::ThreadCumulative));
    assert_eq!(
        github_prompt_usage(&json!({ "stopReason": "end_turn" }), None),
        None
    );
}
