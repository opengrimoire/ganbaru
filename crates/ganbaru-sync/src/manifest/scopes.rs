//! Scope and write rules: which space each replicated row lives in, and what a member needs to
//! write it there.
//!
//! A shared space hangs from one scope root row, recorded in `sync_scopes`. Every other row finds
//! its home by walking its declared parents to the nearest scope root; a row whose walk reaches
//! no root lives in the personal space. Rules name parents by reference column, by key parent,
//! or by the row that references this one, in the order the walk tries them: the first parent
//! that is set decides. Tables that never leave the personal space are [`ScopeRule::Personal`].
//!
//! Write rules are declared here with the scope rules so one table entry says where a row lives
//! and who may change it; the capability check applies once spaces carry roles.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ganbaru_sync_contracts::{ScopeKind, TableId};

use super::vault::notes::{MAX_BLOCK_DEPTH, MAX_FOLDER_DEPTH, MAX_PAGE_DEPTH};
use super::vault::{
    calendar, chat, collaboration, contacts, distractions, enrollment, focus, music, notes,
    preferences, projects, quick_notes, themes,
};
use super::{Manifest, MergeKind, TableSpec};

/// Longest parent walk a home resolution takes. Each nested page level adds at most its block
/// nesting, a database, and a data source, and folders and a project sit above the top page, so
/// every real walk stays below it; it only stops a corrupt or adversarial chain.
pub const MAX_SCOPE_DEPTH: usize =
    MAX_PAGE_DEPTH as usize * (MAX_BLOCK_DEPTH as usize + 3) + MAX_FOLDER_DEPTH as usize + 2;

/// A permission a space role grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// Comment, react, and post messages.
    Comment,
    /// Change project tasks and their values.
    EditTasks,
    /// Change Notes pages and their content.
    EditNotes,
    /// Create, rename, and archive Chat channels and their memberships.
    ManageChannels,
    /// Invite people into the space.
    Invite,
    /// Change member roles and remove members.
    ManageMembers,
    /// Change the space itself: its root row, structure, and shared definitions.
    ManageSpace,
    /// Be a member of the space, whatever capabilities it holds: write a row that is the member's own.
    Member,
}

impl Capability {
    /// Stable name used in the manifest summary.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::EditTasks => "edit_tasks",
            Self::EditNotes => "edit_notes",
            Self::ManageChannels => "manage_channels",
            Self::Invite => "invite",
            Self::ManageMembers => "manage_members",
            Self::ManageSpace => "manage_space",
            Self::Member => "member",
        }
    }

    /// The capability bit a person's access must grant, or none for membership, which the
    /// admission record decides.
    pub const fn bits(self) -> ganbaru_sync_contracts::Capabilities {
        crate::enforce::capability_bits(self)
    }
}

/// One parent a home walk may follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parent {
    /// The row a reference column of this row names.
    Column(&'static str),
    /// The key parent row, which has the same key (see [`TableSpec::key_parent`]).
    Key,
    /// The row of `table` whose reference `column` names this row. It declares a containment
    /// rule: at most one `table` row may name a given row, so a create that names a row that
    /// already exists or that another row already names breaks it. A row that several rows
    /// name resolves as contested and is never placed by any of them.
    ReferencedBy {
        /// Referencing table.
        table: TableId,
        /// Its reference column into this table.
        column: &'static str,
    },
}

/// A text value of an immutable column that keeps a row in the personal space, so a row that
/// holds one person's own data never follows its parent into a shared space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonalWhen {
    /// Immutable text column.
    pub column: &'static str,
    /// Value that keeps the row personal.
    pub value: &'static str,
}

/// Where the rows of a table live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeRule {
    /// Always in the personal space.
    Personal,
    /// A row that may root a shared space of `kind`; when it roots none, it lives where the
    /// first set parent lives.
    Root {
        /// Scope kind recorded in `sync_scopes` for rows of this table.
        kind: ScopeKind,
        /// Parents above the root, nearest first.
        parents: &'static [Parent],
    },
    /// A row that lives where its first set parent lives, or in the personal space when none is
    /// set.
    Under {
        /// Parents, nearest first.
        parents: &'static [Parent],
        /// Longest chain of rows of this table one walk follows, for a table that is its own
        /// parent.
        nesting: Option<u8>,
        /// A value that keeps a row in the personal space whatever its parents.
        personal_when: Option<PersonalWhen>,
    },
    /// A row whose immutable column names its space id directly.
    InSpace(&'static str),
}

impl ScopeRule {
    /// The declared parents.
    pub const fn parents(&self) -> &'static [Parent] {
        match self {
            Self::Root { parents, .. } | Self::Under { parents, .. } => parents,
            Self::Personal | Self::InSpace(_) => &[],
        }
    }
}

