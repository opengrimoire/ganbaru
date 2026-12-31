//! Notes, Chat, Quick notes, and search tab actions.

use super::Run;
use crate::benchmark::seeded_vault::names;
use crate::notes::guard::{self, Item, NoteWrite};
use crate::scale_guards::actions::{
    done, next_cursor, paragraph_update, quick_notes_request, text,
};
use ganbaru_chat_contracts::models::ChatChannelId;
use ganbaru_chat_services::channels::{
    ChatDefaultsScope, ensure_chat_defaults, read_channel as read_channel_row,
    read_channels_for_plan_guard,
};
use ganbaru_chat_services::organization::{
    PostChatMessageCommand, notices::list_personal_notices_for_scale_guards,
    post_message_for_scale_guards, read_channel_page_for_plan_guard,
    read_reply_thread_page_for_plan_guard,
};
use ganbaru_navigation::NavigationSessions;
use ganbaru_notes::{NoteBlockHydrationRequest, project_history, reads, search, writes};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Blocks of each seeded large page on the full profiles.
const LARGE_PAGE_BLOCKS: u64 = 5_000;
/// Blocks per hydration request (`lib/stores/notes/hydration.ts`).
const HYDRATION_CHUNK: usize = 200;
/// Pages with fewer blocks render all of them (same file).
const VIRTUALIZED_FROM_BLOCKS: usize = 120;
/// Blocks a virtualized page hydrates first (same file).
const FIRST_HYDRATED_BLOCKS: usize = 80;
/// Results per Notes search (`lib/stores/notes/search.svelte.ts`).
const SEARCH_LIMIT: i64 = 20;
/// Messages per Chat channel page (`lib/api/chat/coordination.ts`).
const CHANNEL_PAGE_MESSAGES: u64 = 50;
/// Items per agent timeline page (`lib/api/chat/session.ts`).
const TIMELINE_PAGE_ITEMS: u32 = 100;
/// Notes per Quick notes page (`lib/api/quick-notes.ts`).
const QUICK_NOTES_PAGE: i64 = 60;
/// The Quick notes page the deep page action opens.
const DEEP_QUICK_NOTES_PAGE: u64 = 10;
/// Blocks the checkpointed project holds, about the average of a seeded project.
const CHECKPOINT_PROJECT_BLOCKS: i64 = 1_100;

/// Opens Notes: `stores/notes` loads the workspace shell.
pub(super) async fn notes_shell(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let shell = run
        .calls
        .call(
            &pool,
            "notes_load_workspace_shell",
            crate::notes::load_workspace_shell_for_first_use_contract(&pool),
        )
        .await;
    let value = done("serialize the Notes shell", serde_json::to_value(&shell));
    super::planning::count_rows(&value)
}

/// Opens a 5,000-block page: `stores/notes/editor-session.svelte.ts` opens the page, then
/// `stores/notes/hydration.ts` reads the outlines of nested blocks level by level and the
/// content of the first visible blocks the page read did not carry.
pub(super) async fn page_open(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let page_id = names::large_page_id(0);
    let opened = run
        .calls
        .call(&pool, "notes_open_page", reads::open_page(&pool, &page_id))
        .await;
    let opened = done("serialize the page", serde_json::to_value(&opened));
    let mut outlines = rows(&opened["outlines"]).clone();
    let loaded: BTreeSet<String> = rows(&opened["blocks"]["results"])
        .iter()
        .map(|block| id(block).to_string())
        .collect();

    let mut visited = BTreeSet::new();
    let mut frontier = parents_to_expand(&outlines);
    loop {
        frontier.retain(|id| visited.insert(id.clone()));
        if frontier.is_empty() {
            break;
        }
        let children = run
            .calls
            .call(
                &pool,
                "notes_get_block_outline_frontier",
                reads::block_outline_frontier(&pool, &page_id, &frontier),
            )
            .await;
        let children = done("serialize outlines", serde_json::to_value(&children));
        frontier = parents_to_expand(rows(&children));
        outlines.extend(rows(&children).iter().cloned());
    }

    let missing: Vec<String> = first_hydrated(&outlines)
        .into_iter()
        .filter(|id| !loaded.contains(id))
        .collect();
    for chunk in missing.chunks(HYDRATION_CHUNK) {
        let request = NoteBlockHydrationRequest {
            page_id: page_id.clone(),
            block_ids: chunk.to_vec(),
        };
        run.calls
            .call(
                &pool,
                "notes_hydrate_blocks",
                reads::hydrate_blocks(&pool, request),
            )
            .await;
    }
    let blocks: BTreeSet<&str> = outlines.iter().map(id).collect();
    run.expect_full("blocks", blocks.len() as u64, LARGE_PAGE_BLOCKS);
    blocks.len() as u64
}

