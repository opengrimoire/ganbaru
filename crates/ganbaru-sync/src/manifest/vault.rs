//! The vault manifest: the registered domains, flattened once.

use std::sync::LazyLock;

use super::scopes::VAULT_SCOPES;
use super::{DefaultField, DomainManifest, GroupAddition, Manifest, Retirement};

pub mod calendar;
pub mod chat;
pub mod collaboration;
pub mod contacts;
pub mod distractions;
pub mod enrollment;
pub mod focus;
pub mod music;
pub mod notes;
pub mod preferences;
pub mod projects;
pub mod quick_notes;
pub mod themes;

/// Current vault manifest version.
pub const VAULT_MANIFEST_VERSION: u16 = 32;

/// Oldest vault manifest version whose operations this build applies. Versions before it changed
/// in place, so their operations would not validate against it. It never rises to get past a
/// removal, which is a [`Retirement`] instead; it rises only in a planned release that requires
/// every device to update, together with deleting the additions and retirements it passes.
pub const VAULT_MINIMUM_MANIFEST_VERSION: u16 = 24;

/// Groups vault manifest versions after the minimum add to existing tables, in table and group
/// order. Adding a group to an existing table adds an entry here under a version bump.
pub const VAULT_GROUP_ADDITIONS: &[GroupAddition] = &[
    // Quick note tag backgrounds; tags created before them have none.
    GroupAddition {
        table: quick_notes::TAGS_TABLE,
        group: quick_notes::tag_group::BACKGROUND,
        since: 25,
        defaults: &[DefaultField::Null],
    },
    // Project and group images; rows created before them have none.
    GroupAddition {
        table: projects::GROUPS_TABLE,
        group: projects::group_group::IMAGE,
        since: 31,
        defaults: projects::IMAGE_DEFAULTS,
    },
    GroupAddition {
        table: projects::GROUPS_TABLE,
        group: projects::group_group::ICON,
        since: 32,
        defaults: projects::ICON_DEFAULTS,
    },
    GroupAddition {
        table: projects::PROJECTS_TABLE,
        group: projects::project_group::IMAGE,
        since: 31,
        defaults: projects::IMAGE_DEFAULTS,
    },
    GroupAddition {
        table: projects::PROJECTS_TABLE,
        group: projects::project_group::ICON,
        since: 32,
        defaults: projects::ICON_DEFAULTS,
    },
];

/// Tables and groups vault manifest versions after the minimum retire, in table and group order.
/// Removing a replicated table or group adds an entry here under a version bump.
pub const VAULT_RETIREMENTS: &[Retirement] = &[
    music::INTENDED_USES_RETIREMENT,
    projects::GROUP_ICON_RETIREMENT,
    projects::PROJECT_ICON_RETIREMENT,
];

/// Registered vault domains in dependency order, one line per domain.
pub const VAULT_DOMAINS: &[&DomainManifest] = &[
    &quick_notes::DOMAIN,
    &preferences::DOMAIN,
    &themes::DOMAIN,
    &contacts::DOMAIN,
    &music::DOMAIN,
    &projects::DOMAIN,
    &calendar::DOMAIN,
    &focus::DOMAIN,
    &distractions::DOMAIN,
    &notes::DOMAIN,
    &chat::DOMAIN,
    &enrollment::DOMAIN,
    &collaboration::DOMAIN,
];

/// The vault manifest with the scope rules of its domains.
pub static VAULT_MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::from_domains(VAULT_MANIFEST_VERSION, VAULT_DOMAINS)
        .with_scopes(VAULT_SCOPES)
        .with_history(VAULT_MINIMUM_MANIFEST_VERSION, VAULT_GROUP_ADDITIONS)
        .with_retirements(VAULT_RETIREMENTS)
});