/// What a member needs to write a row of a table in a shared space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteRule {
    /// Capability every write needs.
    pub capability: Capability,
    /// Capability a write needs instead when the row roots its space.
    pub at_root: Option<Capability>,
    /// Groups of the root row a write may touch with only [`Self::capability`]: a write of the
    /// root row that touches only these groups needs no [`Self::at_root`] capability. A create,
    /// a tombstone, and a write of any other group still need it, so a group a later manifest
    /// adds needs it too until it is listed.
    pub open_at_root: &'static [&'static str],
    /// A decision on a row someone else created, such as accepting a suggestion.
    pub decision: Option<Decision>,
    /// Column naming the person who created the row. A create names the writer's person, and
    /// only the creator changes the row afterwards: the creator is the column's value when its
    /// group is fixed at creation, otherwise the person behind the writer of the row's create.
    pub author: Option<&'static str>,
    /// Column naming the person who last wrote the row: a write names the writer's person or
    /// no one. It grants no ownership of the row.
    pub editor: Option<&'static str>,
    /// Whether rows are only ever added, never changed or deleted.
    pub append_only: bool,
    /// Capability a deletion of the row needs instead, unless it follows the deletion of the
    /// row's parent: set on a table that commenting alone writes and that rows bound to their
    /// author cascade from, so a commenter never deletes other people's rows by deleting the
    /// row they hang from. On a table bound to its author it is also what deleting another
    /// person's row takes, `manage_space` when unset.
    pub deletion: Option<Capability>,
    /// Whether the author column may also name an agent the writer's person published, see
    /// `ganbaru_sync_contracts::chat_agents::published_agent_key`: the person speaks for their
    /// own agents and for no one else's.
    pub on_behalf: bool,
    /// Columns that name a Chat participant: any person, or an agent the writer's person
    /// published. Any other agent id is refused, since agent ids that are not published are
    /// personal and may name another person's agent on a receiving device.
    pub participants: &'static [&'static str],
    /// Columns that name a Chat participant someone points at: any person or any published
    /// agent, whoever owns it.
    pub mentions: &'static [&'static str],
    /// Columns of owned child tables, by owned table and column, whose rows name any person or
    /// any published agent, like [`Self::mentions`]. Every row of the owned table in a written
    /// group value is checked.
    pub owned_mentions: &'static [(&'static str, &'static str)],
    /// Columns that attribute the row to a participant: a create names the writer's person, an
    /// agent the writer published, or no one, and a later write keeps the value it saw or
    /// clears it.
    pub attributed: &'static [&'static str],
    /// Whether the row belongs to the creator of its first parent, which is bound to an author
    /// or to its own first parent in turn: only a writer speaking for that creator writes it.
    pub parent_author: bool,
    /// Whether a writer that lacks the deletion capability, `manage_space` when unset, writes
    /// the row only as the creator of its first parent: the person behind the writer of the
    /// parent's first group fixed at creation, or the writer creating the parent in the same
    /// operation.
    pub parent_creator: bool,
    /// Columns only the row's creator changes after the create, or a writer holding the
    /// deletion capability, `manage_space` when unset. The creator is the person behind the
    /// writer of the row's first group fixed at creation.
    pub creator_columns: &'static [&'static str],
    /// Columns naming a row of the paired table that must live in the space the row lives in,
    /// so a row never carries the ids of rows outside it.
    pub in_space: &'static [(&'static str, TableId)],
    /// Columns naming a row of the paired table that must live in the space the row lives in or
    /// in one of the shared spaces its charter descends from, never a descendant, a sibling, or
    /// the personal space. Only references use it: a child space admits only people its parent
    /// admits, so its people already read every row of its ancestors.
    pub in_space_or_ancestor: &'static [(&'static str, TableId)],
    /// Columns filing the row under a row of the paired table, such as its project, that may
    /// live outside the space. Through a space that roots no row of that table only the owner
    /// writes them, and anyone else only creates a row filed under none, so a share never moves
    /// the owner's row to or from a row the share does not carry.
    pub anchored: &'static [(&'static str, TableId)],
    /// A capability that suffices instead of [`Self::capability`] for an update that writes
    /// only the listed columns, such as the activity time of a conversation people post in.
    pub activity: Option<(Capability, &'static [&'static str])>,
    /// Whether rows never enter a shared space, as they hold device-local values.
    pub device_local: bool,
    /// Columns a shared space holds only null or as empty text, as their values stay personal,
    /// such as agent instructions that steer one person's agents or a task's date reminders.
    pub withheld: &'static [&'static str],
}

impl WriteRule {
    /// A write that needs `capability`.
    pub const fn needs(capability: Capability) -> Self {
        Self {
            capability,
            at_root: None,
            open_at_root: &[],
            decision: None,
            author: None,
            editor: None,
            append_only: false,
            deletion: None,
            on_behalf: false,
            participants: &[],
            mentions: &[],
            owned_mentions: &[],
            attributed: &[],
            parent_author: false,
            parent_creator: false,
            creator_columns: &[],
            in_space: &[],
            in_space_or_ancestor: &[],
            anchored: &[],
            activity: None,
            device_local: false,
            withheld: &[],
        }
    }

    /// The same rule, holding `columns` only empty.
    pub const fn withheld(self, columns: &'static [&'static str]) -> Self {
        Self {
            withheld: columns,
            ..self
        }
    }

    /// The same rule, with `columns` attributing the row to the writer or no one.
    pub const fn attributed(self, columns: &'static [&'static str]) -> Self {
        Self {
            attributed: columns,
            ..self
        }
    }

    /// The same rule, binding the row to the creator of its first parent.
    pub const fn parent_author(self) -> Self {
        Self {
            parent_author: true,
            ..self
        }
    }

    /// The same rule, written only by the creator of the row's first parent or with the
    /// deletion capability.
    pub const fn parent_creator(self) -> Self {
        Self {
            parent_creator: true,
            ..self
        }
    }

    /// The same rule, with `columns` changed only by the row's creator.
    pub const fn creator_columns(self, columns: &'static [&'static str]) -> Self {
        Self {
            creator_columns: columns,
            ..self
        }
    }

    /// The same rule, with each column of `columns` naming a row of its table in the same
    /// space.
    pub const fn in_space(self, columns: &'static [(&'static str, TableId)]) -> Self {
        Self {
            in_space: columns,
            ..self
        }
    }

    /// The same rule, with each column of `columns` naming a row of its table in the same space
    /// or in a shared space it descends from.
    pub const fn in_space_or_ancestor(self, columns: &'static [(&'static str, TableId)]) -> Self {
        Self {
            in_space_or_ancestor: columns,
            ..self
        }
    }

    /// The same rule, with each column of `columns` filing the row under a row of its table
    /// that only the owner changes through a space rooting no row of that table.
    pub const fn anchored(self, columns: &'static [(&'static str, TableId)]) -> Self {
        Self {
            anchored: columns,
            ..self
        }
    }

    /// The same rule, with `capability` enough for an update of only `columns`.
    pub const fn activity(self, capability: Capability, columns: &'static [&'static str]) -> Self {
        Self {
            activity: Some((capability, columns)),
            ..self
        }
    }

    /// A rule for rows that never enter a shared space.
    pub const fn device_local() -> Self {
        Self {
            device_local: true,
            ..Self::needs(Capability::ManageSpace)
        }
    }

    /// The same rule, letting the author column name an agent the writer published.
    pub const fn on_behalf(self) -> Self {
        Self {
            on_behalf: true,
            ..self
        }
    }

    /// The same rule, with `columns` naming a person or an agent the writer published.
    pub const fn participants(self, columns: &'static [&'static str]) -> Self {
        Self {
            participants: columns,
            ..self
        }
    }

    /// The same rule, with `columns` naming any person or published agent.
    pub const fn mentions(self, columns: &'static [&'static str]) -> Self {
        Self {
            mentions: columns,
            ..self
        }
    }

    /// The same rule, with the rows of owned tables naming any person or published agent in
    /// the paired columns, by owned table and column.
    pub const fn owned_mentions(self, columns: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            owned_mentions: columns,
            ..self
        }
    }

    /// The same rule, letting a write of the root row that touches only `groups` need only the
    /// rule's capability.
    pub const fn open_at_root(self, groups: &'static [&'static str]) -> Self {
        Self {
            open_at_root: groups,
            ..self
        }
    }

    /// The same rule, with `decision` on rows of other people.
    pub const fn decided(self, decision: Decision) -> Self {
        Self {
            decision: Some(decision),
            ..self
        }
    }

    /// The same rule, needing `capability` to delete a row that does not go with its parent.
    pub const fn deleted_with(self, capability: Capability) -> Self {
        Self {
            deletion: Some(capability),
            ..self
        }
    }

    /// The same rule, needing `capability` for a write to the space's root row.
    pub const fn at_root(self, capability: Capability) -> Self {
        Self {
            at_root: Some(capability),
            ..self
        }
    }

    /// The same rule, bound to the author `column`.
    pub const fn author(self, column: &'static str) -> Self {
        Self {
            author: Some(column),
            ..self
        }
    }

    /// The same rule, with `column` naming the last writer.
    pub const fn editor(self, column: &'static str) -> Self {
        Self {
            editor: Some(column),
            ..self
        }
    }

    /// The same rule for an append-only table.
    pub const fn append_only(self) -> Self {
        Self {
            append_only: true,
            ..self
        }
    }
}