fn rows(value: &Value) -> &Vec<Value> {
    value.as_array().expect("a list of rows")
}

fn id(row: &Value) -> &str {
    row["id"].as_str().expect("a row id")
}

/// Blocks whose children the page read left out.
fn parents_to_expand(outlines: &[Value]) -> Vec<String> {
    outlines
        .iter()
        .filter(|outline| outline["has_children"] == true && outline["type"] != "child_page")
        .map(|outline| id(outline).to_string())
        .collect()
}

/// The first blocks of the page in reading order, with the ancestors they hang from.
fn first_hydrated(outlines: &[Value]) -> Vec<String> {
    let mut children: BTreeMap<Option<&str>, Vec<&Value>> = BTreeMap::new();
    let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
    let mut known = BTreeSet::new();
    for outline in outlines {
        if !known.insert(id(outline)) {
            continue;
        }
        let parent = (outline["parent"]["type"] == "block_id")
            .then(|| outline["parent"]["block_id"].as_str().expect("a parent id"));
        if let Some(parent) = parent {
            parents.insert(id(outline), parent);
        }
        children.entry(parent).or_default().push(outline);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| {
            let order = |row: &Value| row["sort_order"].as_f64().unwrap_or_default();
            order(a).total_cmp(&order(b))
        });
    }
    let first = if known.len() < VIRTUALIZED_FROM_BLOCKS {
        known.len()
    } else {
        FIRST_HYDRATED_BLOCKS
    };
    let mut selected = Vec::new();
    let mut stack: Vec<&Value> = children
        .get(&None)
        .map(|roots| roots.iter().rev().copied().collect())
        .unwrap_or_default();
    while let Some(outline) = stack.pop() {
        if selected.len() == first {
            break;
        }
        selected.push(id(outline).to_string());
        if let Some(nested) = children.get(&Some(id(outline))) {
            stack.extend(nested.iter().rev().copied());
        }
    }
    let mut retained: BTreeSet<String> = selected.iter().cloned().collect();
    for block in selected.clone() {
        let mut parent = parents.get(block.as_str());
        while let Some(ancestor) = parent {
            if !retained.insert((*ancestor).to_string()) {
                break;
            }
            selected.push((*ancestor).to_string());
            parent = parents.get(ancestor);
        }
    }
    selected
}

/// The first paragraph of the first large page and the revision its editor would hold.
async fn edited_block(run: &Run) -> (String, String) {
    first_paragraph(run, &names::large_page_id(0)).await
}

/// The first paragraph of page `page_id` and the revision its editor would hold.
async fn first_paragraph(run: &Run, page_id: &str) -> (String, String) {
    let block_id = text(
        &run.pool,
        "SELECT id FROM notes_blocks
         WHERE page_id = ? AND type = 'paragraph' AND in_trash = 0
         ORDER BY order_key, id LIMIT 1",
        page_id,
    )
    .await;
    let request = NoteBlockHydrationRequest {
        page_id: page_id.to_string(),
        block_ids: vec![block_id.clone()],
    };
    let held = done(
        "read the edited block",
        reads::hydrate_blocks(&run.pool, request).await,
    );
    let held = done("serialize the block", serde_json::to_value(&held));
    let revision = find_revision(&held).expect("a served block has a content revision");
    (block_id, revision)
}

/// The content revision of the one block in a response.
fn find_revision(value: &Value) -> Option<String> {
    match value {
        Value::Object(fields) => fields
            .get("content_revision")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| fields.values().find_map(find_revision)),
        Value::Array(rows) => rows.iter().find_map(find_revision),
        _ => None,
    }
}

