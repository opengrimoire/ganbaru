//! Conflicts on a Notes page: its title, block text, property values, discussion status, and
//! comment bodies.
//!
//! Concurrent edits from linked devices whose values differ leave one displayed value on every
//! replica and the others as versions to choose from. Keeping the displayed version seals the
//! group; using another version writes it through the same path as a local edit, then seals the
//! group, so the conflict closes on every device. Block text can also keep every version: the
//! displayed one stays in the block and the others follow it as new blocks.
//!
//! A block text resolution reports the block's text before and after it and the blocks it added,
//! so the view can undo it with [`change_block_text_from_pool`] and offer the choice again. Every
//! block text a choice sets aside is recorded in the page's history first, so it stays
//! restorable after the view forgets the choice.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::manifest::vault::notes::{
    BLOCKS_TABLE, COMMENTS_TABLE, PAGES_TABLE, THREADS_TABLE, VALUES_TABLE, block_group,
    comment_group, page_group, thread_group, value_group,
};
use ganbaru_sync::{
    ConflictDetail, ConflictVersion, DeviceNames, DeviceRef, Engine, local, provenance,
};
use ganbaru_sync_contracts::{Field, GroupId, SpaceId, TableId, Value as SyncValue, WriterId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::block_storage::compose_block_content;
use crate::comments::{resolve_comment_thread_tx, update_comment_tx};
use crate::models::{
    NoteAppendBlockChildren, NoteBlockUpdate, NoteBlockWrite, NoteCommentUpdate, NotePageUpdate,
    NoteParent,
};
use crate::page_history::{
    SET_ASIDE_REASON, SetAsideBlock, record_page_snapshot_tx, record_set_aside_block_snapshot_tx,
};
use crate::page_property_storage::write_page_property_value;
use crate::people::{NotesPeople, NotesPersonLabel};
use crate::project_history::{ensure_page_baseline_for_mutation, mark_page_dirty_tx};
use crate::validation::{
    require_uuid, validate_block_update, validate_children_count, validate_page_update,
};
use crate::writes::{
    append_block_children_tx, new_note_id, rich_text, trash_block_tx, update_block_tx,
    update_page_tx,
};

/// Stable conflict outcomes, independent of diagnostic wording.
#[derive(Debug, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum NotesConflictError {
    /// The conflict or the chosen version no longer exists; reload and show the current state.
    Resolved(String),
    /// The chosen block version cannot be written because the block's type no longer stores
    /// text it can hold; keep the shown version or edit the block.
    Unfit(String),
    /// The block changed after the outcome being undone, so undoing it would overwrite that
    /// change.
    Changed(String),
    Failed(String),
}

/// Most blocks one block text change adds or trashes, the limit of one block append.
const MAX_CHANGE_BLOCKS: usize = 100;

impl From<String> for NotesConflictError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

/// A field of a page that can hold a conflict.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotesConflictTarget {
    /// The page title; the id is the page id.
    PageTitle,
    /// A block's text; the id is the block id.
    BlockText,
    /// A property value of the page; the id is the property id.
    PropertyValue,
    /// Whether a discussion is open or resolved; the id is the thread id.
    ThreadStatus,
    /// A comment's body; the id is the comment id.
    CommentBody,
}

impl NotesConflictTarget {
    const ALL: [Self; 5] = [
        Self::PageTitle,
        Self::BlockText,
        Self::PropertyValue,
        Self::ThreadStatus,
        Self::CommentBody,
    ];

    fn table(self) -> TableId {
        match self {
            Self::PageTitle => PAGES_TABLE,
            Self::BlockText => BLOCKS_TABLE,
            Self::PropertyValue => VALUES_TABLE,
            Self::ThreadStatus => THREADS_TABLE,
            Self::CommentBody => COMMENTS_TABLE,
        }
    }

    fn group(self) -> GroupId {
        match self {
            Self::PageTitle => page_group::TITLE,
            Self::BlockText => block_group::TEXT,
            Self::PropertyValue => value_group::VALUE,
            Self::ThreadStatus => thread_group::STATUS,
            Self::CommentBody => comment_group::BODY,
        }
    }