/// A decision a person other than a row's author takes on the row, such as accepting or
/// rejecting a suggestion. A write of an existing row that touches only `groups`, one of them
/// the first, is a decision: it needs `capability` instead of the rule's capability and is
/// exempt from the author binding, and each of `columns` names the writer's person or no one.
/// Any other write of the first group needs `capability` too, and a create names no one in
/// `columns`, so nobody records a decision without holding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    /// Capability a decision needs.
    pub capability: Capability,
    /// Groups a decision writes, the decided state first.
    pub groups: &'static [&'static str],
    /// Columns naming the person who decided.
    pub columns: &'static [&'static str],
}

/// The scope and write rule of one replicated table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableScope {
    /// Replicated table.
    pub table: TableId,
    /// Where its rows live.
    pub rule: ScopeRule,
    /// What a write in a shared space needs; `None` for a personal table.
    pub write: Option<WriteRule>,
}

/// A table that always lives in the personal space.
pub const fn personal(table: TableId) -> TableScope {
    TableScope {
        table,
        rule: ScopeRule::Personal,
        write: None,
    }
}

/// A table whose rows may root a space of `kind`.
pub const fn root(
    table: TableId,
    kind: ScopeKind,
    parents: &'static [Parent],
    write: WriteRule,
) -> TableScope {
    TableScope {
        table,
        rule: ScopeRule::Root { kind, parents },
        write: Some(write),
    }
}

/// A table whose rows live with their first set parent.
pub const fn under(table: TableId, parents: &'static [Parent], write: WriteRule) -> TableScope {
    TableScope {
        table,
        rule: ScopeRule::Under {
            parents,
            nesting: None,
            personal_when: None,
        },
        write: Some(write),
    }
}

impl TableScope {
    /// This table under its parents, except that a row whose immutable text `column` holds
    /// `value` stays in the personal space.
    ///
    /// # Panics
    ///
    /// Panics, at compile time for a constant, when the table is not declared under parents.
    pub const fn personal_when(self, column: &'static str, value: &'static str) -> Self {
        let ScopeRule::Under {
            parents, nesting, ..
        } = self.rule
        else {
            panic!("only a table under parents stays personal by a value");
        };
        Self {
            rule: ScopeRule::Under {
                parents,
                nesting,
                personal_when: Some(PersonalWhen { column, value }),
            },
            ..self
        }
    }
}

/// A table that is its own parent, walked through at most `nesting` of its rows in a row.
pub const fn nested(
    table: TableId,
    parents: &'static [Parent],
    nesting: u8,
    write: WriteRule,
) -> TableScope {
    TableScope {
        table,
        rule: ScopeRule::Under {
            parents,
            nesting: Some(nesting),
            personal_when: None,
        },
        write: Some(write),
    }
}

const fn column(name: &'static str) -> Parent {
    Parent::Column(name)
}

const COMMENT: WriteRule = WriteRule::needs(Capability::Comment);
const EDIT_TASKS: WriteRule = WriteRule::needs(Capability::EditTasks);
const EDIT_NOTES: WriteRule = WriteRule::needs(Capability::EditNotes);
const MANAGE_CHANNELS: WriteRule = WriteRule::needs(Capability::ManageChannels);
const MANAGE_SPACE: WriteRule = WriteRule::needs(Capability::ManageSpace);
const MEMBER: WriteRule = WriteRule::needs(Capability::Member);
/// A row a message's author adds once with the message or a revision of it.
const MESSAGE_PART: WriteRule = COMMENT.append_only().parent_author();

/// Quick notes stay personal.
pub const QUICK_NOTES: &[TableScope] = &[
    personal(quick_notes::TAGS_TABLE),
    personal(quick_notes::NOTES_TABLE),
    personal(quick_notes::ITEMS_TABLE),
    personal(quick_notes::REMINDERS_TABLE),
];

/// Portable preferences stay personal.
pub const PREFERENCES: &[TableScope] = &[personal(preferences::PREFERENCES_TABLE)];

/// User themes stay personal.
pub const THEMES: &[TableScope] = &[personal(themes::THEMES_TABLE)];

/// Contacts stay personal.
pub const CONTACTS: &[TableScope] = &[
    personal(contacts::CONTACTS_TABLE),
    personal(contacts::REQUESTS_TABLE),
    personal(contacts::CARD_TABLE),
];

/// The Music library stays personal.
pub const MUSIC: &[TableScope] = &[
    personal(music::ROOTS_TABLE),
    personal(music::ITEMS_TABLE),
    personal(music::SIGNALS_TABLE),
    personal(music::STATISTICS_TABLE),
    personal(music::LOCATIONS_TABLE),
    personal(music::COLLECTIONS_TABLE),
    personal(music::COLLECTION_ITEMS_TABLE),
    personal(music::PLAYLISTS_TABLE),
    personal(music::MEMBERSHIPS_TABLE),
    personal(music::SNOOZES_TABLE),
    personal(music::SOUNDSCAPES_TABLE),
    personal(music::PRESETS_TABLE),
    personal(music::PRESET_SOUNDS_TABLE),
    personal(music::ASSIGNMENTS_TABLE),
    personal(music::ROOT_LINKS_TABLE),
];

