//! Notes write rules judged in a shared space: a viewer writes nothing, a commenter writes
//! comments and suggestions but not blocks, an editor renames, restyles, and edits inside the
//! page or folder that roots the space but moves, archives, or trashes the root only with
//! manage, a suggestion is accepted or rejected only with edit and names its own decider, and a
//! thread names its own resolver, as a copied comment or resolved thread names its writer. Only
//! the owner files a page under a project through a space that holds no project. A
//! page or folder holding rows of other people is not shareable on its own, and a command reads
//! the home of a row it has not sealed yet.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, Change, RowKey, ScopeKind, ScopeRoot, SpaceId, TableId,
};

use super::block_on;
use super::notes::{BLOCK_A, CREATED, EDITED, PAGE, page_sql, root_block_sql};
use super::people::guest;
use super::projects::{PROJECT, project_sql};
use super::replica::{Replica, committed, owner_id, person, quoted};
use super::write_rules::{SALT, last_change, member};
use crate::enforce::{
    ANCHORED, AUTHOR, CAPABILITY, CREATOR_KEY, DECISION, Denial, EDITOR, Judge, Seen, Siblings,
    SpaceRoots, capability_bits,
};
use crate::manifest::scopes::Capability;
use crate::manifest::vault::notes::{
    BLOCKS_TABLE, COMMENTS_TABLE, FOLDERS_TABLE, PAGES_TABLE, SUGGESTIONS_TABLE, THREADS_TABLE,
};
use crate::scope::{Home, Resolver, Unresolved};

/// The shared space the rules are judged in.
const SPACE: SpaceId = SpaceId::from_bytes([0x5c; 16]);
const FOLDER: &str = "folder-shared";

/// The contact id of the vault's owner, who wrote every row of the fixture.
fn owner() -> PersonPublicKey {
    person().public_key()
}

/// The key of the fixture's thread, which the owner creates.
fn thread() -> String {
    committed("thread-a", &owner_id())
}

/// The key of the fixture's comment, which the owner creates.
fn comment() -> String {
    committed("comment-a", &owner_id())
}

/// The key of the fixture's open suggestion, which the owner creates.
fn suggestion() -> String {
    committed("suggestion-a", &owner_id())
}

/// The page with a thread, a comment, and an open suggestion by the owner, and a folder of
/// the project.
fn fixture_sql() -> String {
    let owner = quoted(&owner().contact_id());
    format!(
        "{page}{project}
         INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES ({folder}, {project_id}, 'Shared folder', {created}, {created});
         INSERT INTO notes_comment_threads
             (id, page_id, parent_type, parent_block_id, created_time, last_edited_time)
         VALUES ({thread}, {page_id}, 'block_id', {block}, {created}, {created});
         INSERT INTO notes_comments
             (id, thread_id, rich_text, plain_text, created_by, created_time, last_edited_time)
         VALUES ({comment}, {thread}, '[]', 'Check this', {owner}, {created}, {created});
         INSERT INTO notes_suggestions
             (id, page_id, block_id, created_by, range_start, range_end, original_text,
              proposed_text, created_time, last_edited_time)
         VALUES ({suggestion}, {page_id}, {block}, {owner}, 0, 5, 'first', 'later', {created},
                 {created});",
        page = page_sql(),
        project = project_sql(),
        folder = quoted(FOLDER),
        project_id = quoted(PROJECT),
        thread = quoted(&thread()),
        comment = quoted(&comment()),
        page_id = quoted(PAGE),
        block = quoted(BLOCK_A),
        suggestion = quoted(&suggestion()),
        created = quoted(CREATED),
    )
}

/// The anchor holding the fixture, sealed.
async fn fixture() -> Replica {
    let mut anchor = Replica::anchor(0, SALT).await;
    anchor.exec(&fixture_sql()).await;
    anchor.seal().await.unwrap();
    anchor
}

/// Runs `sql` on `replica`, seals it, and returns the change sealed for row `key` of `table`.
async fn sealed(replica: &mut Replica, sql: &str, table: TableId, key: &str) -> Change {
    replica.exec(sql).await;
    replica.seal().await.unwrap();
    last_change(replica, table, key).await
}

