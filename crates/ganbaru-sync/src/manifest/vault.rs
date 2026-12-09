//! The vault manifest: the registered domains, flattened once.

use std::sync::LazyLock;

use super::scopes::VAULT_SCOPES;
use super::{DefaultField, DomainManifest, GroupAddition, Manifest};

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
pub const VAULT_MANIFEST_VERSION: u16 = 25;

/// Oldest vault manifest version whose operations this build applies. Versions before it changed
/// in place, so their operations would not validate against it.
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
});