/// A project roots its space. Project groups, placements, view preferences, custom emojis, and
/// the primary working folder choice are each person's own arrangement, and an external working
/// folder, a directory on one person's device, stays personal under any project. Changing the project
/// itself, its structure, custom field definitions, and shared views needs `manage_space`;
/// changing tasks and their checklists, assignees, reviewers, dependencies, tags, values, and
/// history needs `edit_tasks`, and a history row names its writer. Adding an agent to the project
/// needs `edit_tasks` and names the writer and an agent the writer published; only that person,
/// or a writer holding `manage_space`, removes it. A shared project holds no Focus playlist,
/// work environment, or blocker rule reference and a shared task no date reminder, as those
/// point into or belong to one person's own data. A task, dependency, tag link, or value names
/// only rows of its own space.
pub const PROJECTS: &[TableScope] = &[
    personal(projects::GROUPS_TABLE),
    personal(projects::PLACEMENTS_TABLE),
    personal(projects::EVENT_DEFAULTS_TABLE),
    root(
        projects::PROJECTS_TABLE,
        ScopeKind::Project,
        &[],
        MANAGE_SPACE.withheld(&[
            "focus_playlist_id",
            "break_playlist_id",
            "work_environment_id",
            "blocker_ruleset_id",
        ]),
    ),
    under(
        projects::FOLDERS_TABLE,
        &[column("project_id")],
        MANAGE_SPACE,
    )
    .personal_when("kind", "external"),
    personal(projects::PRIMARY_FOLDERS_TABLE),
    under(
        projects::SECTIONS_TABLE,
        &[column("project_id")],
        MANAGE_SPACE,
    ),
    under(
        projects::STATUSES_TABLE,
        &[column("project_id")],
        MANAGE_SPACE,
    ),
    under(
        projects::PRIORITIES_TABLE,
        &[column("project_id")],
        MANAGE_SPACE,
    ),
    under(projects::TAGS_TABLE, &[column("project_id")], EDIT_TASKS),
    under(
        projects::TASKS_TABLE,
        &[column("project_id")],
        EDIT_TASKS
            .withheld(&["start_reminder_minutes", "due_reminder_minutes"])
            .in_space(&[
                ("parent_task_id", projects::TASKS_TABLE),
                ("section_id", projects::SECTIONS_TABLE),
                ("status_id", projects::STATUSES_TABLE),
            ]),
    ),
    under(projects::CHECKLIST_TABLE, &[column("task_id")], EDIT_TASKS),
    under(
        projects::TASK_PEOPLE_TABLE,
        &[column("task_id")],
        EDIT_TASKS.mentions(&["participant_id"]),
    ),
    under(
        projects::AGENTS_TABLE,
        &[column("project_id")],
        EDIT_TASKS
            .author("added_by_person_id")
            .participants(&["agent_id"]),
    ),
    under(
        projects::DEPENDENCIES_TABLE,
        &[column("blocking_task_id")],
        EDIT_TASKS.in_space(&[("blocked_task_id", projects::TASKS_TABLE)]),
    ),
    under(
        projects::TAG_LINKS_TABLE,
        &[column("task_id")],
        EDIT_TASKS.in_space(&[("tag_id", projects::TAGS_TABLE)]),
    ),
    under(
        projects::FIELDS_TABLE,
        &[column("project_id")],
        MANAGE_SPACE,
    ),
    under(projects::OPTIONS_TABLE, &[column("field_id")], MANAGE_SPACE),
    under(
        projects::VALUES_TABLE,
        &[column("task_id")],
        EDIT_TASKS
            .in_space(&[("field_id", projects::FIELDS_TABLE)])
            .owned_mentions(&[(projects::PERSON_VALUES_OWNED, "agent_id")]),
    ),
    under(
        projects::CHANGE_EVENTS_TABLE,
        &[column("task_id")],
        EDIT_TASKS.append_only().author("actor_person_id"),
    ),
    under(projects::VIEWS_TABLE, &[column("project_id")], MANAGE_SPACE),
    personal(projects::VIEW_PREFERENCES_TABLE),
    personal(projects::EMOJIS_TABLE),
];

/// Calendar stays personal, task to event links included.
pub const CALENDAR: &[TableScope] = &[
    personal(calendar::CALENDARS_TABLE),
    personal(calendar::OBJECTS_TABLE),
    personal(calendar::COMPONENTS_TABLE),
    personal(calendar::EVENTS_TABLE),
    personal(calendar::ARCHIVES_TABLE),
    personal(calendar::ARCHIVE_OBJECTS_TABLE),
    personal(calendar::TASK_EVENT_LINKS_TABLE),
];

/// Focus history stays personal.
pub const FOCUS: &[TableScope] = &[
    personal(focus::RUNS_TABLE),
    personal(focus::SEGMENTS_TABLE),
    personal(focus::RUN_EVENTS_TABLE),
    personal(focus::DEVICE_ACTIVITY_TABLE),
    personal(focus::CONTROL_REQUESTS_TABLE),
];

/// The distraction blocker stays personal.
pub const DISTRACTIONS: &[TableScope] = &[
    personal(distractions::SETTINGS_TABLE),
    personal(distractions::CATEGORY_RULES_TABLE),
    personal(distractions::CUSTOM_CATEGORIES_TABLE),
    personal(distractions::HOST_RULES_TABLE),
    personal(distractions::APP_RULES_TABLE),
    personal(distractions::USAGE_LIMITS_TABLE),
    personal(distractions::USAGE_TOTALS_TABLE),
    personal(distractions::BLOCK_EVENTS_TABLE),
    personal(distractions::DEVICE_APPS_TABLE),
    personal(distractions::APP_CATEGORY_RULES_TABLE),
    personal(distractions::APP_LIST_RULES_TABLE),
    personal(distractions::LIMIT_CATEGORIES_TABLE),
];

/// Notes folders and pages root spaces; content lives with its page. Assets, which no reference
/// ties to a page, stay personal. Editing a shared root's name, title, or appearance needs only
/// `edit_notes`, so editing inside it can stamp its edit time, while moving, trashing, or
/// archiving it needs `manage_space`. Commenters write threads, comments, suggestions, and
/// reactions; accepting or rejecting a suggestion needs `edit_notes`.
pub const NOTES: &[TableScope] = &[
    root(
        notes::FOLDERS_TABLE,
        ScopeKind::NotesFolder,
        &[column("parent_folder_id"), column("project_id")],
        EDIT_NOTES
            .at_root(Capability::ManageSpace)
            .open_at_root(&["name", "updated"]),
    ),
    root(
        notes::PAGES_TABLE,
        ScopeKind::NotesPage,
        &[
            column("child_block_id"),
            column("parent_data_source_id"),
            column("parent_row_page_id"),
            column("folder_id"),
            column("project_id"),
        ],
        EDIT_NOTES
            .at_root(Capability::ManageSpace)
            .open_at_root(&["title", "appearance", "updated"])
            .anchored(&[("project_id", projects::PROJECTS_TABLE)]),
    ),
    nested(
        notes::BLOCKS_TABLE,
        &[column("parent_block_id"), column("parent_page_id")],
        MAX_BLOCK_DEPTH,
        EDIT_NOTES,
    ),
    under(notes::DATABASES_TABLE, &[column("block_id")], EDIT_NOTES),
    under(
        notes::DATA_SOURCES_TABLE,
        &[column("database_id")],
        EDIT_NOTES,
    ),
    under(
        notes::DATA_SOURCE_TEMPLATES_TABLE,
        &[column("data_source_id")],
        EDIT_NOTES,
    ),
    under(notes::ALIASES_TABLE, &[column("page_id")], EDIT_NOTES),
    under(
        notes::PROPERTIES_TABLE,
        &[column("data_source_id")],
        EDIT_NOTES,
    ),
    under(notes::OPTIONS_TABLE, &[column("property_key")], EDIT_NOTES),
    under(notes::VALUES_TABLE, &[column("page_id")], EDIT_NOTES),
    under(
        notes::RELATION_EDGES_TABLE,
        &[column("source_page_id")],
        EDIT_NOTES,
    ),
    under(
        notes::VIEWS_TABLE,
        &[column("data_source_id"), column("database_id")],
        EDIT_NOTES,
    ),
    under(
        notes::PAGE_TEMPLATES_TABLE,
        &[column("source_page_id")],
        EDIT_NOTES,
    ),
    under(
        notes::THREADS_TABLE,
        &[column("parent_block_id"), column("parent_page_id")],
        COMMENT
            .editor("resolved_by")
            .deleted_with(Capability::ManageSpace),
    ),
    // Only the thread's creator, or an editor, places or moves the text a thread highlights.
    under(
        notes::ANCHORS_TABLE,
        &[Parent::Key],
        COMMENT.parent_creator().deleted_with(Capability::EditNotes),
    ),
    under(
        notes::COMMENTS_TABLE,
        &[column("thread_id")],
        COMMENT
            .author("created_by")
            .deleted_with(Capability::ManageSpace),
    ),
    under(
        notes::SUGGESTIONS_TABLE,
        &[column("block_id")],
        COMMENT.author("created_by").decided(Decision {
            capability: Capability::EditNotes,
            groups: &["status", "updated"],
            columns: &["accepted_by", "rejected_by"],
        }),
    ),
    personal(notes::ASSETS_TABLE),
    under(
        notes::REACTIONS_TABLE,
        &[column("comment_id")],
        COMMENT.author("created_by"),
    ),
];

