//! Home space resolution over the vault scope rules: every walk the rules allow, scope roots at
//! each level, pending roots, and malformed chains, first over an in-memory row source and then
//! over the merge state of a sealed replica.

use std::collections::BTreeMap;

use ganbaru_sync_contracts::{Field, ScopeKind, SpaceId, TableId};

use super::block_on;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::Replica;
use crate::error::SyncResult;
use crate::manifest::TableSpec;
use crate::manifest::vault::notes::MAX_BLOCK_DEPTH;
use crate::manifest::vault::{VAULT_MANIFEST, calendar, chat, notes, projects};
use crate::merge;
use crate::scope::{Home, Referrers, Resolver, RowSource, Unresolved};

const SHARED: SpaceId = SpaceId::from_bytes([7; 16]);
const OTHER: SpaceId = SpaceId::from_bytes([9; 16]);

/// Rows and scope roots held in memory, counting reads.
#[derive(Default)]
struct Memory {
    rows: BTreeMap<(TableId, String), BTreeMap<String, Field>>,
    scopes: BTreeMap<(ScopeKind, String), (SpaceId, bool)>,
    reads: usize,
}

impl Memory {
    /// The same rows with row `key` of `table` holding the reference `fields`.
    fn row(mut self, table: TableId, key: &str, fields: &[(&str, &str)]) -> Self {
        let fields = fields
            .iter()
            .map(|(column, value)| ((*column).to_string(), Field::Text((*value).to_string())))
            .collect();
        self.rows.insert((table, key.to_string()), fields);
        self
    }

    /// The same rows with `key` rooting `space` as a scope of `kind`.
    fn root(mut self, kind: ScopeKind, key: &str, space: SpaceId, active: bool) -> Self {
        self.scopes.insert((kind, key.to_string()), (space, active));
        self
    }

    fn resolve(&mut self, table: TableId, key: &str) -> Home {
        let mut resolver = Resolver::new();
        block_on(resolver.resolve_in(&VAULT_MANIFEST, self, table, key)).unwrap()
    }
}

impl RowSource for Memory {
    async fn any_scope(&mut self) -> SyncResult<bool> {
        self.reads += 1;
        Ok(!self.scopes.is_empty())
    }

    async fn scope(&mut self, kind: ScopeKind, key: &str) -> SyncResult<Option<(SpaceId, bool)>> {
        self.reads += 1;
        Ok(self.scopes.get(&(kind, key.to_string())).copied())
    }

    async fn exists(&mut self, table: &TableSpec, key: &str) -> SyncResult<bool> {
        self.reads += 1;
        Ok(self.rows.contains_key(&(table.id, key.to_string())))
    }

    async fn field(
        &mut self,
        table: &TableSpec,
        key: &str,
        column: &str,
    ) -> SyncResult<Option<Field>> {
        self.reads += 1;
        Ok(self
            .rows
            .get(&(table.id, key.to_string()))
            .and_then(|fields| fields.get(column).cloned()))
    }

    async fn referrers(
        &mut self,
        table: &TableSpec,
        column: &str,
        key: &str,
    ) -> SyncResult<Referrers> {
        self.reads += 1;
        let target = Field::Text(key.to_string());
        let mut claims: Vec<String> = self
            .rows
            .iter()
            .filter(|((id, _), fields)| *id == table.id && fields.get(column) == Some(&target))
            .map(|((_, key), _)| key.clone())
            .collect();
        Ok(match claims.len() {
            0 => Referrers::None,
            1 => claims.pop().map_or(Referrers::None, Referrers::One),
            _ => Referrers::Many,
        })
    }
}

/// A shared project with a section, a task, and the task's children.
fn project_rows() -> Memory {
    Memory::default()
        .row(projects::PROJECTS_TABLE, "p", &[])
        .row(projects::SECTIONS_TABLE, "s", &[("project_id", "p")])
        .row(projects::PRIMARY_FOLDERS_TABLE, "p", &[])
        .row(projects::TASKS_TABLE, "t", &[("project_id", "p")])
        .row(projects::TASKS_TABLE, "u", &[("project_id", "p")])
        .row(projects::CHECKLIST_TABLE, "c", &[("task_id", "t")])
        .row(
            projects::DEPENDENCIES_TABLE,
            "d",
            &[("blocking_task_id", "t"), ("blocked_task_id", "u")],
        )
        .row(projects::FIELDS_TABLE, "f", &[("project_id", "p")])
        .row(projects::OPTIONS_TABLE, "o", &[("field_id", "f")])
        .row(projects::CHANGE_EVENTS_TABLE, "e", &[("task_id", "t")])
}