/// Records the shared space on `replica` with its root, `kind` row `key`, bound.
pub(super) async fn root(replica: &mut Replica, kind: &str, key: &str) {
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (?, ?, 'shared', ?, 1) ON CONFLICT (space_id) DO NOTHING",
    )
    .bind(SPACE.as_bytes().as_slice())
    .bind(super::replica::VAULT_ID)
    .bind(replica.ctx.space.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(kind)
    .bind(key)
    .bind(SPACE.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
}

/// Why `change` written by `key` holding `level` is denied in the shared space.
async fn judged(
    replica: &mut Replica,
    key: PersonPublicKey,
    level: AccessLevel,
    change: &Change,
) -> Option<Denial> {
    judged_with(replica, key, level.capabilities(), change).await
}

/// Why `change` written by `key` holding `held` is denied in the shared space, which names no
/// roots.
pub(super) async fn judged_with(
    replica: &mut Replica,
    key: PersonPublicKey,
    held: Capabilities,
    change: &Change,
) -> Option<Denial> {
    judged_under(replica, key, held, SpaceRoots::default(), change).await
}

/// Why `change` written by `key` holding `held` is denied in the shared space, whose log names
/// `roots`.
pub(super) async fn judged_under(
    replica: &mut Replica,
    key: PersonPublicKey,
    held: Capabilities,
    roots: SpaceRoots,
    change: &Change,
) -> Option<Denial> {
    Judge::member(SPACE, key, held)
        .with_roots(roots)
        .denies(
            &replica.engine,
            &mut replica.conn,
            change,
            Siblings::of(std::slice::from_ref(change)),
            Seen::Local,
            true,
        )
        .await
        .unwrap()
}

/// SQL writing `set` on the shared page with a fresh edit time.
fn page_update(set: &str) -> String {
    format!(
        "UPDATE notes_pages SET {set}, last_edited_time = {edited} WHERE id = {page};",
        edited = quoted(EDITED),
        page = quoted(PAGE),
    )
}

#[test]
fn an_editor_edits_inside_the_root_page_but_moves_archives_or_trashes_it_only_with_manage() {
    block_on(async {
        let mut anchor = fixture().await;
        let title = sealed(
            &mut anchor,
            &page_update("title = 'Renamed'"),
            PAGES_TABLE,
            PAGE,
        )
        .await;
        let icon = sealed(
            &mut anchor,
            &page_update("icon = '{\"type\":\"emoji\",\"emoji\":\"x\"}'"),
            PAGES_TABLE,
            PAGE,
        )
        .await;
        let block = sealed(
            &mut anchor,
            &root_block_sql("block-c", PAGE, "third", 3),
            BLOCKS_TABLE,
            "block-c",
        )
        .await;
        let archive = sealed(&mut anchor, &page_update("archived = 1"), PAGES_TABLE, PAGE).await;
        let trash = sealed(
            &mut anchor,
            &page_update(&format!(
                "archived = 0, in_trash = 1, trashed_time = {}",
                quoted(EDITED)
            )),
            PAGES_TABLE,
            PAGE,
        )
        .await;
        let editor = guest(0x81).public_key();

        // Before the page roots a space, archiving it is an ordinary edit.
        assert_eq!(
            judged(&mut anchor, editor, AccessLevel::CanEdit, &archive).await,
            None
        );

        root(&mut anchor, "notes_page", PAGE).await;
        for change in [&title, &icon, &block] {
            assert_eq!(
                judged(&mut anchor, editor, AccessLevel::CanEdit, change).await,
                None,
                "{change:?}"
            );
        }
        for change in [&archive, &trash] {
            assert_eq!(
                judged(&mut anchor, editor, AccessLevel::CanEdit, change).await,
                Some(CAPABILITY),
                "{change:?}"
            );
        }
        let managing = AccessLevel::CanEdit
            .capabilities()
            .union(capability_bits(Capability::ManageSpace));
        assert_eq!(
            judged_with(&mut anchor, editor, managing, &trash).await,
            None
        );

        // A viewer writes nothing and a commenter writes no page or block.
        for level in [AccessLevel::CanView, AccessLevel::CanComment] {
            for change in [&title, &block] {
                assert_eq!(
                    judged(&mut anchor, editor, level, change).await,
                    Some(CAPABILITY),
                    "{level:?} {change:?}"
                );
            }
        }
    });
}

/// SQL creating the workspace page `key` filed under `project`, a quoted key or `NULL`.
fn workspace_page_sql(key: &str, project: &str) -> String {
    format!(
        "INSERT INTO notes_pages
             (id, parent_type, project_id, title, created_time, last_edited_time)
         VALUES ({page}, 'workspace', {project}, 'Other', {created}, {created});",
        page = quoted(key),
        created = quoted(CREATED),
    )
}

/// Through a space that holds no project, a person with every capability other than the owner
/// neither files the shared page under a project nor takes it out of one, and creates pages
/// only under none, while a project space carries its project and judges the same writes by
/// capability alone.
#[test]
fn only_the_owner_files_a_page_under_a_project_through_a_space_without_one() {
    block_on(async {
        let mut anchor = fixture().await;
        let file = sealed(
            &mut anchor,
            &page_update(&format!("project_id = {}", quoted(PROJECT))),
            PAGES_TABLE,
            PAGE,
        )
        .await;
        let unfile = sealed(
            &mut anchor,
            &page_update("project_id = NULL"),
            PAGES_TABLE,
            PAGE,
        )
        .await;
        let filed = sealed(
            &mut anchor,
            &workspace_page_sql("page-filed", &quoted(PROJECT)),
            PAGES_TABLE,
            "page-filed",
        )
        .await;
        let loose = sealed(
            &mut anchor,
            &workspace_page_sql("page-loose", "NULL"),
            PAGES_TABLE,
            "page-loose",
        )
        .await;
        let member = guest(0x86).public_key();

        root(&mut anchor, "notes_page", PAGE).await;
        for change in [&file, &unfile, &filed] {
            assert_eq!(
                judged_with(&mut anchor, member, Capabilities::ALL, change).await,
                Some(ANCHORED),
                "{change:?}"
            );
        }
        assert_eq!(
            judged_with(&mut anchor, member, Capabilities::ALL, &loose).await,
            None
        );

        anchor.exec("DELETE FROM sync_scopes;").await;
        root(&mut anchor, "project", PROJECT).await;
        for change in [&file, &unfile, &filed, &loose] {
            assert_eq!(
                judged_with(&mut anchor, member, Capabilities::ALL, change).await,
                None,
                "{change:?}"
            );
        }
    });
}

/// An editor of a shared folder creates a page in it, filed under the folder's project as the
/// folder rules require.
#[test]
#[ignore = "folder shares are unreleased: the project filing rule denies this honest create until a folder space carries its folder's project, a prerequisite for releasing folders"]
fn an_editor_of_a_shared_folder_creates_a_page_in_it() {
    block_on(async {
        let mut anchor = fixture().await;
        let page = sealed(
            &mut anchor,
            &format!(
                "INSERT INTO notes_pages
                     (id, parent_type, folder_id, project_id, title, created_time,
                      last_edited_time)
                 VALUES ('page-in-folder', 'workspace', {folder}, {project}, 'Inside', {created},
                         {created});",
                folder = quoted(FOLDER),
                project = quoted(PROJECT),
                created = quoted(CREATED),
            ),
            PAGES_TABLE,
            "page-in-folder",
        )
        .await;
        root(&mut anchor, "notes_folder", FOLDER).await;
        let editor = guest(0x87).public_key();
        let denial = judged(&mut anchor, editor, AccessLevel::CanEdit, &page).await;
        assert_eq!(denial, None);
    });
}

#[test]
fn an_editor_renames_the_root_folder_but_deletes_it_only_with_manage() {
    block_on(async {
        let mut anchor = fixture().await;
        let rename = sealed(
            &mut anchor,
            &format!(
                "UPDATE notes_folders SET name = 'Renamed', last_edited_time = {}
                 WHERE id = {};",
                quoted(EDITED),
                quoted(FOLDER)
            ),
            FOLDERS_TABLE,
            FOLDER,
        )
        .await;
        let delete = sealed(
            &mut anchor,
            &format!("DELETE FROM notes_folders WHERE id = {};", quoted(FOLDER)),
            FOLDERS_TABLE,
            FOLDER,
        )
        .await;
        root(&mut anchor, "notes_folder", FOLDER).await;
        let editor = guest(0x82).public_key();
        assert_eq!(
            judged(&mut anchor, editor, AccessLevel::CanEdit, &rename).await,
            None
        );
        assert_eq!(
            judged(&mut anchor, editor, AccessLevel::CanEdit, &delete).await,
            Some(CAPABILITY)
        );
    });
}

#[test]
fn a_commenter_comments_and_suggests_but_only_an_editor_decides_a_suggestion() {
    block_on(async {
        let mut anchor = fixture().await;
        let owner_id = quoted(&owner().contact_id());
        let comment = last_change(&mut anchor, COMMENTS_TABLE, &comment()).await;
        let suggestion = last_change(&mut anchor, SUGGESTIONS_TABLE, &suggestion()).await;
        let accept = sealed(
            &mut anchor,
            &format!(
                "UPDATE notes_suggestions
                 SET status = 'accepted', accepted_at = {edited}, accepted_by = {owner_id},
                     last_edited_time = {edited}
                 WHERE id = {id};",
                edited = quoted(EDITED),
                id = quoted(suggestion.row.as_str()),
            ),
            SUGGESTIONS_TABLE,
            suggestion.row.as_str(),
        )
        .await;
        let decided_key = committed("suggestion-b", &owner().contact_id());
        let decided = sealed(
            &mut anchor,
            &format!(
                "INSERT INTO notes_suggestions
                     (id, page_id, block_id, created_by, status, range_start, range_end,
                      original_text, proposed_text, accepted_at, accepted_by, created_time,
                      last_edited_time)
                 VALUES ({id}, {page}, {block}, {owner_id}, 'accepted', 0, 5, 'first',
                         'other', {edited}, {owner_id}, {created}, {created});",
                id = quoted(&decided_key),
                page = quoted(PAGE),
                block = quoted(BLOCK_A),
                edited = quoted(EDITED),
                created = quoted(CREATED),
            ),
            SUGGESTIONS_TABLE,
            &decided_key,
        )
        .await;
        root(&mut anchor, "notes_page", PAGE).await;
        let owner = owner();
        let stranger = guest(0x83).public_key();

        // The owner's comment and suggestion are what a commenter may write.
        for change in [&comment, &suggestion] {
            assert_eq!(
                judged(&mut anchor, owner, AccessLevel::CanComment, change).await,
                None,
                "{change:?}"
            );
            assert_eq!(
                judged(&mut anchor, owner, AccessLevel::CanView, change).await,
                Some(CAPABILITY),
                "{change:?}"
            );
        }

        // An editor decides a suggestion someone else made, naming themselves; a commenter
        // cannot, and a decision naming someone else is denied whoever writes it.
        assert_eq!(
            judged(&mut anchor, owner, AccessLevel::CanEdit, &accept).await,
            None
        );
        assert_eq!(
            judged(&mut anchor, owner, AccessLevel::CanComment, &accept).await,
            Some(CAPABILITY)
        );
        assert_eq!(
            judged(&mut anchor, stranger, AccessLevel::CanEdit, &accept).await,
            Some(DECISION)
        );

        // A suggestion is created undecided.
        assert_eq!(
            judged(&mut anchor, owner, AccessLevel::CanEdit, &decided).await,
            Some(DECISION)
        );

        // Anyone else writing the suggestion itself is still bound to its author, under a key
        // of their own as under the key the author minted.
        let mut restated = suggestion.clone();
        restated.row = RowKey::new(committed("suggestion-a", &stranger.contact_id())).unwrap();
        assert_eq!(
            judged(&mut anchor, stranger, AccessLevel::CanComment, &restated).await,
            Some(AUTHOR)
        );
        assert_eq!(
            judged(&mut anchor, stranger, AccessLevel::CanComment, &suggestion).await,
            Some(CREATOR_KEY)
        );
    });
}

#[test]
fn a_thread_names_its_own_resolver() {
    block_on(async {
        let mut anchor = fixture().await;
        let resolve = sealed(
            &mut anchor,
            &format!(
                "UPDATE notes_comment_threads
                 SET status = 'resolved', resolved_at = {edited}, resolved_by = {owner},
                     last_edited_time = {edited}
                 WHERE id = {thread};",
                edited = quoted(EDITED),
                owner = quoted(&owner().contact_id()),
                thread = quoted(&thread()),
            ),
            THREADS_TABLE,
            &thread(),
        )
        .await;
        root(&mut anchor, "notes_page", PAGE).await;
        assert_eq!(
            judged(&mut anchor, owner(), AccessLevel::CanComment, &resolve).await,
            None
        );
        assert_eq!(
            judged(
                &mut anchor,
                guest(0x84).public_key(),
                AccessLevel::CanComment,
                &resolve
            )
            .await,
            Some(EDITOR)
        );
        assert_eq!(
            judged(&mut anchor, owner(), AccessLevel::CanView, &resolve).await,
            Some(CAPABILITY)
        );
    });
}

/// A duplicated block carries its comment threads as new rows its writer creates, so a copy is
/// accepted only when it names its writer as each comment's author and as the resolver of a
/// thread copied resolved; Notes copies only such rows, and every replica judges a copy alike.
#[test]
fn a_copied_comment_or_resolved_thread_names_its_writer() {
    block_on(async {
        let mut anchor = fixture().await;
        let owner = owner();
        let stranger = guest(0x85).public_key();
        let copy = |thread: &str, resolver: &PersonPublicKey, author: &PersonPublicKey| {
            format!(
                "INSERT INTO notes_comment_threads
                     (id, page_id, parent_type, parent_block_id, status, resolved_at,
                      resolved_by, created_time, last_edited_time)
                 VALUES ({thread}, {page}, 'block_id', {block}, 'resolved', {edited},
                         {resolver}, {created}, {created});
                 INSERT INTO notes_comments
                     (id, thread_id, rich_text, plain_text, created_by, created_time,
                      last_edited_time)
                 VALUES ({comment}, {thread}, '[]', 'Copied', {author}, {created}, {created});",
                thread = quoted(thread),
                comment = quoted(&format!("{thread}-comment")),
                page = quoted(PAGE),
                block = quoted(BLOCK_A),
                edited = quoted(EDITED),
                created = quoted(CREATED),
                resolver = quoted(&resolver.contact_id()),
                author = quoted(&author.contact_id()),
            )
        };
        // The owner writes both copies, so both commit to the owner.
        let own_key = committed("thread-own-copy", &owner_id());
        let their_key = committed("thread-their-copy", &owner_id());
        let (own, theirs) = (own_key.as_str(), their_key.as_str());
        anchor.exec(&copy(own, &owner, &owner)).await;
        anchor.exec(&copy(theirs, &stranger, &stranger)).await;
        anchor.seal().await.unwrap();
        let own_thread = last_change(&mut anchor, THREADS_TABLE, own).await;
        let own_comment = last_change(&mut anchor, COMMENTS_TABLE, &format!("{own}-comment")).await;
        let their_thread = last_change(&mut anchor, THREADS_TABLE, theirs).await;
        let their_comment =
            last_change(&mut anchor, COMMENTS_TABLE, &format!("{theirs}-comment")).await;
        root(&mut anchor, "notes_page", PAGE).await;

        for change in [&own_thread, &own_comment] {
            assert_eq!(
                judged(&mut anchor, owner, AccessLevel::CanComment, change).await,
                None,
                "{change:?}"
            );
        }
        assert_eq!(
            judged(&mut anchor, owner, AccessLevel::CanComment, &their_thread).await,
            Some(EDITOR)
        );
        assert_eq!(
            judged(&mut anchor, owner, AccessLevel::CanComment, &their_comment).await,
            Some(AUTHOR)
        );
    });
}

/// The rows a share of the `kind` row `key` out of the anchor's space by the owner would move
/// that its baseline could not restate, as table and key.
async fn unrestatable(anchor: &mut Replica, kind: ScopeKind, key: &str) -> Vec<(TableId, String)> {
    let parent = anchor.ctx.space;
    let root = ScopeRoot {
        kind,
        key: RowKey::new(key).unwrap(),
    };
    anchor
        .engine
        .unrestatable_rows(&mut anchor.conn, parent, &root, &owner())
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.table, row.row_key))
        .collect()
}