/// Chat channels and conversations root spaces; a channel's conversation lives with its channel.
/// Participants, agents, approvals, read cursors, usage, and provider status stay personal. So do
/// agent channel access, scheduled messages, and work assignments with their inputs and updates:
/// they carry model selections, resolved instructions, folder ceilings, request payloads, and the
/// executing device, which never enter a shared space, and only their owner's devices write them.
pub const CHAT: &[TableScope] = &[
    personal(chat::PARTICIPANTS_TABLE),
    personal(chat::AGENTS_TABLE),
    personal(chat::POLICY_REVISIONS_TABLE),
    personal(chat::APP_SETTINGS_TABLE),
    under(
        chat::PROJECT_SETTINGS_TABLE,
        &[Parent::Key],
        MANAGE_SPACE.withheld(&["agent_instructions"]),
    ),
    root(
        chat::CONVERSATIONS_TABLE,
        ScopeKind::ChatConversation,
        &[
            Parent::ReferencedBy {
                table: chat::CHANNELS_TABLE,
                column: "conversation_id",
            },
            column("project_id"),
        ],
        MANAGE_CHANNELS
            .activity(Capability::Comment, &["last_activity_at", "updated_at"])
            .anchored(&[("project_id", projects::PROJECTS_TABLE)]),
    ),
    under(
        chat::MEMBERSHIPS_TABLE,
        &[column("conversation_id")],
        MANAGE_CHANNELS.participants(&["participant_id"]),
    ),
    personal(chat::CHANNEL_MEMBERSHIPS_TABLE),
    personal(chat::PUSH_APPROVALS_TABLE),
    personal(chat::REMEMBERED_APPROVALS_TABLE),
    root(
        chat::CHANNELS_TABLE,
        ScopeKind::ChatChannel,
        &[column("project_id")],
        MANAGE_CHANNELS
            .withheld(&["agent_instructions"])
            .anchored(&[("project_id", projects::PROJECTS_TABLE)]),
    ),
    under(
        chat::REPLY_THREADS_TABLE,
        &[column("conversation_id")],
        COMMENT
            .creator_columns(&["conversation_id", "created_at"])
            .deleted_with(Capability::ManageChannels),
    ),
    under(
        chat::ITEMS_TABLE,
        &[column("conversation_id")],
        COMMENT
            .creator_columns(&["order_key", "created_at"])
            .deleted_with(Capability::ManageChannels),
    ),
    under(
        chat::CHANNEL_NOTES_TABLE,
        &[column("channel_id")],
        COMMENT
            .editor("edited_by_participant_id")
            .attributed(&["proposed_by_participant_id"]),
    ),
    under(
        chat::MESSAGES_TABLE,
        &[Parent::Key],
        COMMENT
            .author("author_participant_id")
            .on_behalf()
            .deleted_with(Capability::ManageChannels),
    ),
    // The author deletes a message's revisions with the message, which takes the references
    // and attachments they carry with them. Revisions are never rewritten, and the parent
    // author binding keeps every other person's tombstone out unless it follows a deletion of
    // the message itself.
    under(
        chat::REVISIONS_TABLE,
        &[column("message_item_id")],
        COMMENT.parent_author().deleted_with(Capability::Comment),
    ),
    under(
        chat::REFERENCES_TABLE,
        &[column("message_revision_id")],
        MESSAGE_PART,
    ),
    under(
        chat::CHANNEL_TARGETS_TABLE,
        &[Parent::Key],
        MESSAGE_PART
            .in_space(&[("destination_conversation_id", chat::CONVERSATIONS_TABLE)])
            .in_space_or_ancestor(&[
                ("channel_id", chat::CHANNELS_TABLE),
                ("source_conversation_id", chat::CONVERSATIONS_TABLE),
            ]),
    ),
    under(
        chat::ENVIRONMENT_TARGETS_TABLE,
        &[Parent::Key],
        WriteRule::device_local(),
    ),
    under(
        chat::PARTICIPANT_TARGETS_TABLE,
        &[Parent::Key],
        MESSAGE_PART.mentions(&["participant_id"]),
    ),
    under(chat::FOLDER_TARGETS_TABLE, &[Parent::Key], MESSAGE_PART),
    under(chat::PATH_TARGETS_TABLE, &[Parent::Key], MESSAGE_PART),
    under(
        chat::TASK_TARGETS_TABLE,
        &[Parent::Key],
        MESSAGE_PART.in_space_or_ancestor(&[("task_id", projects::TASKS_TABLE)]),
    ),
    under(
        chat::PAGE_TARGETS_TABLE,
        &[Parent::Key],
        MESSAGE_PART.in_space_or_ancestor(&[("page_id", notes::PAGES_TABLE)]),
    ),
    // A reaction lives with its message and names the person who reacted, so only that
    // person's devices add or remove it.
    under(
        chat::REACTIONS_TABLE,
        &[column("message_item_id")],
        COMMENT.author("person_id"),
    ),
    personal(chat::CONVERSATION_CURSORS_TABLE),
    personal(chat::REPLY_CURSORS_TABLE),
    personal(chat::SCHEDULED_TABLE),
    personal(chat::RECURRENCES_TABLE),
    personal(chat::ASSIGNMENTS_TABLE),
    personal(chat::INPUTS_TABLE),
    personal(chat::SEMANTIC_UPDATES_TABLE),
    personal(chat::AGENT_USAGE_DAILY_TABLE),
    personal(chat::PROVIDER_STATUS_TABLE),
];

