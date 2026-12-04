//! A person's collaboration records: `collaboration_records` (table 449), one row per
//! invitation the person issued, invitation code the person issued, invitation the person
//! received, and space the person is joining or joined.
//!
//! The rows stay in the personal space, so only the person's own devices read them, and every
//! device of the person sees the same invitations and joins. The record is written once; the
//! state merges by its rank, so a handled invitation or code never returns to waiting on any
//! device.
//!
//! `collab_space_members` (table 450) and `collab_scope_context` (table 451) live in the space
//! their `space_id` column names, and so do `collab_space_agents` (table 452) and
//! `collab_agent_grants` (table 453).

use ganbaru_sync_contracts::bounds::{
    MAX_SCOPE_CONTEXT_ANCESTORS, MAX_SCOPE_CONTEXT_COLOR, MAX_SCOPE_CONTEXT_ICON_CHARS,
    MAX_SCOPE_CONTEXT_TITLE_CHARS,
};
use ganbaru_sync_contracts::{GroupId, TableId};

use crate::domains::collaboration::{
    MAX_CONTEXT_KIND_CHARS, MAX_GRANT_CEILING_CHARS, MAX_KIND_CHARS, MAX_MEMBER_CARD_CHARS,
    MAX_MEMBER_FULL_NAME_CHARS, MAX_MEMBER_NAME_CHARS, MAX_PERSON_ID_CHARS,
    MAX_PROVIDER_LABEL_CHARS, MAX_PUBLISHED_AGENT_ID_CHARS, MAX_RECORD_CHARS, MAX_RECORD_KEY_CHARS,
    MAX_SPACE_ID_CHARS, MAX_STATE_CHARS,
};
use crate::manifest::{
    ColumnSpec, ColumnType, Deletion, DerivedKey, DeviceTable, DomainManifest, DomainTrigger,
    GroupSpec, GroupStorage, MergeKind, Resolution, RowKeyRule, SYNC_KEY_COLUMN, TableIdRange,
    TableSpec, TriggerPolicy, group_id,
};

/// Domain name for collaboration records.
pub const DOMAIN_NAME: &str = "collaboration";

/// Domain adapter name for collaboration records.
pub const ADAPTER: &str = "collaboration";

/// `collaboration_records`.
pub const RECORDS_TABLE: TableId = TableId(449);
/// `collab_space_members`.
pub const MEMBERS_TABLE: TableId = TableId(450);

/// `collab_scope_context`.
pub const SCOPE_CONTEXT_TABLE: TableId = TableId(451);

/// `collab_space_agents`.
pub const AGENTS_TABLE: TableId = TableId(452);

/// `collab_agent_grants`.
pub const GRANTS_TABLE: TableId = TableId(453);

/// Prefix of member directory keys, over the space and the person id.
pub const MEMBER_KEY_PREFIX: &str = "space-member";

/// Prefix of published agent keys, over the space, the owner, and the published agent id.
pub const AGENT_KEY_PREFIX: &str = "space-agent";

/// Prefix of agent grant keys, over the space, the owner, the published agent id, and the
/// grantee.
pub const GRANT_KEY_PREFIX: &str = "agent-grant";

/// Prefix of scope context keys, over the space and the ancestor position.
pub use ganbaru_sync_contracts::SCOPE_CONTEXT_KEY_PREFIX;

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
    /// `name`, `hue`, `full_name`, and `card`.
    pub const PROFILE: GroupId = group_id(1);
    /// Whether the row exists.
    pub const EXISTS: GroupId = group_id(2);
}

/// Published agent field groups.
pub mod agent_group {
    use super::{GroupId, group_id};

    /// `space_id`, `person_id`, and `agent_id`; the key derives from all three.
    pub const IDENTITY: GroupId = group_id(0);
    /// `name`, `hue`, and `provider_label`.
    pub const PROFILE: GroupId = group_id(1);
    /// Whether the row exists.
    pub const EXISTS: GroupId = group_id(2);
}

/// Agent grant field groups.
pub mod grant_group {
    use super::{GroupId, group_id};

