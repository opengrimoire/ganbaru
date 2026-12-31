//! The vault manifest: the registered domains, flattened once.

use std::sync::LazyLock;

use super::scopes::VAULT_SCOPES;
use super::{
    DefaultField, DomainManifest, GroupAddition, Manifest, Retired, RetiredField, RetiredGroup,
    Retirement, group_id,
};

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
pub const VAULT_MANIFEST_VERSION: u16 = 12;

/// Oldest vault manifest version whose operations this build applies. It never rises to get past
/// a removal, which is a [`Retirement`] instead; it rises only in a planned release that requires
/// every device to update, together with deleting the additions and retirements it passes.
pub const VAULT_MINIMUM_MANIFEST_VERSION: u16 = 1;

/// Groups vault manifest versions after the minimum add to existing tables, in table and group
/// order. Adding a group to an existing table adds an entry here under a version bump, with
/// defaults equal to the SQL defaults of its columns.
pub const VAULT_GROUP_ADDITIONS: &[GroupAddition] = &[
    GroupAddition {
        table: music::ITEMS_TABLE,
        group: music::item_group::COVER,
        since: 3,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: music::ITEMS_TABLE,
        group: music::item_group::FILE,
        since: 9,
        defaults: &[DefaultField::Null, DefaultField::Null, DefaultField::Null],
    },
    GroupAddition {
        table: music::ITEMS_TABLE,
        group: music::item_group::SKIPS,
        since: 10,
        defaults: &[],
    },
    GroupAddition {
        table: music::COLLECTIONS_TABLE,
        group: music::collection_group::COVER,
        since: 5,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: music::PLAYLISTS_TABLE,
        group: music::playlist_group::FILE_SYNC,
        since: 9,
        defaults: &[DefaultField::Integer(0)],
    },
    GroupAddition {
        table: music::PRESET_SOUNDS_TABLE,
        group: music::preset_sound_group::VARIATION,
        since: 11,
        defaults: &[DefaultField::Integer(0)],
    },
    GroupAddition {
        table: music::PRESET_SOUNDS_TABLE,
        group: music::preset_sound_group::PAUSE,
        since: 12,
        defaults: &[DefaultField::Integer(30)],
    },
    GroupAddition {
        table: calendar::EVENTS_TABLE,
        group: calendar::event_group::PROJECT_GROUP,
        since: 4,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: calendar::EVENTS_TABLE,
        group: calendar::event_group::MUSIC_OUTPUT,
        since: 7,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: calendar::ARCHIVES_TABLE,
        group: calendar::archive_group::PROJECT_GROUP,
        since: 4,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: calendar::ARCHIVES_TABLE,
        group: calendar::archive_group::MUSIC_OUTPUT,
        since: 7,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: focus::DEVICE_ACTIVITY_TABLE,
        group: focus::activity_group::SEGMENTS,
        since: 6,
        defaults: &[DefaultField::Null],
    },
    GroupAddition {
        table: focus::DEVICE_ACTIVITY_TABLE,
        group: focus::activity_group::COMPANION,
        since: 7,
        defaults: &[DefaultField::Null],
    },
];

/// Tables and groups vault manifest versions after the minimum retire, in table and group order.
/// Removing a replicated table or group adds an entry here under a version bump.
pub const VAULT_RETIREMENTS: &[Retirement] = &[
    // The skip ranges of a playlist membership, which belong to the item.
    Retirement {
        table: music::MEMBERSHIPS_TABLE,
        retired: Retired::Group(RetiredGroup {
            id: group_id(8),
            fields: &[RetiredField::Owned],
        }),
        since: 10,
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
        .with_retirements(VAULT_RETIREMENTS)
});