#[test]
fn scope_rules_cover_every_vault_table() {
    assert_eq!(VAULT_MANIFEST.scopes.len(), VAULT_MANIFEST.tables.len());
    assert_eq!(VAULT_MANIFEST.scope_problems(), Vec::<String>::new());
    for table in VAULT_MANIFEST.tables {
        assert!(VAULT_MANIFEST.scope(table.id).is_some(), "{}", table.name);
    }
}

#[test]
fn scope_rows_under_a_shared_project_live_in_its_space() {
    let mut memory = project_rows().root(ScopeKind::Project, "p", SHARED, true);
    for (table, key) in [
        (projects::PROJECTS_TABLE, "p"),
        (projects::SECTIONS_TABLE, "s"),
        (projects::PRIMARY_FOLDERS_TABLE, "p"),
        (projects::TASKS_TABLE, "t"),
        (projects::CHECKLIST_TABLE, "c"),
        (projects::DEPENDENCIES_TABLE, "d"),
        (projects::OPTIONS_TABLE, "o"),
        (projects::CHANGE_EVENTS_TABLE, "e"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(SHARED),
            "{table:?} {key}"
        );
    }
}

#[test]
fn scope_rows_of_an_unshared_project_stay_personal() {
    let mut memory = project_rows().root(ScopeKind::Project, "elsewhere", SHARED, true);
    assert_eq!(memory.resolve(projects::TASKS_TABLE, "t"), Home::Personal);
    assert_eq!(memory.resolve(projects::OPTIONS_TABLE, "o"), Home::Personal);
}

#[test]
fn scope_rows_under_a_pending_root_resolve_pending() {
    let mut memory = project_rows().root(ScopeKind::Project, "p", SHARED, false);
    assert_eq!(
        memory.resolve(projects::CHECKLIST_TABLE, "c"),
        Home::Pending(SHARED)
    );
}

#[test]
fn scope_without_any_root_reads_nothing_and_stays_personal() {
    let mut memory = project_rows();
    assert_eq!(
        memory.resolve(projects::CHECKLIST_TABLE, "c"),
        Home::Personal
    );
    assert_eq!(memory.reads, 1);
}

#[test]
fn scope_personal_tables_never_follow_a_shared_project() {
    let mut memory = project_rows()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(
            calendar::TASK_EVENT_LINKS_TABLE,
            "link",
            &[("task_id", "t")],
        )
        .row(projects::GROUPS_TABLE, "g", &[]);
    assert_eq!(
        memory.resolve(calendar::TASK_EVENT_LINKS_TABLE, "link"),
        Home::Personal
    );
    assert_eq!(memory.resolve(projects::GROUPS_TABLE, "g"), Home::Personal);
}

#[test]
fn scope_missing_parent_rows_leave_the_row_unresolved() {
    let mut memory = Memory::default()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(projects::CHECKLIST_TABLE, "c", &[("task_id", "gone")]);
    assert_eq!(
        memory.resolve(projects::CHECKLIST_TABLE, "c"),
        Home::Unresolved(Unresolved::Missing)
    );
    assert_eq!(
        memory.resolve(projects::CHECKLIST_TABLE, "never"),
        Home::Unresolved(Unresolved::Missing)
    );
}

/// A shared folder holding a nested folder with a page, its blocks, a database, and a subpage.
fn notes_rows() -> Memory {
    Memory::default()
        .row(notes::FOLDERS_TABLE, "top", &[])
        .row(
            notes::FOLDERS_TABLE,
            "inner",
            &[("parent_folder_id", "top")],
        )
        .row(notes::PAGES_TABLE, "page", &[("folder_id", "inner")])
        .row(notes::BLOCKS_TABLE, "b1", &[("parent_page_id", "page")])
        .row(
            notes::BLOCKS_TABLE,
            "b2",
            &[("parent_block_id", "b1"), ("parent_page_id", "page")],
        )
        .row(notes::DATABASES_TABLE, "db", &[("block_id", "b2")])
        .row(notes::DATA_SOURCES_TABLE, "ds", &[("database_id", "db")])
        .row(notes::PROPERTIES_TABLE, "prop", &[("data_source_id", "ds")])
        .row(notes::OPTIONS_TABLE, "opt", &[("property_key", "prop")])
        .row(
            notes::PAGES_TABLE,
            "row",
            &[("parent_data_source_id", "ds")],
        )
        .row(notes::VALUES_TABLE, "value", &[("page_id", "row")])
        .row(notes::PAGES_TABLE, "sub", &[("child_block_id", "b2")])
        .row(notes::THREADS_TABLE, "thread", &[("parent_block_id", "b1")])
        .row(notes::ANCHORS_TABLE, "thread", &[])
        .row(notes::COMMENTS_TABLE, "comment", &[("thread_id", "thread")])
        .row(
            notes::REACTIONS_TABLE,
            "reaction",
            &[("comment_id", "comment")],
        )
        .row(
            notes::SUGGESTIONS_TABLE,
            "suggestion",
            &[("block_id", "b2")],
        )
        .row(
            notes::VIEWS_TABLE,
            "view",
            &[("data_source_id", "ds"), ("database_id", "db")],
        )
}