/// Saves one edited paragraph: the editor session sends one `notes_update_block` with the
/// content revision it holds (`stores/notes/persistence.ts`).
pub(super) async fn block_save(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let (block_id, revision) = edited_block(run).await;
    let update = paragraph_update(&format!("Saved by {}", run.operation_id("save")));
    run.calls
        .call(&pool, "notes_update_block", async {
            guard::require(&pool, &[Item::block(&block_id)], NoteWrite::Content).await?;
            let saved =
                writes::update_block_if_unchanged(&pool, &block_id, update, Some(&revision))
                    .await?;
            project_history::mutation_result(&pool, saved).await
        })
        .await;
    1
}

/// Searches Notes after one edit: `stores/notes/search.svelte.ts` asks for one window. The
/// index is current before the edit, so the read pays for that edit only.
pub(super) async fn search_after_edit(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let word = format!("contractword{}", run.pass);
    done(
        "bring the search index up to date",
        search::search_window(&pool, &word, Some(SEARCH_LIMIT), false, None).await,
    );
    let (block_id, revision) = edited_block(run).await;
    let update = paragraph_update(&word);
    done(
        "edit before the search",
        writes::update_block_if_unchanged(&pool, &block_id, update, Some(&revision)).await,
    );
    let found = run
        .calls
        .call(
            &pool,
            "notes_search_window",
            search::search_window(&pool, &word, Some(SEARCH_LIMIT), false, None),
        )
        .await;
    let found = done("serialize the results", serde_json::to_value(&found));
    let results = rows(&found["results"]).len() as u64;
    assert!(results > 0, "the search finds the edit");
    results
}

/// Lists the channels of a project: `chat_list_channels` (`api/chat/coordination.ts`), which
/// first makes sure the project has its default channel.
pub(super) async fn channel_list(run: &mut Run) -> u64 {
    project_channels(run).await
}

pub(super) async fn project_channels(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let project = run.large_project.id.clone();
    let channels = run
        .calls
        .call(&pool, "chat_list_channels", async {
            ensure_chat_defaults(&pool, ChatDefaultsScope::Project(&project)).await?;
            read_channels_for_plan_guard(&pool, Some(&project)).await
        })
        .await;
    channels.len() as u64
}

/// The channels of every project, for the sidebar (`stores/chat.svelte.ts`).
pub(super) async fn navigation_channels(run: &mut Run) {
    let pool = run.pool.clone();
    run.calls
        .call(&pool, "chat_list_navigation_channels", async {
            ensure_chat_defaults(&pool, ChatDefaultsScope::AllProjects).await?;
            read_channels_for_plan_guard(&pool, None).await
        })
        .await;
}

/// Opens the newest page of the 500-message channel
/// (`stores/chat/communication-controller.svelte.ts`).
pub(super) async fn channel_page(run: &mut Run) -> u64 {
    let channel = run.chat.channel.clone();
    let messages = read_channel(run, channel).await;
    run.expect_full("messages", messages, CHANNEL_PAGE_MESSAGES);
    messages
}

pub(super) async fn read_channel(run: &mut Run, channel: ChatChannelId) -> u64 {
    let pool = run.pool.clone();
    let page = run
        .calls
        .call(
            &pool,
            "chat_read_channel_page",
            read_channel_page_for_plan_guard(&pool, channel),
        )
        .await;
    page.messages.len() as u64
}

/// Opens one reply thread (same controller).
pub(super) async fn reply_thread(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let thread = run.chat.reply_thread.clone();
    let page = run
        .calls
        .call(
            &pool,
            "chat_read_reply_thread_page",
            read_reply_thread_page_for_plan_guard(&pool, &thread),
        )
        .await;
    assert!(!page.replies.is_empty(), "the thread has replies");
    page.replies.len() as u64
}

