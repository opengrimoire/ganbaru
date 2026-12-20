use super::super::vendor_cli::ensure_supported_version;
use super::*;
use crate::acp::executable::AcpProviderAbout;
use serde_json::json;

fn configuration(environment: &[(&str, &str)]) -> ProviderInstanceConfig {
    let environment = environment.iter().copied().collect::<BTreeMap<_, _>>();
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "instanceId": "instance",
        "familyId": "google",
        "label": "Google",
        "enabled": true,
        "executable": "agy",
        "providerHome": null,
        "launchArguments": [],
        "environment": environment,
        "credentialReferences": {},
        "providerConfig": { "schemaVersion": 1, "value": {} }
    }))
    .unwrap()
}

#[test]
fn versions_below_the_login_status_command_are_refused() {
    for (version, accepted) in [
        ("1.5.27", false),
        ("1.5.28", true),
        ("1.6.1", true),
        ("1.9.0", true),
        ("2.0.0", false),
    ] {
        assert_eq!(
            ensure_supported_version(&GOOGLE_PROFILE.family, version).is_ok(),
            accepted,
            "{version}"
        );
    }
    let error = ensure_supported_version(&GOOGLE_PROFILE.family, "1.5.27").unwrap_err();
    assert!(error.message.contains("agy update"), "{}", error.message);
}

#[test]
fn launch_arguments_keep_the_transport_the_sign_in_and_the_approvals() {
    for refused in [
        "acp",
        "--login",
        "-login",
        "--dangerously-skip-permissions",
        "--dangerously_skip_permissions=true",
        "--cloud_code_endpoint=https://example.test",
        "--gemini-dir",
        "--gemini_dir=/tmp",
        "--Agent",
        "--",
    ] {
        assert!(
            google_launch_arguments(&[refused.to_string()], false).is_err(),
            "{refused}"
        );
    }
    let configured = ["--add-dir".to_string(), "/srv/notes".to_string()];
    assert_eq!(
        google_launch_arguments(&configured, true).unwrap(),
        [
            "acp",
            "--agent",
            "ganbaru-conversation",
            "--add-dir",
            "/srv/notes"
        ]
    );
    assert_eq!(google_launch_arguments(&[], false).unwrap(), ["acp"]);
}

#[test]
fn the_configuration_decides_who_pays() {
    let project = [
        ("GOOGLE_CLOUD_PROJECT", "studio"),
        ("GOOGLE_CLOUD_LOCATION", "global"),
    ];
    for (environment, source) in [
        (&[][..], ProviderAuthSource::AccountLogin),
        (&project[..1], ProviderAuthSource::AccountLogin),
        (&project[..], ProviderAuthSource::CloudProject),
        (&[("GEMINI_API_KEY", "key")], ProviderAuthSource::ApiKey),
        (&[("GEMINI_API_KEY", " ")], ProviderAuthSource::AccountLogin),
    ] {
        assert_eq!(
            GOOGLE_PROFILE.auth_source(&configuration(environment)),
            Some(source),
            "{environment:?}"
        );
    }
    let group = |environment: &[(&str, &str)]| {
        google_continuation_group(
            &configuration(environment),
            &AcpProviderSettings::default(),
            None,
        )
        .unwrap()
    };
    assert_eq!(group(&[]), group(&[("LANG", "C")]));
    assert_ne!(group(&[]), group(&project));
    assert_ne!(group(&[]), group(&[("GEMINI_API_KEY", "key")]));
}

#[test]
fn prompt_usage_keeps_cached_input_apart() {
    let usage = google_prompt_usage(
        &json!({
            "stopReason": "end_turn",
            "usage": {
                "inputTokens": 1000, "outputTokens": 40, "cachedReadTokens": 200,
                "thoughtTokens": 10, "totalTokens": 1240
            }
        }),
        Some(1_048_576),
    )
    .unwrap();
    assert_eq!(usage.input_tokens, Some(1000));
    assert_eq!(usage.output_tokens, Some(40));
    assert_eq!(usage.cached_input_tokens, Some(200));
    assert_eq!(usage.context_tokens, None);
    assert_eq!(
        google_prompt_usage(&json!({ "stopReason": "end_turn" }), None),
        None
    );
}

#[cfg(unix)]
mod probe {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    async fn probe(
        directory: &Path,
        status_exit: u8,
        environment: &[(&str, &str)],
    ) -> ChatResult<AcpProviderAbout> {
        let program = directory.join("agy");
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> calls\ncase \"$1\" in\n--version) echo 1.6.1;;\nlogin) exit {status_exit};;\nesac\n"
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut environment = environment
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect::<BTreeMap<_, _>>();
        environment.insert("PATH".to_string(), std::env::var("PATH").unwrap());
        probe_supported_about(&program, directory, environment).await
    }

    #[tokio::test]
    async fn the_probe_asks_the_cli_whether_an_account_is_signed_in() {
        for (exit, signed_in) in [(0, true), (1, false)] {
            let directory = crate::acp::tests::support::TestDirectory::new("google");
            let about = probe(directory.path(), exit, &[]).await.unwrap();
            assert_eq!(about.version, "1.6.1");
            assert_eq!(about.authenticated, Some(signed_in));
            let calls = std::fs::read_to_string(directory.path().join("calls")).unwrap();
            assert_eq!(calls, "--version\nlogin --status\n");
        }
    }

    #[tokio::test]
    async fn a_configured_key_leaves_the_account_alone() {
        let directory = crate::acp::tests::support::TestDirectory::new("google");
        let about = probe(directory.path(), 1, &[("GEMINI_API_KEY", "key")])
            .await
            .unwrap();
        assert_eq!(about.authenticated, None);
        let calls = std::fs::read_to_string(directory.path().join("calls")).unwrap();
        assert_eq!(calls, "--version\n");
    }
}