#[test]
fn scope_notes_content_lives_with_the_nearest_shared_root() {
    let mut memory = notes_rows().root(ScopeKind::NotesFolder, "top", SHARED, true);
    for (table, key) in [
        (notes::FOLDERS_TABLE, "inner"),
        (notes::PAGES_TABLE, "page"),
        (notes::BLOCKS_TABLE, "b2"),
        (notes::OPTIONS_TABLE, "opt"),
        (notes::VALUES_TABLE, "value"),
        (notes::PAGES_TABLE, "sub"),
        (notes::ANCHORS_TABLE, "thread"),
        (notes::REACTIONS_TABLE, "reaction"),
        (notes::SUGGESTIONS_TABLE, "suggestion"),
        (notes::VIEWS_TABLE, "view"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(SHARED),
            "{table:?} {key}"
        );
    }

    let mut memory = notes_rows()
        .root(ScopeKind::NotesFolder, "top", SHARED, true)
        .root(ScopeKind::NotesPage, "sub", OTHER, true);
    assert_eq!(
        memory.resolve(notes::PAGES_TABLE, "sub"),
        Home::Space(OTHER)
    );
    assert_eq!(
        memory.resolve(notes::BLOCKS_TABLE, "b2"),
        Home::Space(SHARED)
    );
}

#[test]
fn scope_notes_folder_under_a_shared_project_follows_the_project() {
    let mut memory = Memory::default()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(projects::PROJECTS_TABLE, "p", &[])
        .row(notes::FOLDERS_TABLE, "folder", &[("project_id", "p")])
        .row(notes::PAGES_TABLE, "page", &[("folder_id", "folder")]);
    assert_eq!(
        memory.resolve(notes::PAGES_TABLE, "page"),
        Home::Space(SHARED)
    );
}

#[test]
fn scope_notes_page_under_a_project_without_a_folder_follows_the_project() {
    let mut memory = Memory::default()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(projects::PROJECTS_TABLE, "p", &[])
        .row(notes::PAGES_TABLE, "page", &[("project_id", "p")])
        .row(notes::BLOCKS_TABLE, "block", &[("parent_page_id", "page")]);
    for (table, key) in [(notes::PAGES_TABLE, "page"), (notes::BLOCKS_TABLE, "block")] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(SHARED),
            "{table:?} {key}"
        );
    }
}

#[test]
fn scope_notes_row_subpages_follow_their_row_page() {
    let mut memory = notes_rows()
        .root(ScopeKind::NotesPage, "row", OTHER, true)
        .row(
            notes::PAGES_TABLE,
            "row-sub",
            &[("parent_row_page_id", "row")],
        )
        .row(
            notes::BLOCKS_TABLE,
            "row-sub-block",
            &[("parent_page_id", "row-sub")],
        );
    for (table, key) in [
        (notes::PAGES_TABLE, "row-sub"),
        (notes::BLOCKS_TABLE, "row-sub-block"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(OTHER),
            "{table:?} {key}"
        );
    }
    let mut memory = notes_rows()
        .root(ScopeKind::NotesFolder, "top", SHARED, true)
        .row(
            notes::PAGES_TABLE,
            "row-sub",
            &[("parent_row_page_id", "row")],
        );
    assert_eq!(
        memory.resolve(notes::PAGES_TABLE, "row-sub"),
        Home::Space(SHARED)
    );
}

#[test]
fn scope_folder_loops_resolve_as_cycles() {
    let mut memory = Memory::default()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(notes::FOLDERS_TABLE, "a", &[("parent_folder_id", "b")])
        .row(notes::FOLDERS_TABLE, "b", &[("parent_folder_id", "a")])
        .row(notes::PAGES_TABLE, "page", &[("folder_id", "a")]);
    assert_eq!(
        memory.resolve(notes::PAGES_TABLE, "page"),
        Home::Unresolved(Unresolved::Cycle)
    );
}