/// Device enrollment requests stay personal.
pub const ENROLLMENT: &[TableScope] = &[personal(enrollment::ENROLLMENTS_TABLE)];

/// A person's invitations, codes, received invitations, and joins stay personal. A member's
/// directory row lives in the space it names and only that member writes it, and so do each
/// agent the member publishes there and each grant of that agent. The scope context of a space
/// lives in it and only its managers write it.
pub const COLLABORATION: &[TableScope] = &[
    personal(collaboration::RECORDS_TABLE),
    TableScope {
        table: collaboration::MEMBERS_TABLE,
        rule: ScopeRule::InSpace("space_id"),
        write: Some(MEMBER.author("person_id")),
    },
    TableScope {
        table: collaboration::SCOPE_CONTEXT_TABLE,
        rule: ScopeRule::InSpace("space_id"),
        write: Some(MANAGE_SPACE),
    },
    TableScope {
        table: collaboration::AGENTS_TABLE,
        rule: ScopeRule::InSpace("space_id"),
        write: Some(MEMBER.author("person_id")),
    },
    TableScope {
        table: collaboration::GRANTS_TABLE,
        rule: ScopeRule::InSpace("space_id"),
        write: Some(MEMBER.author("person_id")),
    },
];

/// Scope rules of the vault domains, one list per domain.
pub const VAULT_SCOPES: &[&[TableScope]] = &[
    QUICK_NOTES,
    PREFERENCES,
    THEMES,
    CONTACTS,
    MUSIC,
    PROJECTS,
    CALENDAR,
    FOCUS,
    DISTRACTIONS,
    NOTES,
    CHAT,
    ENROLLMENT,
    COLLABORATION,
];

impl Manifest {
    /// The same manifest with the scope rules of `lists`. The flattened list lives for the rest
    /// of the process, like the manifest.
    pub fn with_scopes(self, lists: &[&'static [TableScope]]) -> Self {
        let scopes = lists.iter().flat_map(|list| list.iter().copied()).collect();
        Self {
            scopes: Box::leak(Vec::into_boxed_slice(scopes)),
            ..self
        }
    }

    /// Scope rule of a replicated table.
    pub fn scope(&self, table: TableId) -> Option<&'static TableScope> {
        self.scopes.iter().find(|scope| scope.table == table)
    }

