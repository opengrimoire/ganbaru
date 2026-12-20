use super::super::vendor_cli::ensure_supported_version;
use super::*;
use crate::acp::tests::support::kiro_configuration;

fn configuration(environment: &[(&str, &str)]) -> ProviderInstanceConfig {
    let mut configuration = kiro_configuration(Path::new("/unused"));
    configuration.environment = environment
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    configuration
}

#[test]
fn versions_that_load_an_untrusted_folder_are_refused() {
    assert_eq!(
        reported_version("kiro-cli 3.13.0\n").as_deref(),
        Some("3.13.0")
    );
    assert_eq!(reported_version("3.13.0"), None);
    for (version, accepted) in [("3.11.9", false), ("3.12.0", true), ("4.0.0", false)] {
        let admitted = ensure_supported_version(&KIRO_PROFILE.family, version);
        assert_eq!(admitted.is_ok(), accepted, "{version}");
    }
    let error = ensure_supported_version(&KIRO_PROFILE.family, "3.0.0").unwrap_err();
    assert!(
        error.message.contains("kiro-cli update"),
        "{}",
        error.message
    );
}

#[test]
fn the_launch_states_the_trust_of_the_folder() {
    assert_eq!(
        kiro_launch_arguments(&[], false).unwrap(),
        ["acp", "--agent-engine=v3", "--workspace-trust=untrusted"]
    );
    assert_eq!(
        kiro_launch_arguments(&[], true).unwrap()[2],
        "--workspace-trust=trusted"
    );
    for refused in [
        "--workspace-trust=trusted",
        "--workspace_trust",
        "--agent-engine=v2",
        "--trust-all-tools",
        "-a",
        "--auth-method=api-key",
        "--agent",
        "--",
    ] {
        assert!(
            kiro_launch_arguments(&[refused.to_string()], false).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn nothing_starts_kiro_without_the_person() {
    assert!(!crate::family::allows_unattended_starts("kiro"));
    assert!(crate::family::allows_unattended_starts("github"));
}

#[test]
fn a_key_and_another_home_keep_their_own_sessions() {
    let group = |configuration: &ProviderInstanceConfig| {
        kiro_continuation_group(configuration, &AcpProviderSettings::default(), None).unwrap()
    };
    let account = configuration(&[]);
    let key = configuration(&[("KIRO_API_KEY", "ksk_key")]);
    let mut moved = configuration(&[]);
    moved.provider_home = Some("/srv/kiro".to_string());
    assert_ne!(group(&account), group(&key));
    assert_ne!(group(&account), group(&moved));
    assert_eq!(
        process_environment_for(&moved, &KIRO_PROFILE)
            .unwrap()
            .get("KIRO_HOME")
            .map(String::as_str),
        Some("/srv/kiro")
    );
}