    /// Rows of the page this target covers, from sync row key to the id the views use.
    fn scope_sql(self) -> &'static str {
        match self {
            Self::PageTitle => "SELECT id, id FROM notes_pages WHERE id = ?",
            Self::BlockText => "SELECT id, id FROM notes_blocks WHERE page_id = ?",
            Self::PropertyValue => {
                "SELECT sync_key, property_id FROM notes_page_property_values WHERE page_id = ?"
            }
            Self::ThreadStatus => "SELECT id, id FROM notes_comment_threads WHERE page_id = ?",
            Self::CommentBody => {
                "SELECT c.id, c.id FROM notes_comments c
                 JOIN notes_comment_threads t ON t.id = c.thread_id WHERE t.page_id = ?"
            }
        }
    }

    /// The sync row key of one field, bound to the page id and the field id, found only when
    /// the field belongs to that page.
    fn key_sql(self) -> &'static str {
        match self {
            Self::PageTitle => "SELECT id FROM notes_pages WHERE id = ? AND id = ?",
            Self::BlockText => "SELECT id FROM notes_blocks WHERE page_id = ? AND id = ?",
            Self::PropertyValue => {
                "SELECT sync_key FROM notes_page_property_values
                 WHERE page_id = ? AND property_id = ?"
            }
            Self::ThreadStatus => {
                "SELECT id FROM notes_comment_threads WHERE page_id = ? AND id = ?"
            }
            Self::CommentBody => {
                "SELECT c.id FROM notes_comments c
                 JOIN notes_comment_threads t ON t.id = c.thread_id
                 WHERE t.page_id = ? AND c.id = ?"
            }
        }
    }
}

/// One concurrent version of a field.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesConflictVersion {
    /// Opaque version id for resolving.
    version: String,
    device: DeviceRef,
    /// The person behind the version's device, as the authorization chain of the row's space
    /// names them, or unknown when the chain names nobody.
    person: NotesPersonLabel,
    /// When the version was written, in Unix milliseconds.
    edited_at_ms: u64,
    /// Whether this version is the one every device shows.
    displayed: bool,
    /// Plain text of the version: the title, block or comment text, value text, or thread status.
    text: String,
    /// For block text, the version's stored text group (rich text, table cells, and caption) so
    /// the view can render formatting and mentions; absent for other fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    block_text: Option<Value>,
}

/// The versions of one field in conflict.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesFieldConflict {
    target: NotesConflictTarget,
    id: String,
    versions: Vec<NotesConflictVersion>,
    /// Whether every version can be kept, the others as new blocks after this one: block text
    /// of a block whose type holds rich text or table cells.
    keep_both: bool,
}

/// The conflicts of a page; empty when it has none.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesConflictRead {
    page_id: String,
    conflicts: Vec<NotesFieldConflict>,
}

/// How to resolve a field in conflict.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotesConflictChoice {
    /// Keep the displayed version.
    Displayed,
    /// Use another version.
    Version { version: String },
    /// Block text only: keep the displayed version in the block and add each other version as a
    /// new block of the same type right after it.
    Both,
}

/// What a block text resolution or change did, enough to undo it: the block's stored text group
/// before and after, and the blocks it added after the block.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NotesBlockTextOutcome {
    pub block_id: String,
    pub before: Value,
    pub after: Value,
    pub inserted: Vec<NotesAddedBlock>,
}

/// A block a block text resolution or change added after the block, with the stored text group
/// it was added with, so undoing it can refuse when someone edited it since.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NotesAddedBlock {
    pub block_id: String,
    pub text: Value,
}

/// A direct change of a block's text group, used to undo a block text resolution and to choose
/// again on a conflict the view reopened. It refuses with [`NotesConflictError::Changed`] when
/// the block's text is no longer `expected`, so it never overwrites a later edit.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesBlockTextChange {
    pub page_id: String,
    pub block_id: String,
    /// The stored text group the block must hold now.
    pub expected: Value,
    /// The text group to write, fitted to the block's type like a chosen version.
    pub text: Value,
    /// Text groups to add as new blocks of the block's type after it, in order.
    #[serde(default)]
    pub insert: Vec<Value>,
    /// Blocks an earlier outcome added after this block, moved to the trash. Each must still
    /// hold the text it was added with and have no child blocks, or the change refuses with
    /// [`NotesConflictError::Changed`].
    #[serde(default)]
    pub trash: Vec<NotesAddedBlock>,
}

/// A conflict resolution request. The field must belong to `page_id`, which also keys property
/// values with the property id.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesConflictResolution {
    pub page_id: String,
    pub target: NotesConflictTarget,
    pub id: String,
    pub choice: NotesConflictChoice,
}

fn text_field(value: &SyncValue, index: usize) -> Option<&str> {
    match value.fields().get(index) {
        Some(Field::Text(text)) => Some(text),
        _ => None,
    }
}

/// Plain text of rich text JSON: the `plain_text` of each run, in order, with nested arrays such
/// as table cells separated by tabs.
fn rich_text_plain_text(value: &Value) -> String {
    match value {
        Value::Array(items) if items.iter().all(Value::is_array) => items
            .iter()
            .map(rich_text_plain_text)
            .collect::<Vec<_>>()
            .join("\t"),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| item.get("plain_text").and_then(Value::as_str))
            .collect(),
        _ => String::new(),
    }
}

