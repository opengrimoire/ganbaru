//! A person's collaboration records: `collaboration_records` (table 449), one row per
//! invitation the person issued, invitation code the person issued, invitation the person
//! received, and space the person is joining or joined.
//!
//! The rows stay in the personal space, so only the person's own devices read them, and every
//! device of the person sees the same invitations and joins. The record is written once; the
//! state merges by its rank, so a handled invitation or code never returns to waiting on any
//! device.

use ganbaru_sync_contracts::{GroupId, TableId};

use crate::domains::collaboration::{
    MAX_KIND_CHARS, MAX_MEMBER_NAME_CHARS, MAX_PERSON_ID_CHARS, MAX_RECORD_CHARS,
    MAX_RECORD_KEY_CHARS, MAX_SPACE_ID_CHARS, MAX_STATE_CHARS,
};
use crate::manifest::{
    ColumnSpec, ColumnType, Deletion, DerivedKey, DeviceTable, DomainManifest, DomainTrigger,
    GroupSpec, GroupStorage, MergeKind, RowKeyRule, SYNC_KEY_COLUMN, TableIdRange, TableSpec,
    TriggerPolicy, group_id,
};

/// Domain name for collaboration records.
pub const DOMAIN_NAME: &str = "collaboration";

/// Domain adapter name for collaboration records.
pub const ADAPTER: &str = "collaboration";

/// `collaboration_records`.
pub const RECORDS_TABLE: TableId = TableId(449);
/// `collab_space_members`.
pub const MEMBERS_TABLE: TableId = TableId(450);

/// Prefix of member directory keys, over the space and the person id.
pub const MEMBER_KEY_PREFIX: &str = "space-member";

/// Collaboration record field groups.
pub mod group {
    use super::{GroupId, group_id};

    /// `kind` and `record`, written once when the record is created.
    pub const RECORD: GroupId = group_id(0);
    /// `state`, whose leading rank byte orders concurrent states.
    pub const STATE: GroupId = group_id(1);
}

/// Member directory field groups.
pub mod member_group {
    use super::{GroupId, group_id};

    /// `space_id` and `person_id`, which the key derives from.
    pub const IDENTITY: GroupId = group_id(0);
    /// `name` and `hue`.
    pub const PROFILE: GroupId = group_id(1);
    /// Whether the row exists.
    pub const EXISTS: GroupId = group_id(2);
}

const fn group(
    id: GroupId,
    name: &'static str,
    kind: MergeKind,
    columns: &'static [ColumnSpec],
) -> GroupSpec {
    GroupSpec {
        id,
        name,
        kind,
        storage: GroupStorage::Columns(columns),
        references: &[],
        surfaced: false,
        recoverable: false,
        bumps_revision: false,
    }
}

const fn text(name: &'static str, max_chars: usize) -> ColumnSpec {
    ColumnSpec {
        name,
        ty: ColumnType::Text { max_chars },
    }
}

const GROUPS: [GroupSpec; 2] = [
    group(
        group::RECORD,
        "record",
        MergeKind::Immutable,
        &[
            text("kind", MAX_KIND_CHARS),
            text("record", MAX_RECORD_CHARS),
        ],
    ),
    group(
        group::STATE,
        "state",
        MergeKind::Coupled,
        &[text("state", MAX_STATE_CHARS)],
    ),
];

/// `collaboration_records`, keyed by the record kind and the invitation or code id. A higher
/// state rank wins before clocks, so concurrent writes never undo a handled record.
pub const RECORDS: TableSpec = TableSpec {
    id: RECORDS_TABLE,
    name: "collaboration_records",
    key_column: "key",
    groups: &GROUPS,
    local_columns: &[],
    derived_columns: &[],
    hook_columns: &[],
    key_derived_columns: &[],
    revision_column: None,
    resolutions: &[],
    redirects: false,
    adapter: Some(ADAPTER),
    triggers: &[],
    derived_key: None,
    tree: None,
    acyclic: None,
    publish_when: None,
    published_with: None,
    key_parent: None,
    owner: None,
    holds_deletes: false,
    key_rule: RowKeyRule::MaxChars(MAX_RECORD_KEY_CHARS),
    deletion: Deletion::Ordinary,
    retained: None,
};

/// `collab_space_members`: the display name and color a member publishes in a space, one row
/// per space and person. The person writes only their own row.
pub const MEMBERS: TableSpec = TableSpec {
    id: MEMBERS_TABLE,
    name: "collab_space_members",
    key_column: SYNC_KEY_COLUMN,
    groups: &[
        group(
            member_group::IDENTITY,
            "identity",
            MergeKind::Immutable,
            &[
                text("space_id", MAX_SPACE_ID_CHARS),
                text("person_id", MAX_PERSON_ID_CHARS),
            ],
        ),
        group(
            member_group::PROFILE,
            "profile",
            MergeKind::Register,
            &[
                ColumnSpec {
                    name: "name",
                    ty: ColumnType::TrimmedText {
                        min_chars: 1,
                        max_chars: MAX_MEMBER_NAME_CHARS,
                    },
                },
                ColumnSpec {
                    name: "hue",
                    ty: ColumnType::Integer { min: 0, max: 359 },
                },
            ],
        ),
        group(member_group::EXISTS, "exists", MergeKind::Register, &[]),
    ],
    triggers: &[
        DomainTrigger {
            name: "collab_space_members_sync_key_insert",
            policy: TriggerPolicy::ApplierVisible,
        },
        DomainTrigger {
            name: "collab_space_members_sync_key_update",
            policy: TriggerPolicy::ApplierVisible,
        },
    ],
    derived_key: Some(DerivedKey {
        exists_group: member_group::EXISTS,
        prefix: Some(MEMBER_KEY_PREFIX),
        key_inputs: &["space_id", "person_id"],
    }),
    key_rule: RowKeyRule::Any,
    ..RECORDS
};

/// A device table without domain triggers: the join schedules only the device that issued or
/// accepted an invitation keeps.
const fn device(name: &'static str) -> DeviceTable {
    DeviceTable {
        name,
        seed: None,
        triggers: &[],
        assets: &[],
    }
}

/// The collaboration records domain. It takes the rest of the collaboration range, 449 to 479.
pub const DOMAIN: DomainManifest = DomainManifest {
    name: DOMAIN_NAME,
    table_ids: TableIdRange {
        first: 449,
        last: 479,
    },
    tables: &[RECORDS, MEMBERS],
    derived: &[],
    local: &[
        device("collaboration_regrants"),
        device("collaboration_acceptances"),
        device("collaboration_mailbox"),
    ],
    engine: &[],
    unconverted: &[],
    assets: &[],
};