/// A page holding a chain of `depth` nested blocks, `block-1` the deepest.
fn block_chain(depth: usize) -> Memory {
    let mut memory = Memory::default()
        .root(ScopeKind::NotesPage, "page", SHARED, true)
        .row(notes::PAGES_TABLE, "page", &[]);
    for level in 1..=depth {
        let key = format!("block-{level}");
        let parent = format!("block-{}", level + 1);
        memory = if level == depth {
            memory.row(notes::BLOCKS_TABLE, &key, &[("parent_page_id", "page")])
        } else {
            memory.row(notes::BLOCKS_TABLE, &key, &[("parent_block_id", &parent)])
        };
    }
    memory
}

#[test]
fn scope_block_chains_resolve_up_to_the_nesting_bound() {
    let depth = usize::from(MAX_BLOCK_DEPTH);
    assert_eq!(
        block_chain(depth).resolve(notes::BLOCKS_TABLE, "block-1"),
        Home::Space(SHARED)
    );
    assert_eq!(
        block_chain(depth + 1).resolve(notes::BLOCKS_TABLE, "block-1"),
        Home::Unresolved(Unresolved::TooDeep)
    );
}

/// A shared project with a channel, its conversation, and conversation content.
fn chat_rows() -> Memory {
    Memory::default()
        .row(projects::PROJECTS_TABLE, "p", &[])
        .row(
            chat::CHANNELS_TABLE,
            "channel",
            &[("project_id", "p"), ("conversation_id", "conv")],
        )
        .row(chat::CONVERSATIONS_TABLE, "conv", &[("project_id", "p")])
        .row(chat::CONVERSATIONS_TABLE, "direct", &[("project_id", "p")])
        .row(chat::ITEMS_TABLE, "item", &[("conversation_id", "conv")])
        .row(chat::MESSAGES_TABLE, "item", &[])
        .row(chat::REVISIONS_TABLE, "rev", &[("message_item_id", "item")])
        .row(
            chat::REFERENCES_TABLE,
            "ref",
            &[("message_revision_id", "rev")],
        )
        .row(
            chat::CHANNEL_NOTES_TABLE,
            "note",
            &[("channel_id", "channel")],
        )
        .row(chat::PROJECT_SETTINGS_TABLE, "p", &[])
}

#[test]
fn scope_a_channel_conversation_follows_its_channel() {
    let mut memory = chat_rows()
        .root(ScopeKind::Project, "p", SHARED, true)
        .root(ScopeKind::ChatChannel, "channel", OTHER, true);
    for (table, key) in [
        (chat::CONVERSATIONS_TABLE, "conv"),
        (chat::MESSAGES_TABLE, "item"),
        (chat::REFERENCES_TABLE, "ref"),
        (chat::CHANNEL_NOTES_TABLE, "note"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(OTHER),
            "{table:?} {key}"
        );
    }
    assert_eq!(
        memory.resolve(chat::CONVERSATIONS_TABLE, "direct"),
        Home::Space(SHARED)
    );
    assert_eq!(
        memory.resolve(chat::PROJECT_SETTINGS_TABLE, "p"),
        Home::Space(SHARED)
    );
}

#[test]
fn scope_a_direct_conversation_roots_its_own_space() {
    let mut memory = chat_rows()
        .root(ScopeKind::Project, "p", SHARED, true)
        .root(ScopeKind::ChatConversation, "direct", OTHER, false)
        .row(
            chat::ITEMS_TABLE,
            "direct-item",
            &[("conversation_id", "direct")],
        );
    assert_eq!(
        memory.resolve(chat::ITEMS_TABLE, "direct-item"),
        Home::Pending(OTHER)
    );
    assert_eq!(
        memory.resolve(chat::ITEMS_TABLE, "item"),
        Home::Space(SHARED)
    );
}

#[test]
fn scope_a_conversation_two_channels_claim_is_never_placed() {
    let mut memory = chat_rows()
        .root(ScopeKind::Project, "p", SHARED, true)
        .root(ScopeKind::ChatChannel, "channel", OTHER, true)
        .row(
            chat::CHANNELS_TABLE,
            "a-claim",
            &[("project_id", "p"), ("conversation_id", "conv")],
        );
    for (table, key) in [
        (chat::CONVERSATIONS_TABLE, "conv"),
        (chat::ITEMS_TABLE, "item"),
        (chat::MESSAGES_TABLE, "item"),
        (chat::REFERENCES_TABLE, "ref"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Unresolved(Unresolved::Contested),
            "{table:?} {key}"
        );
    }
    assert_eq!(
        memory.resolve(chat::CHANNEL_NOTES_TABLE, "note"),
        Home::Space(OTHER)
    );
}