/// Plain text of a block's stored text group, a JSON object of rich text arrays.
pub(crate) fn block_text_plain_text(text: &str) -> String {
    let Ok(Value::Object(parts)) = serde_json::from_str::<Value>(text) else {
        return String::new();
    };
    parts
        .values()
        .map(rich_text_plain_text)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Plain text of a stored property value: strings, numbers, and booleans it holds, and the
/// names or plain text of the objects it holds, separated by commas.
pub(crate) fn property_value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Array(items) => items
            .iter()
            .map(property_value_text)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(object) => ["plain_text", "name", "start", "url", "email", "id"]
            .iter()
            .find_map(|key| object.get(*key).filter(|inner| !inner.is_null()))
            .map(property_value_text)
            .unwrap_or_default(),
        Value::Null => String::new(),
    }
}

/// Plain text of a version value for the given target.
fn version_text(target: NotesConflictTarget, value: &SyncValue) -> Result<String, String> {
    let invalid = || "notes conflict value is invalid".to_string();
    Ok(match target {
        NotesConflictTarget::PageTitle | NotesConflictTarget::ThreadStatus => {
            text_field(value, 0).ok_or_else(invalid)?.to_string()
        }
        NotesConflictTarget::BlockText => {
            block_text_plain_text(text_field(value, 0).ok_or_else(invalid)?)
        }
        NotesConflictTarget::PropertyValue => {
            let stored = text_field(value, 1).ok_or_else(invalid)?;
            serde_json::from_str::<Value>(stored)
                .map(|parsed| property_value_text(&parsed))
                .map_err(|_| invalid())?
        }
        NotesConflictTarget::CommentBody => text_field(value, 1).ok_or_else(invalid)?.to_string(),
    })
}

/// Who wrote a conflict's versions: device labels, and the person the row's space names for
/// each device.
struct VersionAuthors<'a> {
    devices: &'a DeviceNames,
    device_people: &'a HashMap<String, PersonPublicKey>,
    people: NotesPeople<'a>,
}

impl VersionAuthors<'_> {
    fn person(&self, device_id: &str) -> NotesPersonLabel {
        self.device_people
            .get(device_id)
            .map_or_else(NotesPersonLabel::unknown, |person| {
                (self.people)(&person.contact_id())
            })
    }
}

fn version_read(
    target: NotesConflictTarget,
    version: &ConflictVersion,
    authors: &VersionAuthors<'_>,
) -> Result<NotesConflictVersion, String> {
    Ok(NotesConflictVersion {
        version: version.writer.to_hex(),
        device: authors.devices.describe(&version.device_id),
        person: authors.person(&version.device_id),
        edited_at_ms: version.clock.physical_ms(),
        displayed: version.displayed,
        text: version_text(target, &version.value)?,
        block_text: version_block_text(target, &version.value),
    })
}

/// The stored text group of a block text version as JSON, or none for other fields and for a
/// value that is not a JSON object, which the view then shows as plain text.
fn version_block_text(target: NotesConflictTarget, value: &SyncValue) -> Option<Value> {
    if target != NotesConflictTarget::BlockText {
        return None;
    }
    serde_json::from_str::<Value>(text_field(value, 0)?)
        .ok()
        .filter(Value::is_object)
}

/// Whether a block's type can hold another version as a block of its own: a block with rich
/// text or table cells, other than a child page, whose identity has its own lifecycle.
fn keeps_both(block_type: &str, text: &str) -> bool {
    block_type != "child_page"
        && matches!(
            serde_json::from_str::<Value>(text),
            Ok(Value::Object(parts)) if parts.contains_key("rich_text") || parts.contains_key("cells")
        )
}

/// The stored parts of a block of a page that block text conflicts read and write.
struct LiveBlock {
    block_type: String,
    attrs: String,
    text: String,
    parent: NoteParent,
    in_trash: bool,
}

impl LiveBlock {
    fn text_value(&self) -> Result<Value, NotesConflictError> {
        serde_json::from_str(&self.text)
            .map_err(|_| NotesConflictError::Failed("notes block text is invalid".to_string()))
    }
}