/// Sharing a page or folder out of a shared space is refused while it holds a row another
/// person created, which the sharer's baseline could not restate, and allowed once it holds
/// only the sharer's rows.
#[test]
fn a_page_or_folder_holding_rows_of_other_people_is_not_shareable_on_its_own() {
    block_on(async {
        let mut anchor = fixture().await;
        assert_eq!(
            unrestatable(&mut anchor, ScopeKind::NotesPage, PAGE).await,
            Vec::new()
        );
        assert_eq!(
            unrestatable(&mut anchor, ScopeKind::NotesFolder, FOLDER).await,
            Vec::new()
        );

        let editing = AccessLevel::CanEdit.capabilities();
        let (holder, mut editor) = member(&mut anchor, 0x85, 1, editing).await;
        let holder_id = holder.public_key().contact_id();
        let theirs = committed("comment-theirs", &holder_id);
        editor
            .exec(&format!(
                "INSERT INTO notes_comments
                     (id, thread_id, rich_text, plain_text, created_by, created_time,
                      last_edited_time)
                 VALUES ({comment}, {thread}, '[]', 'Theirs', {author}, {created},
                         {created});
                 INSERT INTO notes_pages
                     (id, parent_type, project_id, folder_id, title, created_time,
                      last_edited_time)
                 VALUES ('page-theirs', 'workspace', {project}, {folder}, 'Theirs', {created},
                         {created});",
                comment = quoted(&theirs),
                thread = quoted(&thread()),
                author = quoted(&holder_id),
                project = quoted(PROJECT),
                folder = quoted(FOLDER),
                created = quoted(CREATED),
            ))
            .await;
        let report = editor.seal().await.unwrap();
        assert_eq!(
            (report.changes, report.denied_changes),
            (2, 0),
            "{report:?}"
        );
        anchor.pull(&mut editor).await;

        assert_eq!(
            unrestatable(&mut anchor, ScopeKind::NotesPage, PAGE).await,
            vec![(COMMENTS_TABLE, theirs)]
        );
        assert_eq!(
            unrestatable(&mut anchor, ScopeKind::NotesFolder, FOLDER).await,
            vec![(PAGES_TABLE, "page-theirs".to_string())]
        );
        let root = ScopeRoot {
            kind: ScopeKind::NotesPage,
            key: RowKey::new(PAGE).unwrap(),
        };
        let parent = anchor.ctx.space;
        let refused = anchor
            .engine
            .check_shareable(&mut anchor.conn, parent, &root, &owner())
            .await;
        assert!(
            matches!(refused, Err(crate::SyncError::Unrestatable(ref rows)) if rows.len() == 1),
            "{refused:?}"
        );
    });
}

