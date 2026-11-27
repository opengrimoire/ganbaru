//! Device enrollment requests: `device_enrollments` (table 448), one row per shared space and
//! device of the person that the space should admit.
//!
//! A desktop that holds the person key and takes part in a shared space writes the space's
//! charter and a person-signed device certificate for each device of the person the space lacks.
//! The device proves the certificate with its own device and TLS keys and writes the signed
//! `PersonDevice` proposal back, which an enrolled sibling forwards to the space's anchor. The
//! rows stay in the personal space, so only the person's own devices read them.

use ganbaru_sync_contracts::{GroupId, TableId};

use crate::domains::enrollment::{
    ENROLLMENT_KEY_CHARS, MAX_CERTIFICATE_CHARS, MAX_CHARTER_CHARS, MAX_PROPOSAL_CHARS,
};
use crate::manifest::{
    ColumnSpec, ColumnType, Deletion, DerivedKey, DomainManifest, GroupSpec, GroupStorage,
    MergeKind, RowKeyRule, TableIdRange, TableSpec, group_id,
};

/// Domain name for device enrollment requests.
pub const DOMAIN_NAME: &str = "enrollment";

/// Domain adapter name for device enrollment requests.
pub const ADAPTER: &str = "enrollment";

/// `device_enrollments`.
pub const ENROLLMENTS_TABLE: TableId = TableId(448);

/// Enrollment field groups.
pub mod group {
    use super::{GroupId, group_id};

    /// `charter` and `certificate`, which the issuing desktop writes together.
    pub const ISSUE: GroupId = group_id(0);
    /// `proposal`, which the enrolling device writes.
    pub const PROPOSAL: GroupId = group_id(1);
    /// Existence register of the derived-key row.
    pub const EXISTS: GroupId = group_id(2);
}

const fn plain(id: GroupId, name: &'static str, columns: &'static [ColumnSpec]) -> GroupSpec {
    GroupSpec {
        id,
        name,
        kind: MergeKind::Register,
        storage: GroupStorage::Columns(columns),
        references: &[],
        surfaced: false,
        recoverable: false,
        bumps_revision: false,
    }
}

const GROUPS: [GroupSpec; 3] = [
    plain(
        group::ISSUE,
        "issue",
        &[
            ColumnSpec {
                name: "charter",
                ty: ColumnType::Text {
                    max_chars: MAX_CHARTER_CHARS,
                },
            },
            ColumnSpec {
                name: "certificate",
                ty: ColumnType::Text {
                    max_chars: MAX_CERTIFICATE_CHARS,
                },
            },
        ],
    ),
    plain(
        group::PROPOSAL,
        "proposal",
        &[ColumnSpec {
            name: "proposal",
            ty: ColumnType::OptionalText {
                max_chars: MAX_PROPOSAL_CHARS,
            },
        }],
    ),
    plain(group::EXISTS, "exists", &[]),
];

/// `device_enrollments`. The key is a digest of the space and the device id, so every device
/// that issues for the same pair writes the same row; values merge as whole registers and never
/// surface conflicts.
pub const ENROLLMENTS: TableSpec = TableSpec {
    id: ENROLLMENTS_TABLE,
    name: "device_enrollments",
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
    derived_key: Some(DerivedKey {
        exists_group: group::EXISTS,
        prefix: None,
        key_inputs: &[],
    }),
    tree: None,
    acyclic: None,
    publish_when: None,
    published_with: None,
    key_parent: None,
    owner: None,
    holds_deletes: false,
    key_rule: RowKeyRule::ExactChars(ENROLLMENT_KEY_CHARS),
    deletion: Deletion::Ordinary,
    retained: None,
    creator_bound: false,
};

/// The device enrollment domain. It takes table 448, the first of the collaboration range.
pub const DOMAIN: DomainManifest = DomainManifest {
    name: DOMAIN_NAME,
    table_ids: TableIdRange {
        first: 448,
        last: 448,
    },
    tables: &[ENROLLMENTS],
    derived: &[],
    local: &[],
    engine: &[],
    unconverted: &[],
    assets: &[],
};
