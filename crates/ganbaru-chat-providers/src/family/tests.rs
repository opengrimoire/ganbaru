//! Every provider family fills in every surface, or is a named exception.

use super::*;
use ganbaru_chat_contracts::provider_names::provider_family_display_name;
use std::collections::HashSet;

/// The family whose program the person names, so it has no setup of its own.
const PERSON_NAMED_PROGRAM: &str = "acp";
/// Families whose CLI updates itself without a release Ganbaru can check.
const WITHOUT_RELEASE_CHECK: &[&str] = &["cursor"];
/// Families whose vendor publishes no changelog for the CLI.
const WITHOUT_CHANGELOG: &[&str] = &["cursor"];
/// Families with no known sign-in folder.
const WITHOUT_HOME: &[&str] = &["cursor"];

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
        let updates = family.updates.expect(id);
        let program = updates.command.split_whitespace().next();
        assert_eq!(program, family.executable_candidates.first().copied());
        assert_eq!(
            updates.releases.is_none(),
            WITHOUT_RELEASE_CHECK.contains(&id),
            "{id}"
        );
        assert_eq!(
            family.changelog.is_none(),
            WITHOUT_CHANGELOG.contains(&id),
            "{id}"
        );
        assert_eq!(
            family.default_home.is_none(),
            WITHOUT_HOME.contains(&id),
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