/// Opens the newest timeline page of an agent thread (`api/chat/session.ts`).
pub(super) async fn agent_timeline(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let thread = run.chat.thread.clone();
    let page = run
        .calls
        .call(
            &pool,
            "chat_read_timeline_page",
            ganbaru_chat::repository::reads::read_timeline_page(
                &pool,
                &thread,
                None,
                TIMELINE_PAGE_ITEMS,
            ),
        )
        .await;
    assert!(!page.items.is_empty(), "the thread has items");
    page.items.len() as u64
}

/// Reads the personal notices behind the notifications badge
/// (`stores/notifications.svelte.ts`).
pub(super) async fn personal_notices(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let now = run.clock.now_utc();
    let notices = run
        .calls
        .call(
            &pool,
            "chat_list_personal_notices",
            list_personal_notices_for_scale_guards(&pool, now),
        )
        .await;
    let notices = done("serialize the notices", serde_json::to_value(&notices));
    super::planning::count_rows(&notices)
}

/// Opens Quick notes (`api/quick-notes.ts`).
pub(super) async fn quick_notes_first_page(run: &mut Run) -> u64 {
    quick_notes_page(run, None).await
}

/// Scrolls Quick notes to its tenth page: the one read that page takes.
pub(super) async fn quick_notes_deep_page(run: &mut Run) -> u64 {
    let mut cursor = None;
    let mut reached = 1;
    while reached < DEEP_QUICK_NOTES_PAGE {
        let request = quick_notes_request(cursor.as_deref(), QUICK_NOTES_PAGE);
        let page = done(
            "earlier Quick notes page",
            ganbaru_quick_notes::list_window_from_pool(&run.pool, request).await,
        );
        let Some(next) = next_cursor(&page) else {
            break;
        };
        cursor = Some(next);
        reached += 1;
    }
    run.expect_full("page", reached, DEEP_QUICK_NOTES_PAGE);
    quick_notes_page(run, cursor.as_deref()).await
}

async fn quick_notes_page(run: &mut Run, cursor: Option<&str>) -> u64 {
    let pool = run.pool.clone();
    let page = run
        .calls
        .call(
            &pool,
            "quick_notes_list_window",
            ganbaru_quick_notes::list_window_from_pool(
                &pool,
                quick_notes_request(cursor, QUICK_NOTES_PAGE),
            ),
        )
        .await;
    let page = done("serialize the notes", serde_json::to_value(&page));
    rows(&page["notes"]).len() as u64
}

/// Posts one plain message to the 500-message channel: the post, the reload of the newest page,
/// and the read of the channel row (`stores/chat/organizational-controller.svelte.ts`). The
/// message names no agent, so no work starts.
pub(super) async fn message_post(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let channel = run.chat.channel.clone();
    let command = run.operation_id("post");
    let request: PostChatMessageCommand = done(
        "build the message",
        serde_json::from_value(serde_json::json!({
            "clientCommandId": command,
            "channelId": channel,
            "replyThreadId": null,
            "normalizedMarkdown": format!("Posted by {command}"),
            "richContent": { "schemaVersion": 1, "value": { "type": "document", "children": [] } },
            "attachmentIds": [],
            "references": [],
            "alsoSendToChannel": false,
        })),
    );
    let posted = run
        .calls
        .call(
            &pool,
            "chat_post_message",
            post_message_for_scale_guards(&pool, names::SEEDED_DEVICE_ID, &request),
        )
        .await;
    assert!(
        posted.assignment.is_none(),
        "a plain message starts no work"
    );
    read_channel(run, channel.clone()).await;
    run.calls
        .call(
            &pool,
            "chat_read_channel",
            read_channel_row(&pool, &channel),
        )
        .await;
    1
}

/// Saves one edited Quick note: the editor sends the whole note with the revision it holds
/// (`components/quick-notes/QuickNoteEditorModal.svelte`).
pub(super) async fn quick_note_save(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let note_id = text(
        &pool,
        "SELECT id FROM quick_notes
         WHERE archived = 0 AND trashed_at IS NULL AND body_plain_text <> ?
         ORDER BY id LIMIT 1",
        "",
    )
    .await;
    let held = done(
        "read the edited note",
        ganbaru_quick_notes::load_note_from_pool(&pool, &note_id).await,
    );
    let mut note = done("serialize the note", serde_json::to_value(&held));
    note["expectedRevision"] = note["revision"].clone();
    note["runs"] = serde_json::json!([{
        "content": format!("Saved by {}", run.operation_id("note")),
        "bold": false,
        "italic": false,
        "underline": false,
    }]);
    let update = done("build the note update", serde_json::from_value(note));
    run.calls
        .call(
            &pool,
            "quick_notes_update",
            ganbaru_quick_notes::update_from_pool(&pool, update),
        )
        .await;
    1
}