/// Reads a block of the page, in the trash or not, or none when the page has no such block.
async fn page_block(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    block_id: &str,
) -> Result<Option<LiveBlock>, NotesConflictError> {
    type Row = (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        bool,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT type, attrs, text, parent_type, parent_page_id, parent_block_id, in_trash != 0
         FROM notes_blocks WHERE id = ? AND page_id = ?",
    )
    .bind(block_id)
    .bind(page_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("read notes block: {error}"))?;
    let Some((block_type, attrs, text, parent_type, parent_page_id, parent_block_id, in_trash)) =
        row
    else {
        return Ok(None);
    };
    let parent = match (parent_type.as_str(), parent_page_id, parent_block_id) {
        ("page_id", Some(page_id), _) => NoteParent::PageId { page_id },
        ("block_id", _, Some(block_id)) => NoteParent::BlockId { block_id },
        _ => return Err("notes block parent is invalid".to_string().into()),
    };
    Ok(Some(LiveBlock {
        block_type,
        attrs,
        text,
        parent,
        in_trash,
    }))
}

/// Reads a block of the page that is not in the trash; a block that is gone reads as resolved.
async fn live_block(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    block_id: &str,
) -> Result<LiveBlock, NotesConflictError> {
    page_block(tx, page_id, block_id)
        .await?
        .filter(|block| !block.in_trash)
        .ok_or_else(|| NotesConflictError::Resolved("the block is gone".to_string()))
}

/// Whether a block has child blocks that are not in the trash.
async fn has_live_children(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
) -> Result<bool, NotesConflictError> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM notes_blocks WHERE parent_block_id = ? AND in_trash = 0 LIMIT 1",
    )
    .bind(block_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("read notes block children: {error}"))?;
    Ok(found.is_some())
}

/// Reads the stored text group of a block after a write in the same transaction.
async fn stored_text(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    block_id: &str,
) -> Result<Value, NotesConflictError> {
    live_block(tx, page_id, block_id).await?.text_value()
}

/// Whether the vault syncs; a vault without a sync space holds no conflicts.
async fn syncs(tx: &mut Transaction<'_, Sqlite>) -> Result<bool, String> {
    Ok(local::space_anchor(tx)
        .await
        .map_err(|error| format!("read sync space: {error}"))?
        .is_some())
}

/// The space merge state homes a row in: the personal space or the shared space the row's page
/// belongs to. Versions are written by that space's writers, so its log names their devices.
async fn row_space(
    tx: &mut Transaction<'_, Sqlite>,
    table: TableId,
    key: &str,
) -> Result<Option<SpaceId>, String> {
    provenance::row_space(tx, table, key)
        .await
        .map_err(|error| format!("read notes conflict space: {error}"))
}

/// The person the chain of `space` names for each device, read once per space.
async fn space_people<'a>(
    tx: &mut Transaction<'_, Sqlite>,
    cache: &'a mut HashMap<SpaceId, HashMap<String, PersonPublicKey>>,
    space: SpaceId,
) -> Result<&'a HashMap<String, PersonPublicKey>, String> {
    match cache.entry(space) {
        Entry::Occupied(people) => Ok(people.into_mut()),
        Entry::Vacant(slot) => {
            let people = provenance::device_people(tx, space)
                .await
                .map_err(|error| format!("read notes conflict authors: {error}"))?;
            Ok(slot.insert(people))
        }
    }
}

async fn scope(
    tx: &mut Transaction<'_, Sqlite>,
    target: NotesConflictTarget,
    page_id: &str,
) -> Result<HashMap<String, String>, String> {
    let rows: Vec<(String, String)> = sqlx::query_as(target.scope_sql())
        .bind(page_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| format!("read notes conflict rows: {error}"))?;
    Ok(rows.into_iter().collect())
}

/// Reads the conflicts of a page, each version named by its device and the person behind it.
/// A vault that does not sync has none, so views can read them unconditionally.
///
/// Each conflicted row is read in the space merge state homes it in, so a page in a shared space
/// names the versions of that space's writers, and a conflict on another page in another space
/// never stops this read.
pub async fn conflicts_from_pool(
    pool: &SqlitePool,
    devices: &DeviceNames,
    people: NotesPeople<'_>,
    page_id: &str,
) -> Result<NotesConflictRead, NotesConflictError> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin notes conflict read: {error}"))?;
    let mut conflicts = Vec::new();
    if syncs(&mut tx).await? {
        let engine = Engine::vault();
        let mut people_by_space = HashMap::new();
        for target in NotesConflictTarget::ALL {
            let open = engine
                .conflicts(&mut tx, target.table())
                .await
                .map_err(|error| format!("read notes conflicts: {error}"))?;
            if open.is_empty() {
                continue;
            }
            let rows = scope(&mut tx, target, page_id).await?;
            for row in open {
                let Some(id) = rows.get(&row.row_key) else {
                    continue;
                };
                if !row.groups.contains(target.group()) {
                    continue;
                }
                let keep_both = target == NotesConflictTarget::BlockText
                    && match live_block(&mut tx, page_id, id).await {
                        Ok(block) => keeps_both(&block.block_type, &block.text),
                        Err(NotesConflictError::Resolved(_)) => false,
                        Err(error) => return Err(error),
                    };
                let Some(space) = row_space(&mut tx, target.table(), &row.row_key).await? else {
                    continue;
                };
                let details = engine
                    .conflict_details(&mut tx, space, target.table(), &row.row_key)
                    .await
                    .map_err(|error| format!("read notes conflicts: {error}"))?;
                let authors = VersionAuthors {
                    devices,
                    device_people: space_people(&mut tx, &mut people_by_space, space).await?,
                    people,
                };
                for detail in details
                    .iter()
                    .filter(|detail| detail.group == target.group())
                {
                    let versions = detail
                        .versions
                        .iter()
                        .map(|version| version_read(target, version, &authors))
                        .collect::<Result<Vec<_>, _>>()?;
                    conflicts.push(NotesFieldConflict {
                        target,
                        id: id.clone(),
                        versions,
                        keep_both,
                    });
                }
            }
        }
    }
    tx.rollback()
        .await
        .map_err(|error| format!("end notes conflict read: {error}"))?;
    Ok(NotesConflictRead {
        page_id: page_id.to_string(),
        conflicts,
    })
}

