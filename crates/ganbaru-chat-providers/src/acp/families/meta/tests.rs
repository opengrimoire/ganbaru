use super::*;
#[cfg(unix)]
use crate::acp::tests::support::TestDirectory;
use crate::acp::tests::support::meta_configuration;
use crate::vendor_cli::ensure_supported_version;

fn configuration(environment: &[(&str, &str)]) -> ProviderInstanceConfig {
    let mut configuration = meta_configuration(Path::new("/unused"));
    configuration.environment = environment
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    configuration
}

fn conversation(pre_approved: &[&str], conditional: &[&str]) -> ProviderInstanceConfig {
    let names = |tools: &[&str]| {
        tools
            .iter()
            .map(|tool| format!("mcp__ganbaru-chat__{tool}"))
            .collect()
    };
    let mut configuration = configuration(&[]);
    configuration.internal_mcp = Some(ProviderInternalMcpConfig {
        name: "ganbaru-chat".to_string(),
        url: "http://127.0.0.1:41234/mcp".to_string(),
        bearer_token: "token".to_string(),
        organizational_authority: true,
        pre_approved_tools: names(pre_approved),
        conditional_tools: names(conditional),
        organizational_scope: Some(ProviderOrganizationalScope::Conversation),
    });
    configuration
}

#[test]
fn the_version_is_read_only_from_the_line_of_the_cli() {
    assert_eq!(
        reported_version("Muse Code 1.5.1 (1.5.1-R11278.1)\n").as_deref(),
        Some("1.5.1")
    );
    assert_eq!(reported_version("muse 4.2\n"), None);
    assert_eq!(reported_version(""), None);
    for (version, accepted) in [("1.4.16", false), ("1.5.0", true), ("2.0.0", false)] {
        let admitted = ensure_supported_version(&META_PROFILE.family, version);
        assert_eq!(admitted.is_ok(), accepted, "{version}");
    }
}

#[test]
fn only_a_trusted_folder_is_named_as_trusted() {
    let plain = configuration(&[]);
    assert_eq!(meta_launch_arguments(&plain, false).unwrap(), ["acp"]);
    assert_eq!(
        meta_launch_arguments(&plain, true).unwrap(),
        ["acp", "--trust-workspace"]
    );
}

#[test]
fn launch_arguments_keep_the_transport_the_trust_and_the_tools() {
    let launch = |argument: &str| {
        let mut configuration = configuration(&[]);
        configuration.launch_arguments = vec![argument.to_string()];
        meta_launch_arguments(&configuration, false)
    };
    for refused in [
        "acp",
        "--",
        "-c",
        "--config=run.toolset=[]",
        "--preset=team",
        "--trust-workspace",
        "--trust_workspace",
        "--model=muse",
        "--provider",
        "--no-session-log",
    ] {
        assert!(launch(refused).is_err(), "{refused}");
    }
    for allowed in ["--contributor-mode=false", "--disable-write"] {
        assert!(launch(allowed).is_ok(), "{allowed}");
    }
}

#[test]
fn a_conversation_holds_only_the_host_tools_every_run_is_offered() {
    let arguments = meta_launch_arguments(
        &conversation(
            &["chat_report", "chat_request_push"],
            &["chat_request_push"],
        ),
        false,
    )
    .unwrap();
    assert_eq!(
        arguments,
        [
            "acp",
            "--trust-workspace",
            "--disable-write",
            "--disable-shell",
            "--disable-request-user-input",
            "-c",
            r#"run.toolset=["mcp__ganbaru_chat__chat_report"]"#,
        ]
    );
    for tools in [&[][..], &["chat_request_push"]] {
        let refused = meta_launch_arguments(&conversation(tools, tools), false).unwrap_err();
        assert_eq!(refused.code, ChatErrorCode::Permission, "{tools:?}");
    }
}

#[test]
fn the_boundary_of_a_conversation_follows_the_configured_arguments() {
    let mut configuration = conversation(&["chat_report"], &[]);
    configuration.launch_arguments = vec!["--disable-shell=false".to_string()];
    let arguments = meta_launch_arguments(&configuration, false).unwrap();
    assert_eq!(arguments[..2], ["acp", "--disable-shell=false"]);
    assert!(arguments[2..].contains(&"--disable-shell".to_string()));
}

#[test]
fn a_key_of_the_environment_is_not_used_unless_the_configuration_names_it() {
    let account = configuration(&[]);
    assert_eq!(
        META_PROFILE.auth_source(&account),
        Some(ProviderAuthSource::AccountLogin)
    );
    assert!(
        !process_environment_for(&account, &META_PROFILE)
            .unwrap()
            .contains_key("META_API_KEY")
    );
    let key = configuration(&[("META_API_KEY", "key")]);
    assert_eq!(
        META_PROFILE.auth_source(&key),
        Some(ProviderAuthSource::ApiKey)
    );
    assert_eq!(
        process_environment_for(&key, &META_PROFILE).unwrap()["META_API_KEY"],
        "key"
    );
}

#[test]
fn a_key_and_another_data_folder_keep_their_own_sessions() {
    let group = |environment: &[(&str, &str)]| {
        meta_continuation_group(
            &configuration(environment),
            &AcpProviderSettings::default(),
            None,
        )
        .unwrap()
    };
    let account = group(&[]);
    assert_ne!(account, group(&[("META_API_KEY", "key")]));
    assert_ne!(account, group(&[("XDG_DATA_HOME", "/srv/muse")]));
    assert_ne!(
        group(&[("XDG_CONFIG_HOME", "/srv/muse")]),
        group(&[("XDG_DATA_HOME", "/srv/muse")])
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_status_check_holds_back_the_update_and_leaves_the_sign_in_unknown() {
    use crate::acp::tests::support::write_program;

    let home = TestDirectory::new("meta-home");
    let program = home.path().join("muse");
    write_program(
        &program,
        "#!/bin/sh\n[ \"$*\" = --version ] && [ \"$MUSE_NO_AUTO_UPDATE\" = 1 ] || exit 1\necho 'Muse Code 1.5.1 (1.5.1-R11278.1)'\n",
    );
    let about = probe_meta(&program, home.path(), BTreeMap::new())
        .await
        .unwrap();
    assert_eq!(about.version, "1.5.1");
    assert_eq!(about.authenticated, None);
}