/// Writes the history checkpoint of one project after an edit in it: the timer of
/// `notes/history_timer.rs` asks for the checkpoints that are due. The
/// project is the one nearest to [`CHECKPOINT_PROJECT_BLOCKS`], so both profiles checkpoint about
/// the same content.
pub(super) async fn project_checkpoint(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let (project_id, pages, blocks): (String, i64, i64) = done(
        "pick the checkpoint project",
        sqlx::query_as(
            "SELECT page.project_id, count(DISTINCT page.id), count(block.id)
             FROM notes_pages page JOIN notes_blocks block ON block.page_id = page.id
             WHERE page.project_id IS NOT NULL
             GROUP BY page.project_id
             ORDER BY abs(count(block.id) - ?), page.project_id LIMIT 1",
        )
        .bind(CHECKPOINT_PROJECT_BLOCKS)
        .fetch_one(&pool)
        .await,
    );
    run.fact("projectPages", pages.unsigned_abs());
    run.fact("projectBlocks", blocks.unsigned_abs());
    let page_id = text(
        &pool,
        "SELECT page.id FROM notes_pages page
         WHERE page.project_id = ? AND page.in_trash = 0 AND EXISTS (
             SELECT 1 FROM notes_blocks block
             WHERE block.page_id = page.id AND block.type = 'paragraph' AND block.in_trash = 0
         )
         ORDER BY page.id LIMIT 1",
        &project_id,
    )
    .await;
    let (block_id, revision) = first_paragraph(run, &page_id).await;
    let update = paragraph_update(&format!("Changed by {}", run.operation_id("checkpoint")));
    done(
        "edit before the checkpoint",
        writes::update_block_if_unchanged(&pool, &block_id, update, Some(&revision)).await,
    );
    let versions = version_count(run, &project_id).await;
    let due = done(
        "make the checkpoint due",
        sqlx::query(
            "UPDATE notes_project_history_dirty SET force_checkpoint = 1 WHERE project_id = ?",
        )
        .bind(&project_id)
        .execute(&pool)
        .await,
    );
    assert_eq!(due.rows_affected(), 1, "the edit marks its project");
    run.calls
        .call(
            &pool,
            "notes_flush_due_project_history",
            ganbaru_notes::project_history::schedule::notes_flush_due_project_history(&pool),
        )
        .await;
    let created = version_count(run, &project_id).await - versions;
    assert_eq!(created, 1, "the edit makes one new version");
    created
}

async fn version_count(run: &Run, project_id: &str) -> u64 {
    text(
        &run.pool,
        "SELECT CAST(count(*) AS TEXT) FROM notes_project_history_versions WHERE project_id = ?",
        project_id,
    )
    .await
    .parse()
    .expect("version count")
}

/// Opens a search tab: `api/navigation-search.ts` opens a session with the client places and
/// weights, and the command reads the Notes places itself. The response is empty, so the rows
/// are the Notes pages, folders, and databases the command reads for the session; the client's
/// own places are left out because they cost no database work.
pub(super) async fn search_tab_open(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let mut read = 0;
    run.calls
        .call(&pool, "navigation_search_open", async {
            let rows = ganbaru_notes::workspace_shell::load_navigation_rows(&pool).await?;
            read = rows.pages.len() + rows.folders.len() + rows.databases.len();
            NavigationSessions::default()
                .open(
                    "action-contracts",
                    ganbaru_notes::navigation_places::notes_places(rows, String::new()),
                    Vec::new(),
                    Vec::new(),
                )
                .map_err(|error| error.to_string())
        })
        .await;
    read as u64
}