/// The sync row key of a field on the page: the property value's sync key, or the id itself.
/// A field that is gone or belongs to another page reads as resolved.
async fn row_key(
    tx: &mut Transaction<'_, Sqlite>,
    target: NotesConflictTarget,
    page_id: &str,
    id: &str,
) -> Result<String, NotesConflictError> {
    let found: Option<String> = sqlx::query_scalar(target.key_sql())
        .bind(page_id)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| format!("read notes conflict row key: {error}"))?;
    found.ok_or_else(|| NotesConflictError::Resolved("the field is gone".to_string()))
}

async fn open_detail(
    tx: &mut Transaction<'_, Sqlite>,
    target: NotesConflictTarget,
    key: &str,
) -> Result<ConflictDetail, NotesConflictError> {
    let space = row_space(tx, target.table(), key)
        .await?
        .ok_or_else(|| NotesConflictError::Resolved("the conflict is resolved".to_string()))?;
    let details = Engine::vault()
        .conflict_details(tx, space, target.table(), key)
        .await
        .map_err(|error| format!("read notes conflicts: {error}"))?;
    details
        .into_iter()
        .find(|detail| detail.group == target.group())
        .ok_or_else(|| NotesConflictError::Resolved("the conflict is resolved".to_string()))
}

/// The stored text group a block version writes: the version itself when its parts are the
/// ones the block's current type stores, or else its plain text as the block's rich text, so a
/// version written before the block changed type stays usable.
fn fitted_block_text(current: &str, version: &str) -> Result<String, NotesConflictError> {
    let invalid = || NotesConflictError::Failed("notes conflict value is invalid".to_string());
    let Ok(Value::Object(mut stored)) = serde_json::from_str::<Value>(current) else {
        return Err(invalid());
    };
    let Ok(Value::Object(chosen)) = serde_json::from_str::<Value>(version) else {
        return Err(invalid());
    };
    if stored.keys().collect::<BTreeSet<_>>() == chosen.keys().collect::<BTreeSet<_>>() {
        return Ok(version.to_string());
    }
    if !stored.contains_key("rich_text") {
        return Err(NotesConflictError::Unfit(
            "the version does not fit the block's type".to_string(),
        ));
    }
    let plain = block_text_plain_text(version);
    let runs = if plain.is_empty() {
        Vec::new()
    } else {
        vec![rich_text(&plain)]
    };
    stored.insert("rich_text".to_string(), Value::Array(runs));
    Ok(Value::Object(stored).to_string())
}

/// The block payload of a stored text group fitted to the block's type, with the block's attrs.
fn block_payload(block: &LiveBlock, version: &str) -> Result<Value, NotesConflictError> {
    let text = fitted_block_text(&block.text, version)?;
    Ok(compose_block_content(
        &block.block_type,
        &block.attrs,
        &text,
    )?)
}

/// Writes a stored text group to a live block through the same path as a local edit.
async fn write_block_text_tx(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
    block: &LiveBlock,
    version: &str,
) -> Result<(), NotesConflictError> {
    let payload = block_payload(block, version)?;
    let update: NoteBlockUpdate = serde_json::from_value(
        json!({ "type": block.block_type, block.block_type.as_str(): payload }),
    )
    .map_err(|error| format!("build notes block update: {error}"))?;
    update_block_tx(tx, block_id, update, true).await?;
    Ok(())
}