#[test]
fn scope_a_task_discussion_follows_its_project() {
    let mut memory = Memory::default()
        .root(ScopeKind::Project, "p", SHARED, true)
        .row(projects::PROJECTS_TABLE, "p", &[])
        .row(
            chat::CONVERSATIONS_TABLE,
            "discussion",
            &[
                ("project_id", "p"),
                ("conversation_kind", "task_discussion"),
            ],
        )
        .row(
            chat::ITEMS_TABLE,
            "item",
            &[("conversation_id", "discussion")],
        );
    for (table, key) in [
        (chat::CONVERSATIONS_TABLE, "discussion"),
        (chat::ITEMS_TABLE, "item"),
    ] {
        assert_eq!(
            memory.resolve(table, key),
            Home::Space(SHARED),
            "{table:?} {key}"
        );
    }
}

#[test]
fn scope_resolver_remembers_walks_until_cleared() {
    fn resolve(memory: &mut Memory, resolver: &mut Resolver, table: TableId, key: &str) -> Home {
        block_on(resolver.resolve_in(&VAULT_MANIFEST, memory, table, key)).unwrap()
    }
    let mut memory = project_rows().root(ScopeKind::Project, "p", SHARED, true);
    let mut resolver = Resolver::new();
    assert_eq!(
        resolve(&mut memory, &mut resolver, projects::CHECKLIST_TABLE, "c"),
        Home::Space(SHARED)
    );
    let reads = memory.reads;
    assert_eq!(
        resolve(&mut memory, &mut resolver, projects::TASKS_TABLE, "t"),
        Home::Space(SHARED)
    );
    assert_eq!(memory.reads, reads);

    memory.scopes.clear();
    memory = memory.root(ScopeKind::Project, "elsewhere", OTHER, true);
    assert_eq!(
        resolve(&mut memory, &mut resolver, projects::TASKS_TABLE, "t"),
        Home::Space(SHARED)
    );
    resolver.clear();
    assert_eq!(
        resolve(&mut memory, &mut resolver, projects::TASKS_TABLE, "t"),
        Home::Personal
    );
}

#[test]
fn scope_resolves_through_merge_state_and_keeps_tombstoned_rows_home() {
    block_on(async {
        let mut replica = Replica::new(0, 211).await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();

        let mut resolver = Resolver::new();
        let home = resolver
            .resolve(
                &replica.engine,
                &mut replica.conn,
                projects::TASKS_TABLE,
                "task-a",
            )
            .await
            .unwrap();
        assert_eq!(home, Home::Personal);

        sqlx::query(
            "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
             VALUES (?, ?, 'shared', ?, 1)",
        )
        .bind(SHARED.as_bytes().as_slice())
        .bind(super::replica::VAULT_ID)
        .bind(replica.ctx.space.as_bytes().as_slice())
        .execute(&mut replica.conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
             VALUES ('project', ?, ?, 'active', 1)",
        )
        .bind(PROJECT)
        .bind(SHARED.as_bytes().as_slice())
        .execute(&mut replica.conn)
        .await
        .unwrap();

        resolver.clear();
        for (table, key) in [
            (projects::PROJECTS_TABLE, PROJECT),
            (projects::TASKS_TABLE, "task-a"),
        ] {
            let home = resolver
                .resolve(&replica.engine, &mut replica.conn, table, key)
                .await
                .unwrap();
            assert_eq!(home, Home::Space(SHARED), "{key}");
        }

        replica
            .exec("DELETE FROM project_tasks WHERE id = 'task-a'")
            .await;
        replica.seal().await.unwrap();
        let state: String = sqlx::query_scalar(
            "SELECT state FROM sync_rows WHERE table_id = ? AND row_key = 'task-a'",
        )
        .bind(merge::table_param(projects::TASKS_TABLE))
        .fetch_one(&mut replica.conn)
        .await
        .unwrap();
        assert_eq!(state, "tombstoned");
        resolver.clear();
        let home = resolver
            .resolve(
                &replica.engine,
                &mut replica.conn,
                projects::TASKS_TABLE,
                "task-a",
            )
            .await
            .unwrap();
        assert_eq!(home, Home::Space(SHARED));
    });
}