    /// `space_id`, `person_id`, `agent_id`, and `grantee`; the key derives from all four.
    pub const IDENTITY: GroupId = group_id(0);
    /// `ceiling` and `revoked`, where a revocation outranks a concurrent grant and a narrower
    /// ceiling outranks a concurrent wider one.
    pub const GRANT: GroupId = group_id(1);
    /// Whether the row exists.
    pub const EXISTS: GroupId = group_id(2);
}

/// Scope context field groups.
pub mod context_group {
    use super::{GroupId, group_id};

    /// `space_id` and `position`, which the key derives from.
    pub const IDENTITY: GroupId = group_id(0);
    /// `kind`, `title`, `icon`, and `color` of the ancestor.
    pub const ANCESTOR: GroupId = group_id(1);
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
    creator_bound: false,
};

/// `collab_space_members`: the display name, color, full name, and signed contact card a member
/// publishes in a space, one row per space and person. The person writes only their own row.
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
                ColumnSpec {
                    name: "full_name",
                    ty: ColumnType::Text {
                        max_chars: MAX_MEMBER_FULL_NAME_CHARS,
                    },
                },
                ColumnSpec {
                    name: "card",
                    ty: ColumnType::Text {
                        max_chars: MAX_MEMBER_CARD_CHARS,
                    },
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

/// `collab_scope_context`: the kind, title, icon, and color of the nearest ancestors of a shared
/// root that the space's managers choose to show, one row per space and position, nearest at 0.
/// A member who cannot see the ancestors still gets a place to show the shared root.
pub const SCOPE_CONTEXT: TableSpec = TableSpec {
    id: SCOPE_CONTEXT_TABLE,
    name: "collab_scope_context",
    key_column: SYNC_KEY_COLUMN,
    groups: &[
        group(
            context_group::IDENTITY,
            "identity",
            MergeKind::Immutable,
            &[
                text("space_id", MAX_SPACE_ID_CHARS),
                ColumnSpec {
                    name: "position",
                    ty: ColumnType::Integer {
                        min: 0,
                        max: MAX_SCOPE_CONTEXT_ANCESTORS as i64 - 1,
                    },
                },
            ],
        ),
        group(
            context_group::ANCESTOR,
            "ancestor",
            MergeKind::Register,
            &[
                text("kind", MAX_CONTEXT_KIND_CHARS),
                ColumnSpec {
                    name: "title",
                    ty: ColumnType::TrimmedText {
                        min_chars: 1,
                        max_chars: MAX_SCOPE_CONTEXT_TITLE_CHARS,
                    },
                },
                ColumnSpec {
                    name: "icon",
                    ty: ColumnType::OptionalText {
                        max_chars: MAX_SCOPE_CONTEXT_ICON_CHARS,
                    },
                },
                ColumnSpec {
                    name: "color",
                    ty: ColumnType::OptionalInteger {
                        min: 0,
                        max: MAX_SCOPE_CONTEXT_COLOR as i64,
                    },
                },
            ],
        ),
        group(context_group::EXISTS, "exists", MergeKind::Register, &[]),
    ],
    triggers: &[
        DomainTrigger {
            name: "collab_scope_context_sync_key_insert",
            policy: TriggerPolicy::ApplierVisible,
        },
        DomainTrigger {
            name: "collab_scope_context_sync_key_update",
            policy: TriggerPolicy::ApplierVisible,
        },
    ],
    derived_key: Some(DerivedKey {
        exists_group: context_group::EXISTS,
        prefix: Some(SCOPE_CONTEXT_KEY_PREFIX),
        key_inputs: &["space_id", "position"],
    }),
    ..MEMBERS
};

/// `collab_space_agents`: an agent a member publishes in a space, with the name, avatar hue, and
/// provider label others see, one row per space and agent. The agent id names its owner, the
/// row's `person_id`, and only that member writes the row. Provider configuration, paths,
/// credentials, and approvals stay on the owner's devices.
pub const AGENTS: TableSpec = TableSpec {
    id: AGENTS_TABLE,
    name: "collab_space_agents",
    key_column: SYNC_KEY_COLUMN,
    groups: &[
        group(
            agent_group::IDENTITY,
            "identity",
            MergeKind::Immutable,
            &[
                text("space_id", MAX_SPACE_ID_CHARS),
                text("person_id", MAX_PERSON_ID_CHARS),
                text("agent_id", MAX_PUBLISHED_AGENT_ID_CHARS),
            ],
        ),
        group(
            agent_group::PROFILE,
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
                ColumnSpec {
                    name: "provider_label",
                    ty: ColumnType::TrimmedText {
                        min_chars: 1,
                        max_chars: MAX_PROVIDER_LABEL_CHARS,
                    },
                },
            ],
        ),
        group(agent_group::EXISTS, "exists", MergeKind::Register, &[]),
    ],
    triggers: &[
        DomainTrigger {
            name: "collab_space_agents_sync_key_insert",
            policy: TriggerPolicy::ApplierVisible,
        },
        DomainTrigger {
            name: "collab_space_agents_sync_key_update",
            policy: TriggerPolicy::ApplierVisible,
        },
    ],
    derived_key: Some(DerivedKey {
        exists_group: agent_group::EXISTS,
        prefix: Some(AGENT_KEY_PREFIX),
        key_inputs: &["space_id", "person_id", "agent_id"],
    }),
    // The agent id embeds its owner's digest, and both are immutable identity.
    resolutions: &[Resolution::WithinGroup {
        columns: &["agent_id", "person_id"],
        group: agent_group::IDENTITY,
    }],
    ..MEMBERS
};