/// The home of row `key` of `table` read from domain rows, then from merge state.
async fn homes(replica: &mut Replica, table: TableId, key: &str) -> (Home, Home) {
    let materialized = Resolver::new()
        .resolve_materialized(&replica.engine, &mut replica.conn, table, key)
        .await
        .unwrap();
    let merged = Resolver::new()
        .resolve(&replica.engine, &mut replica.conn, table, key)
        .await
        .unwrap();
    (materialized, merged)
}

#[test]
fn a_command_reads_the_home_of_an_unsealed_row_from_its_domain_rows() {
    block_on(async {
        let mut anchor = fixture().await;
        assert_eq!(
            homes(&mut anchor, BLOCKS_TABLE, BLOCK_A).await,
            (Home::Personal, Home::Personal),
            "without a recorded root every row is personal"
        );

        root(&mut anchor, ScopeKind::NotesFolder.as_str(), FOLDER).await;
        anchor
            .exec(&format!(
                "INSERT INTO notes_pages
                     (id, parent_type, folder_id, title, created_time, last_edited_time)
                 VALUES ('page-new', 'workspace', {folder}, 'New', {created}, {created});
                 {block}",
                folder = quoted(FOLDER),
                created = quoted(CREATED),
                block = root_block_sql("block-new", "page-new", "draft", 1),
            ))
            .await;
        assert_eq!(
            homes(&mut anchor, BLOCKS_TABLE, "block-new").await,
            (Home::Space(SPACE), Home::Unresolved(Unresolved::Missing)),
            "a row not sealed yet resolves through its domain parents"
        );
        assert_eq!(
            homes(&mut anchor, FOLDERS_TABLE, FOLDER).await.0,
            Home::Space(SPACE)
        );
        assert_eq!(
            homes(&mut anchor, COMMENTS_TABLE, &comment()).await.0,
            Home::Personal,
            "a comment of a page outside the root stays personal"
        );
        assert_eq!(
            homes(&mut anchor, PAGES_TABLE, "page-gone").await.0,
            Home::Unresolved(Unresolved::Missing)
        );
    });
}