/// Adds each stored text group as a new block of the block's type and attrs right after it, in
/// order, and returns the new blocks with the text they hold.
async fn insert_after_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    block_id: &str,
    block: &LiveBlock,
    versions: &[String],
) -> Result<Vec<NotesAddedBlock>, NotesConflictError> {
    if versions.is_empty() {
        return Ok(Vec::new());
    }
    validate_children_count(versions.len())?;
    let mut reserved = HashSet::new();
    let mut children = Vec::with_capacity(versions.len());
    for version in versions {
        let payload = block_payload(block, version)?;
        let id = new_note_id(tx, &mut reserved).await?;
        let child: NoteBlockWrite = serde_json::from_value(
            json!({ "id": id, "type": block.block_type, block.block_type.as_str(): payload }),
        )
        .map_err(|error| format!("build notes block: {error}"))?;
        children.push(child);
    }
    let request = NoteAppendBlockChildren {
        parent: block.parent.clone(),
        after: Some(block_id.to_string()),
        children,
    };
    let ids = append_block_children_tx(tx, request, true).await?;
    let mut added = Vec::with_capacity(ids.len());
    for id in ids {
        let text = stored_text(tx, page_id, &id).await?;
        added.push(NotesAddedBlock { block_id: id, text });
    }
    Ok(added)
}

/// Records each version a block text choice sets aside as a page history snapshot in which the
/// block holds that version, named by the person behind its device, so the version stays
/// restorable from the page's history after the conflict closes on every device. A version that
/// no longer fits the block's type, and a block not reachable on its page, record nothing.
async fn set_aside_versions_tx<'v>(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    block_id: &str,
    block: &LiveBlock,
    key: &str,
    versions: impl IntoIterator<Item = &'v ConflictVersion>,
) -> Result<(), NotesConflictError> {
    let versions: Vec<&ConflictVersion> = versions.into_iter().collect();
    if versions.is_empty() {
        return Ok(());
    }
    let people = match row_space(tx, BLOCKS_TABLE, key).await? {
        Some(space) => provenance::device_people(tx, space)
            .await
            .map_err(|error| format!("read notes conflict authors: {error}"))?,
        None => HashMap::new(),
    };
    for version in versions {
        let text = text_field(&version.value, 0)
            .ok_or_else(|| "notes conflict value is invalid".to_string())?;
        let payload = match block_payload(block, text) {
            Ok(payload) => payload,
            Err(NotesConflictError::Unfit(_)) => continue,
            Err(error) => return Err(error),
        };
        let author = people
            .get(&version.device_id)
            .map(PersonPublicKey::contact_id);
        let set_aside = SetAsideBlock {
            block_id,
            block_type: &block.block_type,
            payload: &payload,
        };
        record_set_aside_block_snapshot_tx(tx, page_id, set_aside, author).await?;
    }
    Ok(())
}

/// Writes a chosen version through the same path as a local edit of that field, inside the
/// resolution's transaction. The caller ensures the page's project history baseline first.
pub(crate) async fn write_version_tx(
    tx: &mut Transaction<'_, Sqlite>,
    target: NotesConflictTarget,
    page_id: &str,
    id: &str,
    value: &SyncValue,
) -> Result<(), NotesConflictError> {
    let invalid = || "notes conflict value is invalid".to_string();
    match target {
        NotesConflictTarget::PageTitle => {
            let title = text_field(value, 0).ok_or_else(invalid)?;
            let update: NotePageUpdate = serde_json::from_value(json!({ "title": title }))
                .map_err(|error| format!("build notes page title update: {error}"))?;
            validate_page_update(&update)?;
            update_page_tx(tx, id, update).await?;
        }
        NotesConflictTarget::BlockText => {
            let version = text_field(value, 0).ok_or_else(invalid)?;
            let block = live_block(tx, page_id, id).await?;
            write_block_text_tx(tx, id, &block, version).await?;
        }
        NotesConflictTarget::PropertyValue => {
            let value_type = text_field(value, 0).ok_or_else(invalid)?;
            let stored = text_field(value, 1).ok_or_else(invalid)?;
            let stored: Value = serde_json::from_str(stored).map_err(|_| invalid())?;
            write_page_property_value(tx, page_id, id, value_type, &stored).await?;
            mark_page_dirty_tx(tx, page_id, "update_page", false).await?;
        }
        NotesConflictTarget::ThreadStatus => {
            let status = text_field(value, 0).ok_or_else(invalid)?;
            resolve_comment_thread_tx(tx, id, status == "resolved").await?;
        }
        NotesConflictTarget::CommentBody => {
            let rich_text = text_field(value, 0).ok_or_else(invalid)?;
            let attachments = text_field(value, 2).ok_or_else(invalid)?;
            let update: NoteCommentUpdate = serde_json::from_value(json!({
                "rich_text": serde_json::from_str::<Value>(rich_text).map_err(|_| invalid())?,
                "attachments": serde_json::from_str::<Value>(attachments).map_err(|_| invalid())?,
            }))
            .map_err(|error| format!("build notes comment update: {error}"))?;
            update_comment_tx(tx, id, update).await?;
        }
    }
    Ok(())
}

