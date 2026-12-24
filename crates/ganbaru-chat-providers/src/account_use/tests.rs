use super::*;
use ProviderAccountUse::{OwnerOnly, ServesOthers, Subscription, Unknown};

fn configuration(family_id: &str, environment: &[(&str, &str)]) -> ProviderInstanceConfig {
    let environment = environment
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect::<BTreeMap<_, _>>();
    serde_json::from_value(serde_json::json!({
        "schemaVersion": 1,
        "instanceId": "instance",
        "familyId": family_id,
        "label": "Provider",
        "enabled": true,
        "executable": "fixture-agent",
        "providerHome": null,
        "launchArguments": [],
        "environment": environment,
        "credentialReferences": {},
        "providerConfig": { "schemaVersion": 1, "value": {} }
    }))
    .unwrap()
}

fn answer(
    family_id: &str,
    environment: &[(&str, &str)],
    reported: Option<ProviderAuthSource>,
) -> ProviderAccountUse {
    account_use(&configuration(family_id, environment), reported)
}

#[test]
fn a_family_whose_program_takes_one_key_serves_others_with_that_key_alone() {
    for (family, key) in [
        ("claude", "ANTHROPIC_API_KEY"),
        ("google", "GEMINI_API_KEY"),
        ("grok", "XAI_API_KEY"),
        ("meta", "META_API_KEY"),
    ] {
        assert_eq!(
            answer(family, &[(key, "key")], None),
            ServesOthers,
            "{family}"
        );
        assert_eq!(answer(family, &[], None), Subscription, "{family}");
        assert_eq!(
            answer(family, &[(key, " ")], None),
            Subscription,
            "{family}"
        );
        assert_eq!(
            answer(family, &[], Some(ProviderAuthSource::AccountLogin)),
            Subscription,
            "{family}"
        );
    }
}

#[test]
fn a_google_cloud_project_needs_both_of_its_variables() {
    let project = ("GOOGLE_CLOUD_PROJECT", "project");
    let location = ("GOOGLE_CLOUD_LOCATION", "global");
    assert_eq!(answer("google", &[project, location], None), ServesOthers);
    assert_eq!(answer("google", &[project], None), Subscription);
}

#[test]
fn a_claude_key_beside_another_credential_or_address_is_unknown() {
    for variable in [
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
    ] {
        assert_eq!(
            answer(
                "claude",
                &[("ANTHROPIC_API_KEY", "key"), (variable, "value")],
                None
            ),
            Unknown,
            "{variable}"
        );
    }
}

#[test]
fn codex_answers_with_the_account_it_reports() {
    let key = [("OPENAI_API_KEY", "key")];
    for (reported, expected) in [
        (Some(ProviderAuthSource::ApiKey), ServesOthers),
        (Some(ProviderAuthSource::AccountLogin), Subscription),
        (Some(ProviderAuthSource::CloudProject), Unknown),
        (Some(ProviderAuthSource::ModelProvider), Unknown),
        (None, Unknown),
    ] {
        assert_eq!(answer("codex", &key, reported), expected);
    }
}

#[test]
fn no_key_lets_kiro_github_or_an_unknown_program_serve_others() {
    let reported = Some(ProviderAuthSource::ApiKey);
    let keys = [("KIRO_API_KEY", "key"), ("GH_TOKEN", "key")];
    assert_eq!(answer("kiro", &keys, reported), OwnerOnly);
    assert_eq!(answer("github", &keys, reported), OwnerOnly);
    assert_eq!(answer("acp", &keys, reported), Unknown);
    assert_eq!(answer("not-a-family", &keys, reported), Unknown);
}

#[test]
fn a_program_with_models_of_several_vendors_serves_others_only_on_the_keyed_vendor() {
    for family in ["opencode", "pi"] {
        let keyed = configuration(family, &[("OPENAI_API_KEY", "key")]);
        assert_eq!(account_use(&keyed, None), ServesOthers, "{family}");
        assert!(require_turn_serves_others(&keyed, None, Some("openai/gpt-5")).is_ok());
        for model in [
            None,
            Some("gpt-5"),
            Some("/gpt-5"),
            Some("anthropic/claude"),
            Some("openrouter/openai/gpt-5"),
            Some("github-copilot/gpt-5"),
        ] {
            let error = require_turn_serves_others(&keyed, None, model).unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Permission, "{family} {model:?}");
        }
        // A key of a vendor outside the table proves nothing.
        let router = configuration(family, &[("OPENROUTER_API_KEY", "key")]);
        assert_eq!(account_use(&router, None), Unknown, "{family}");
        assert!(
            require_turn_serves_others(&router, None, Some("openrouter/openai/gpt-5")).is_err()
        );
    }
}

#[test]
fn a_turn_for_another_person_is_refused_for_everything_but_a_key() {
    for (family, environment) in [
        ("claude", vec![]),
        ("codex", vec![("OPENAI_API_KEY", "key")]),
        ("kiro", vec![("KIRO_API_KEY", "key")]),
        ("acp", vec![]),
    ] {
        let error = require_turn_serves_others(
            &configuration(family, &environment),
            None,
            Some("openai/gpt-5"),
        )
        .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission, "{family}");
    }
}