/// `collab_agent_grants`: who may ask a member's published agent for work in a space, and the
/// most access such work gets. A grant names one person or everyone in the space, its ceiling is
/// talk, read, or ask, never own, and only the agent's owner writes it. A revocation keeps the
/// row with `revoked` set, so it outranks a concurrent grant, and a narrower ceiling outranks a
/// concurrent wider one; an edit made after seeing the other still wins.
pub const GRANTS: TableSpec = TableSpec {
    id: GRANTS_TABLE,
    name: "collab_agent_grants",
    key_column: SYNC_KEY_COLUMN,
    groups: &[
        group(
            grant_group::IDENTITY,
            "identity",
            MergeKind::Immutable,
            &[
                text("space_id", MAX_SPACE_ID_CHARS),
                text("person_id", MAX_PERSON_ID_CHARS),
                text("agent_id", MAX_PUBLISHED_AGENT_ID_CHARS),
                text("grantee", MAX_PERSON_ID_CHARS),
            ],
        ),
        group(
            grant_group::GRANT,
            "grant",
            MergeKind::Coupled,
            &[
                text("ceiling", MAX_GRANT_CEILING_CHARS),
                ColumnSpec {
                    name: "revoked",
                    ty: ColumnType::Integer { min: 0, max: 1 },
                },
            ],
        ),
        group(grant_group::EXISTS, "exists", MergeKind::Register, &[]),
    ],
    triggers: &[
        DomainTrigger {
            name: "collab_agent_grants_sync_key_insert",
            policy: TriggerPolicy::ApplierVisible,
        },
        DomainTrigger {
            name: "collab_agent_grants_sync_key_update",
            policy: TriggerPolicy::ApplierVisible,
        },
    ],
    derived_key: Some(DerivedKey {
        exists_group: grant_group::EXISTS,
        prefix: Some(GRANT_KEY_PREFIX),
        key_inputs: &["space_id", "person_id", "agent_id", "grantee"],
    }),
    // The agent id embeds its owner's digest, and a grant never names its owner.
    resolutions: &[
        Resolution::WithinGroup {
            columns: &["agent_id", "person_id"],
            group: grant_group::IDENTITY,
        },
        Resolution::WithinGroup {
            columns: &["grantee", "person_id"],
            group: grant_group::IDENTITY,
        },
    ],
    ..MEMBERS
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
    tables: &[RECORDS, MEMBERS, SCOPE_CONTEXT, AGENTS, GRANTS],
    derived: &[],
    local: &[
        device("collaboration_regrants"),
        device("collaboration_acceptances"),
        device("collaboration_mailbox"),
        device("collaboration_mailbox_deferred"),
        device("collaboration_code_offers"),
        device("collaboration_transfer_offers"),
        device("collaboration_declined_transfer_offers"),
        device("collaboration_private_admissions"),
    ],
    engine: &[],
    unconverted: &[],
    assets: &[],
};