/// Resolves a field in conflict by keeping the displayed version, using another one, or, for
/// block text, keeping every version.
///
/// Another version is written as a local edit, so derived state (plain text, mentions, asset
/// references, history) follows the same path as typing it. The write and the sealing of the
/// group share one transaction, so the field never holds the chosen value with its conflict
/// still open. Each block text version a resolution does not keep is first recorded in the
/// page's history, so it stays restorable after the view forgets the resolution. A block text
/// resolution on a live block returns what it did, so the view can undo it; keeping the
/// displayed version of a block trashed meanwhile closes the conflict and returns nothing.
pub async fn resolve_from_pool(
    pool: &SqlitePool,
    request: NotesConflictResolution,
    now_ms: u64,
) -> Result<Option<NotesBlockTextOutcome>, NotesConflictError> {
    let page_id = request.page_id.trim();
    require_uuid(page_id, "page_id")?;
    let id = request.id.trim();
    if id.is_empty() {
        return Err("id must not be empty".to_string().into());
    }
    let target = request.target;
    if matches!(request.choice, NotesConflictChoice::Both)
        && target != NotesConflictTarget::BlockText
    {
        return Err("only block text keeps every version".to_string().into());
    }
    if !matches!(request.choice, NotesConflictChoice::Displayed) {
        ensure_page_baseline_for_mutation(pool, page_id).await?;
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin notes conflict resolution: {error}"))?;
    let key = row_key(&mut tx, target, page_id, id).await?;
    let detail = open_detail(&mut tx, target, &key).await?;
    // Keeping the displayed version needs no live block, so a conflict on a block trashed
    // meanwhile still closes; using or adding another version needs the block live.
    let before = match (target, &request.choice) {
        (NotesConflictTarget::BlockText, NotesConflictChoice::Displayed) => {
            page_block(&mut tx, page_id, id).await?
        }
        (NotesConflictTarget::BlockText, _) => Some(live_block(&mut tx, page_id, id).await?),
        _ => None,
    };
    let mut inserted = Vec::new();
    match &request.choice {
        NotesConflictChoice::Displayed => {
            if let Some(block) = before.as_ref() {
                let others = detail.versions.iter().filter(|version| !version.displayed);
                set_aside_versions_tx(&mut tx, page_id, id, block, &key, others).await?;
            }
        }
        NotesConflictChoice::Version { version } => {
            let writer = WriterId::from_hex(version);
            let chosen = detail
                .versions
                .iter()
                .find(|candidate| Some(candidate.writer) == writer)
                .ok_or_else(|| NotesConflictError::Resolved("the version is gone".to_string()))?;
            if let Some(block) = before.as_ref() {
                let others = detail
                    .versions
                    .iter()
                    .filter(|version| version.writer != chosen.writer);
                set_aside_versions_tx(&mut tx, page_id, id, block, &key, others).await?;
            }
            write_version_tx(&mut tx, target, page_id, id, &chosen.value).await?;
        }
        NotesConflictChoice::Both => {
            let Some(block) = before.as_ref() else {
                return Err("only block text keeps every version".to_string().into());
            };
            if !keeps_both(&block.block_type, &block.text) {
                return Err(NotesConflictError::Unfit(
                    "the block's type cannot hold another version".to_string(),
                ));
            }
            let others = detail
                .versions
                .iter()
                .filter(|version| !version.displayed)
                .map(|version| {
                    text_field(&version.value, 0)
                        .map(str::to_string)
                        .ok_or_else(|| "notes conflict value is invalid".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            inserted = insert_after_tx(&mut tx, page_id, id, block, &others).await?;
        }
    }
    Engine::vault()
        .force_group(&mut tx, target.table(), &key, target.group(), now_ms)
        .await
        .map_err(|error| format!("mark notes conflict resolved: {error}"))?;
    let outcome = match before.filter(|block| !block.in_trash) {
        Some(block) => Some(NotesBlockTextOutcome {
            block_id: id.to_string(),
            before: block.text_value()?,
            after: stored_text(&mut tx, page_id, id).await?,
            inserted,
        }),
        None => None,
    };
    tx.commit()
        .await
        .map_err(|error| format!("commit notes conflict resolution: {error}"))?;
    Ok(outcome)
}

/// Changes a block's text group after a block text resolution: undoing it, or choosing again on
/// the conflict the view reopened.
///
/// The change refuses with [`NotesConflictError::Changed`] when the block no longer holds
/// `expected` or a listed block changed or gained child blocks, and with
/// [`NotesConflictError::Resolved`] when the block is gone. It records the page as it stands in
/// its history, moves the listed blocks, which must be live siblings of the block on its page,
/// to the trash, writes the text as a local edit when it differs, and adds the extra versions as
/// new blocks after it, all in one transaction.
pub async fn change_block_text_from_pool(
    pool: &SqlitePool,
    request: NotesBlockTextChange,
) -> Result<NotesBlockTextOutcome, NotesConflictError> {
    let page_id = request.page_id.trim();
    require_uuid(page_id, "page_id")?;
    let block_id = request.block_id.trim();
    require_uuid(block_id, "block_id")?;
    if request.insert.len() > MAX_CHANGE_BLOCKS || request.trash.len() > MAX_CHANGE_BLOCKS {
        return Err(format!("a block text change holds at most {MAX_CHANGE_BLOCKS} blocks").into());
    }
    let version = request.text.to_string();
    let inserts: Vec<String> = request.insert.iter().map(Value::to_string).collect();
    ensure_page_baseline_for_mutation(pool, page_id).await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin notes block text change: {error}"))?;
    let block = live_block(&mut tx, page_id, block_id).await?;
    let before = block.text_value()?;
    if before != request.expected {
        return Err(NotesConflictError::Changed(
            "the block changed since this choice".to_string(),
        ));
    }
    if !inserts.is_empty() && !keeps_both(&block.block_type, &block.text) {
        return Err(NotesConflictError::Unfit(
            "this block cannot hold another version as a block of its own".to_string(),
        ));
    }
    let mut trash = Vec::with_capacity(request.trash.len());
    for added in &request.trash {
        let trashed = added.block_id.trim();
        require_uuid(trashed, "trash")?;
        match live_block(&mut tx, page_id, trashed).await {
            Ok(sibling) if sibling.parent == block.parent && trashed != block_id => {
                if sibling.text_value()? != added.text
                    || has_live_children(&mut tx, trashed).await?
                {
                    return Err(NotesConflictError::Changed(
                        "a block this choice added changed since".to_string(),
                    ));
                }
                trash.push(trashed);
            }
            Ok(_) => {
                return Err("a block to trash is not next to the block"
                    .to_string()
                    .into());
            }
            Err(NotesConflictError::Resolved(_)) => {}
            Err(error) => return Err(error),
        }
    }
    let fitted: Value = serde_json::from_str(&fitted_block_text(&block.text, &version)?)
        .map_err(|_| "notes conflict value is invalid".to_string())?;
    if fitted != before || !trash.is_empty() {
        record_page_snapshot_tx(&mut tx, page_id, SET_ASIDE_REASON).await?;
    }
    for trashed in trash {
        trash_block_tx(&mut tx, trashed, true, true).await?;
    }
    if fitted != before {
        write_block_text_tx(&mut tx, block_id, &block, &version).await?;
    }
    let inserted = insert_after_tx(&mut tx, page_id, block_id, &block, &inserts).await?;
    let after = stored_text(&mut tx, page_id, block_id).await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit notes block text change: {error}"))?;
    Ok(NotesBlockTextOutcome {
        block_id: block_id.to_string(),
        before,
        after,
        inserted,
    })
}

/// Records unsaved local text a held edit sets aside, when the person uses the latest saved text
/// or discards their text on a block removed meanwhile, as a page history snapshot in which the
/// block holds that text, so it stays restorable after the view forgets the choice. Returns the
/// snapshot id, or `None` when history is off, the page already holds that text, or the block is
/// no longer on the page.
pub async fn record_set_aside_edit_from_pool(
    pool: &SqlitePool,
    page_id: &str,
    block_id: &str,
    update: NoteBlockUpdate,
) -> Result<Option<String>, NotesConflictError> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    let block_id = block_id.trim();
    require_uuid(block_id, "block_id")?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin notes set aside edit: {error}"))?;
    let Some(block) = page_block(&mut tx, page_id, block_id).await? else {
        return Ok(None);
    };
    let (block_type, payload) = validate_block_update(&block.block_type, &update)?;
    let set_aside = SetAsideBlock {
        block_id,
        block_type: &block_type,
        payload: &payload,
    };
    let snapshot = record_set_aside_block_snapshot_tx(&mut tx, page_id, set_aside, None).await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit notes set aside edit: {error}"))?;
    Ok(snapshot)
}
