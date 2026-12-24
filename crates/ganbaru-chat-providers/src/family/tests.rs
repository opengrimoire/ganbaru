//! Every provider family fills in every surface, or is a named exception.

use super::*;
use ganbaru_chat_contracts::provider_names::provider_family_display_name;
use std::collections::HashSet;

/// The family whose program the person names, so it has no setup of its own.
const PERSON_NAMED_PROGRAM: &str = "acp";
/// The families whose vendor publishes no list of versions.
const NO_RELEASE_LIST: [&str; 2] = ["google", "kiro"];
/// The families whose program has no setting that moves its home.
const NO_HOME_SETTING: [&str; 2] = ["google", "meta"];
/// The family whose program updates itself and has no command for it.
const UPDATES_ITSELF: &str = "meta";

fn configuration(family_id: &str) -> ProviderInstanceConfig {
    let value = if family_id == "opencode" {
        serde_json::json!({ "mode": "local" })
    } else {
        serde_json::json!({})
    };
    serde_json::from_value(serde_json::json!({
        "schemaVersion": 1,
        "instanceId": "instance",
        "familyId": family_id,
        "label": "Provider",
        "enabled": true,
        "executable": "fixture-agent",
        "providerHome": null,
        "launchArguments": [],
        "environment": {},
        "credentialReferences": {},
        "providerConfig": { "schemaVersion": 1, "value": value }
    }))
    .unwrap()
}

fn families_with_a_program() -> impl Iterator<Item = &'static ProviderFamily> {
    PROVIDER_FAMILIES
        .into_iter()
        .filter(|family| family.id != PERSON_NAMED_PROGRAM)
}

#[test]
fn every_family_is_listed_once_under_its_shared_name() {
    let ids = PROVIDER_FAMILIES
        .iter()
        .map(|family| family.id)
        .collect::<HashSet<_>>();
    assert_eq!(ids.len(), PROVIDER_FAMILIES.len());
    for family in PROVIDER_FAMILIES {
        assert_eq!(
            provider_family_display_name(family.id),
            Some(family.display_name)
        );
    }
}

#[test]
fn every_family_creates_a_driver_that_reports_its_record() {
    for family in PROVIDER_FAMILIES {
        let driver = (family.create_driver)(configuration(family.id)).expect(family.id);
        let metadata = driver.metadata();
        assert_eq!(metadata, family.metadata(), "{}", family.id);
        assert_eq!(metadata.family_id.as_str(), family.id);
        assert!(!metadata.potential_capabilities.is_empty(), "{}", family.id);
        assert!(!metadata.protocol_name.is_empty(), "{}", family.id);
    }
}

#[test]
fn every_family_with_its_own_program_has_setup_versions_and_updates() {
    for family in families_with_a_program() {
        let id = family.id;
        assert!(!family.executable_candidates.is_empty(), "{id}");
        assert!(family.installer.is_some(), "{id}");
        assert!(family.versions.is_some(), "{id}");
        assert_eq!(family.updates.is_some(), id != UPDATES_ITSELF, "{id}");
        if let Some(updates) = family.updates {
            let program = updates.command.split_whitespace().next();
            assert_eq!(program, family.executable_candidates.first().copied());
            assert_eq!(
                updates.releases.is_some(),
                !NO_RELEASE_LIST.contains(&id),
                "{id}"
            );
        }
        assert!(family.changelog.is_some(), "{id}");
        assert_eq!(
            family.default_home.is_some(),
            !NO_HOME_SETTING.contains(&id),
            "{id}"
        );
    }
}

#[test]
fn a_family_without_its_own_program_claims_none_of_its_surfaces() {
    let family = provider_family(PERSON_NAMED_PROGRAM).unwrap();
    assert!(family.executable_candidates.is_empty());
    assert!(family.installer.is_none());
    assert!(family.versions.is_none());
    assert!(family.updates.is_none());
    assert!(family.changelog.is_none());
    assert!(family.default_home.is_none());
}

#[test]
fn every_supported_range_reads_with_the_parser_of_its_family() {
    for family in families_with_a_program() {
        let versions = family.versions.as_ref().expect(family.id);
        for (version, admission) in [
            (
                Some(versions.range.minimum),
                ProviderVersionAdmission::Supported,
            ),
            (
                Some(versions.range.maximum_tested),
                ProviderVersionAdmission::Supported,
            ),
            (
                versions.range.ceiling_exclusive,
                ProviderVersionAdmission::AtOrAboveCeiling,
            ),
        ] {
            if let Some(version) = version {
                assert_eq!(
                    (versions.admit)(&versions.range, version).unwrap(),
                    admission,
                    "{} {version}",
                    family.id
                );
            }
        }
    }
}

#[test]
fn the_interface_lists_the_same_families_in_the_same_order() {
    let contracts = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/client/src/lib/chat/contracts/common.ts");
    let contracts = std::fs::read_to_string(contracts).expect("frontend contracts");
    let ids = PROVIDER_FAMILIES
        .map(|family| format!("\"{}\"", family.id))
        .join(", ");
    assert!(contracts.contains(&format!("KNOWN_PROVIDER_FAMILIES = [{ids}] as const")));
}