    /// Why the scope rules are malformed. A manifest without scope rules declares none; one with
    /// any declares exactly one per replicated table. Parents are references the table declares
    /// into tables that can leave the personal space, every cycle of parents passes through a
    /// table that may root a space or is a nesting table's bounded walk of itself, a scope kind
    /// roots one table, device-owned tables stay personal, and write rules name columns the
    /// table has.
    pub(crate) fn scope_problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.scopes.is_empty() {
            return problems;
        }
        let mut seen = BTreeSet::new();
        for scope in self.scopes {
            let Some(table) = self.table(scope.table) else {
                problems.push(format!(
                    "scope rule for table id {} that is not replicated",
                    scope.table.0
                ));
                continue;
            };
            if !seen.insert(scope.table) {
                problems.push(format!("{}: scope rule declared twice", table.name));
            }
            for problem in self.table_scope_problems(table, scope) {
                problems.push(format!("{}: {problem}", table.name));
            }
        }
        for table in self.tables {
            if !seen.contains(&table.id) {
                problems.push(format!("{}: no scope rule", table.name));
            }
        }
        let mut kinds = BTreeMap::new();
        for scope in self.scopes {
            if let ScopeRule::Root { kind, .. } = scope.rule
                && kinds.insert(kind, scope.table).is_some()
            {
                problems.push(format!(
                    "scope kind {} roots more than one table",
                    kind.as_str()
                ));
            }
        }
        problems.extend(self.scope_cycle_problems());
        problems.extend(self.cascade_deletion_problems());
        problems
    }

    /// Tables that commenting alone writes and that bound rows cascade from without a
    /// deletion capability. A row is bound when its table names an author, binds it to its
    /// parent's author, or only adds rows; a table holds bound rows when a bound table, or a
    /// table that holds bound rows, names it as a parent fixed at creation that deletes the row
    /// with it. An append-only table needs none, as its rows go only with their parent.
    fn cascade_deletion_problems(&self) -> Vec<String> {
        let write = |table: TableId| self.scope(table).and_then(|scope| scope.write);
        let bound = |table: &TableSpec| {
            write(table.id).is_some_and(|rule| {
                rule.author.is_some()
                    || rule.append_only
                    || rule.parent_author
                    || rule.parent_creator
            })
        };
        let mut holding: BTreeSet<TableId> = BTreeSet::new();
        loop {
            let before = holding.len();
            for child in self.tables {
                if !bound(child) && !holding.contains(&child.id) {
                    continue;
                }
                let references = child
                    .references()
                    .filter(|(group, _, reference)| {
                        group.kind == MergeKind::Immutable
                            && reference.on_delete == super::OnDelete::Cascade
                    })
                    .map(|(_, _, reference)| reference.table);
                holding.extend(child.key_parent.into_iter().chain(references));
            }
            if holding.len() == before {
                break;
            }
        }
        holding
            .into_iter()
            .filter_map(|table| {
                let rule = write(table)?;
                (rule.capability == Capability::Comment
                    && rule.deletion.is_none()
                    && !rule.append_only)
                    .then(|| {
                    let name = self.table(table).map_or("?", |table| table.name);
                    format!("{name}: other people's rows cascade from it, so it needs a deletion capability")
                })
            })
            .collect()
    }

    fn table_scope_problems(&self, table: &TableSpec, scope: &TableScope) -> Vec<String> {
        let mut problems = Vec::new();
        match (scope.rule, scope.write) {
            (ScopeRule::Personal, Some(_)) => {
                problems.push("a personal table has no write rule".to_string());
            }
            (ScopeRule::Personal, None) => {}
            (_, None) => problems.push("a table that can be shared needs a write rule".to_string()),
            (rule, Some(write)) => {
                if table.owner.is_some() {
                    problems.push("a device-owned table stays personal".to_string());
                }
                problems.extend(write_problems(table, rule, write));
            }
        }
        match scope.rule {
            ScopeRule::Under { parents: [], .. } => {
                problems.push("a table under a parent declares one".to_string());
            }
            ScopeRule::Under {
                nesting: Some(nesting),
                parents,
                ..
            } => {
                if nesting == 0 {
                    problems.push("a nesting bound is at least one".to_string());
                }
                if !parents
                    .iter()
                    .any(|parent| self.parent_table(table, *parent) == Some(table.id))
                {
                    problems.push("a nesting bound needs the table as its own parent".to_string());
                }
            }
            ScopeRule::InSpace(column) if !immutable_column(table, column) => {
                problems.push(format!("space column {column} is not immutable"));
            }
            _ => {}
        }
        if let ScopeRule::Under {
            personal_when: Some(PersonalWhen { column, .. }),
            ..
        } = scope.rule
            && !immutable_column(table, column)
        {
            problems.push(format!("personal value column {column} is not immutable"));
        }
        for parent in scope.rule.parents() {
            match self.parent_table(table, *parent) {
                None => problems.push(format!(
                    "parent {} is not a declared reference",
                    parent_name(*parent)
                )),
                Some(target) => {
                    if self
                        .scope(target)
                        .is_some_and(|scope| scope.rule == ScopeRule::Personal)
                    {
                        problems.push(format!(
                            "parent {} crosses a personal table",
                            parent_name(*parent)
                        ));
                    }
                }
            }
        }
        problems
    }

    /// The table a parent of `table` points into, when `table` declares it.
    fn parent_table(&self, table: &TableSpec, parent: Parent) -> Option<TableId> {
        match parent {
            Parent::Column(column) => table
                .references()
                .find(|(_, _, reference)| reference.column == column)
                .map(|(_, _, reference)| reference.table),
            Parent::Key => table.key_parent,
            Parent::ReferencedBy {
                table: referrer,
                column,
            } => self.table(referrer).and_then(|referrer| {
                referrer
                    .references()
                    .any(|(_, _, reference)| {
                        reference.column == column && reference.table == table.id
                    })
                    .then_some(referrer.id)
            }),
        }
    }

    /// Cycles of parents that no scope root and no nesting bound cuts. A table that may root a
    /// space ends walks that reach a bound root, and a nesting table bounds its walk through
    /// itself; any other cycle could loop without a bound.
    fn scope_cycle_problems(&self) -> Vec<String> {
        let mut edges: BTreeMap<TableId, BTreeSet<TableId>> = BTreeMap::new();
        for scope in self.scopes {
            let ScopeRule::Under {
                parents, nesting, ..
            } = scope.rule
            else {
                continue;
            };
            let Some(table) = self.table(scope.table) else {
                continue;
            };
            for parent in parents {
                let Some(target) = self.parent_table(table, *parent) else {
                    continue;
                };
                let rooted = self
                    .scope(target)
                    .is_some_and(|scope| matches!(scope.rule, ScopeRule::Root { .. }));
                if rooted || (target == table.id && nesting.is_some()) {
                    continue;
                }
                edges.entry(table.id).or_default().insert(target);
            }
        }
        let mut problems = Vec::new();
        let mut done = BTreeSet::new();
        for start in edges.keys().copied() {
            let mut path = Vec::new();
            if let Some(cycle) = find_cycle(&edges, start, &mut path, &mut done) {
                let names = cycle
                    .iter()
                    .map(|id| self.table(*id).map_or("?", |table| table.name))
                    .collect::<Vec<_>>()
                    .join(" -> ");
                problems.push(format!("parents loop without a bound: {names}"));
            }
        }
        problems.dedup();
        problems
    }

    /// The summary lines of a table's scope rule, empty when the manifest declares none.
    pub(crate) fn scope_summary(&self, table: TableId) -> String {
        let mut text = String::new();
        let Some(scope) = self.scope(table) else {
            return text;
        };
        let parents = |parents: &[Parent]| {
            parents
                .iter()
                .map(|parent| match parent {
                    Parent::Column(column) => (*column).to_string(),
                    Parent::Key => "key".to_string(),
                    Parent::ReferencedBy { table, column } => format!("by {}.{column}", table.0),
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let _ = match scope.rule {
            ScopeRule::Personal => writeln!(text, "  scope personal"),
            ScopeRule::Root { kind, parents: [] } => {
                writeln!(text, "  scope root {}", kind.as_str())
            }
            ScopeRule::Root {
                kind,
                parents: list,
            } => {
                writeln!(
                    text,
                    "  scope root {} parents {}",
                    kind.as_str(),
                    parents(list)
                )
            }
            ScopeRule::Under {
                parents: list,
                nesting,
                personal_when,
            } => {
                let nesting = nesting.map_or_else(String::new, |depth| format!(" nesting {depth}"));
                let personal = personal_when.map_or_else(String::new, |when| {
                    format!(" personal when {}={}", when.column, when.value)
                });
                writeln!(text, "  scope under {}{nesting}{personal}", parents(list))
            }
            ScopeRule::InSpace(column) => writeln!(text, "  scope in space {column}"),
        };
        if let Some(write) = scope.write {
            let mut line = format!("  write {}", write.capability.as_str());
            if let Some(capability) = write.at_root {
                let _ = write!(line, " root {}", capability.as_str());
            }
            if !write.open_at_root.is_empty() {
                let _ = write!(line, " root open {}", write.open_at_root.join(","));
            }
            if let Some(decision) = write.decision {
                let _ = write!(
                    line,
                    " decision {} groups {} by {}",
                    decision.capability.as_str(),
                    decision.groups.join(","),
                    decision.columns.join(",")
                );
            }
            if let Some(column) = write.author {
                let _ = write!(line, " author {column}");
            }
            if let Some(column) = write.editor {
                let _ = write!(line, " editor {column}");
            }
            if write.append_only {
                line.push_str(" append only");
            }
            if let Some(capability) = write.deletion {
                let _ = write!(line, " delete {}", capability.as_str());
            }
            if write.on_behalf {
                line.push_str(" on behalf");
            }
            if !write.participants.is_empty() {
                let _ = write!(line, " participants {}", write.participants.join(","));
            }
            if !write.mentions.is_empty() {
                let _ = write!(line, " mentions {}", write.mentions.join(","));
            }
            if !write.owned_mentions.is_empty() {
                let columns: Vec<String> = write
                    .owned_mentions
                    .iter()
                    .map(|(owned, column)| format!("{owned}.{column}"))
                    .collect();
                let _ = write!(line, " owned mentions {}", columns.join(","));
            }
            if !write.attributed.is_empty() {
                let _ = write!(line, " attributed {}", write.attributed.join(","));
            }
            if write.parent_author {
                line.push_str(" parent author");
            }
            if write.parent_creator {
                line.push_str(" parent creator");
            }
            if !write.creator_columns.is_empty() {
                let _ = write!(line, " creator {}", write.creator_columns.join(","));
            }
            if !write.in_space.is_empty() {
                let columns: Vec<String> = write
                    .in_space
                    .iter()
                    .map(|(column, table)| format!("{column}->{}", table.0))
                    .collect();
                let _ = write!(line, " in space {}", columns.join(","));
            }
            if !write.in_space_or_ancestor.is_empty() {
                let columns: Vec<String> = write
                    .in_space_or_ancestor
                    .iter()
                    .map(|(column, table)| format!("{column}->{}", table.0))
                    .collect();
                let _ = write!(line, " in space or ancestor {}", columns.join(","));
            }
            if !write.anchored.is_empty() {
                let columns: Vec<String> = write
                    .anchored
                    .iter()
                    .map(|(column, table)| format!("{column}->{}", table.0))
                    .collect();
                let _ = write!(line, " anchored {}", columns.join(","));
            }
            if let Some((capability, columns)) = write.activity {
                let _ = write!(
                    line,
                    " activity {} {}",
                    capability.as_str(),
                    columns.join(",")
                );
            }
            if write.device_local {
                line.push_str(" device local");
            }
            if !write.withheld.is_empty() {
                let _ = write!(line, " withheld {}", write.withheld.join(","));
            }
            let _ = writeln!(text, "{line}");
        }
        text
    }
}

/// Why a write rule does not fit its table: author and editor columns must exist, an author
/// is fixed at creation or its table has a group fixed at creation whose writer is the
/// creator, only a table that may root a space has a root capability, open root groups and
/// decision groups exist, and a decision binds an authored row and names its deciders in the
/// decided group.
/// Whether `column` of `table` belongs to an immutable group.
fn immutable_column(table: &TableSpec, column: &str) -> bool {
    table.groups.iter().any(|group| {
        group.kind == MergeKind::Immutable && group.columns().iter().any(|spec| spec.name == column)
    })
}

fn write_problems(table: &TableSpec, rule: ScopeRule, write: WriteRule) -> Vec<String> {
    let mut problems = Vec::new();
    let has_column = |name: &str| {
        name == table.key_column
            || table
                .groups
                .iter()
                .any(|group| group.columns().iter().any(|column| column.name == name))
    };
    if let Some(column) = write.author {
        let created = table
            .groups
            .iter()
            .any(|group| group.kind == MergeKind::Immutable);
        if !has_column(column) {
            problems.push(format!("author column {column} is not a column"));
        } else if !created && column != table.key_column {
            problems.push(format!("author column {column} is not fixed at creation"));
        }
    }
    if let Some(column) = write.editor
        && !has_column(column)
    {
        problems.push(format!("editor column {column} is not a column"));
    }
    for column in write
        .participants
        .iter()
        .chain(write.mentions)
        .chain(write.attributed)
    {
        if !has_column(column) {
            problems.push(format!("participant column {column} is not a column"));
        }
    }
    for (owned, column) in write.owned_mentions {
        let found = table
            .groups
            .iter()
            .flat_map(|group| group.owned_tables())
            .find(|spec| spec.table == *owned);
        match found {
            None => problems.push(format!("owned mention table {owned} is not owned")),
            Some(spec) if !spec.columns.iter().any(|spec| spec.name == *column) => {
                problems.push(format!(
                    "owned mention column {owned}.{column} is not a column"
                ));
            }
            Some(_) => {}
        }
    }
    let columns = write
        .creator_columns
        .iter()
        .chain(write.in_space.iter().map(|(column, _)| column))
        .chain(write.in_space_or_ancestor.iter().map(|(column, _)| column))
        .chain(write.anchored.iter().map(|(column, _)| column))
        .chain(
            write
                .activity
                .iter()
                .flat_map(|(_, columns)| columns.iter()),
        )
        .chain(write.withheld);
    for column in columns {
        if !has_column(column) || *column == table.key_column {
            problems.push(format!("column {column} is not a value column"));
        }
    }
    for column in write.withheld {
        let empty = table
            .groups
            .iter()
            .flat_map(|group| group.columns())
            .find(|spec| spec.name == *column)
            .and_then(|spec| crate::withheld::empty_value(spec.ty));
        if empty.is_none() {
            problems.push(format!("withheld column {column} has no empty value"));
        }
    }
    if !write.creator_columns.is_empty()
        && !table
            .groups
            .iter()
            .any(|group| group.kind == MergeKind::Immutable)
    {
        problems.push("creator columns need a group fixed at creation".to_string());
    }
    if write.parent_creator
        && !matches!(rule, ScopeRule::Under { parents, .. } if matches!(parents.first(), Some(Parent::Key | Parent::Column(_))))
    {
        problems.push("a parent creator needs a first parent by key or column".to_string());
    }
    if write.parent_author
        && !matches!(rule, ScopeRule::Under { parents, .. } if matches!(parents.first(), Some(Parent::Key | Parent::Column(_))))
    {
        problems.push("a parent author needs a first parent by key or column".to_string());
    }
    if write.on_behalf && write.author.is_none() {
        problems.push("speaking for agents needs an author column".to_string());
    }
    if write.at_root.is_some() && !matches!(rule, ScopeRule::Root { .. }) {
        problems.push("a root capability needs a table that may root a space".to_string());
    }
    let has_group = |name: &str| table.groups.iter().any(|group| group.name == name);
    if !write.open_at_root.is_empty() && write.at_root.is_none() {
        problems.push("open root groups need a root capability".to_string());
    }
    for name in write.open_at_root {
        if !has_group(name) {
            problems.push(format!("open root group {name} is not a group"));
        }
    }
    if let Some(decision) = write.decision {
        if write.author.is_none() {
            problems.push("a decision needs an author column".to_string());
        }
        if decision.groups.is_empty() {
            problems.push("a decision writes no group".to_string());
        }
        for name in decision.groups {
            if !has_group(name) {
                problems.push(format!("decision group {name} is not a group"));
            }
        }
        for column in decision.columns {
            let in_decision = table.groups.iter().any(|group| {
                decision.groups.first() == Some(&group.name)
                    && group.columns().iter().any(|field| field.name == *column)
            });
            if !in_decision {
                problems.push(format!(
                    "decision column {column} is not in the decided group"
                ));
            }
        }
    }
    problems
}

fn parent_name(parent: Parent) -> String {
    match parent {
        Parent::Column(column) => column.to_string(),
        Parent::Key => "key".to_string(),
        Parent::ReferencedBy { table, column } => format!("referenced by {}.{column}", table.0),
    }
}

/// A cycle reachable from `node`, as the tables on it from its first repeated table.
fn find_cycle(
    edges: &BTreeMap<TableId, BTreeSet<TableId>>,
    node: TableId,
    path: &mut Vec<TableId>,
    done: &mut BTreeSet<TableId>,
) -> Option<Vec<TableId>> {
    if let Some(at) = path.iter().position(|id| *id == node) {
        let mut cycle = path[at..].to_vec();
        cycle.push(node);
        return Some(cycle);
    }
    if done.contains(&node) {
        return None;
    }
    path.push(node);
    for next in edges.get(&node).into_iter().flatten() {
        if let Some(cycle) = find_cycle(edges, *next, path, done) {
            return Some(cycle);
        }
    }
    path.pop();
    done.insert(node);
    None
}
