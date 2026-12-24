//! Checklist items of a note. Each item is its own replicated row, so an editor saves by sending
//! the items it last read with the items it shows now, and the save merges that change into
//! whatever other windows and devices wrote in between instead of overwriting it.

use std::collections::{HashMap, HashSet};

use ganbaru_sync::domains::quick_notes::{MAX_ITEM_CHARS, MAX_ITEMS};
use ganbaru_sync_contracts::order_placement;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool, Transaction};

use crate::order::OrderedRow;
use crate::{new_note_id, validate_id};

/// Unchecked items a card preview carries.
const PREVIEW_ITEMS: usize = 8;
/// Characters of one item a card preview carries.
const PREVIEW_ITEM_CHARS: usize = 200;

/// One checklist item, in list order.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteChecklistItem {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) checked: bool,
}

/// A checklist save: the items the editor last read and the items it shows now.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteChecklistSave {
    pub(crate) note_id: String,
    pub(crate) base: Vec<QuickNoteChecklistItem>,
    pub(crate) items: Vec<QuickNoteChecklistItem>,
}

/// The items of one note as a read returns them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Checklist {
    /// Every item in list order, or for a card preview the first unchecked items.
    pub items: Vec<QuickNoteChecklistItem>,
    /// Items the note holds.
    pub size: usize,
    /// Checked items the note holds.
    pub checked: usize,
}

#[derive(Clone, Debug, FromRow)]
struct ItemRow {
    id: String,
    note_id: String,
    text: String,
    checked: i64,
    order_key: String,
}

impl ItemRow {
    fn item(&self) -> QuickNoteChecklistItem {
        QuickNoteChecklistItem {
            id: self.id.clone(),
            text: self.text.clone(),
            checked: self.checked != 0,
        }
    }
}

/// Item text on one line, with line breaks and tabs turned into spaces.
fn normalized_text(text: &str) -> Result<String, String> {
    if text.contains('\0') {
        return Err("quick note checklist items cannot contain NUL characters".to_string());
    }
    let text = text
        .chars()
        .map(|character| match character {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect::<String>();
    if text.chars().count() > MAX_ITEM_CHARS {
        return Err(format!(
            "quick note checklist items cannot exceed {MAX_ITEM_CHARS} characters"
        ));
    }
    Ok(text)
}

/// Validates one side of a save and returns its items with normalized text.
fn validated(items: &[QuickNoteChecklistItem]) -> Result<Vec<QuickNoteChecklistItem>, String> {
    let mut seen = HashSet::new();
    items
        .iter()
        .map(|item| {
            validate_id(&item.id)?;
            if !seen.insert(item.id.as_str()) {
                return Err("quick note checklist item ids must be unique".to_string());
            }
            Ok(QuickNoteChecklistItem {
                id: item.id.clone(),
                text: normalized_text(&item.text)?,
                checked: item.checked,
            })
        })
        .collect()
}

/// Merges the change from `base` to `local` into `remote`.
///
/// A field takes the local value when the local side changed it and the remote value otherwise.
/// An item deleted on either side stays deleted. Items the local side added or moved are placed
/// after their local predecessor; every other item keeps its remote place. The frontend runs the
/// same merge to rebase the edits made while a save was in flight.
pub(crate) fn merge(
    base: &[QuickNoteChecklistItem],
    local: &[QuickNoteChecklistItem],
    remote: &[QuickNoteChecklistItem],
) -> Vec<QuickNoteChecklistItem> {
    let base_by_id = base
        .iter()
        .enumerate()
        .map(|(index, item)| (item.id.as_str(), (index, item)))
        .collect::<HashMap<_, _>>();
    let local_by_id = local
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect::<HashMap<_, _>>();
    let mut merged = remote
        .iter()
        .filter_map(|item| {
            let in_base = base_by_id.get(item.id.as_str()).map(|(_, base)| *base);
            match (local_by_id.get(item.id.as_str()), in_base) {
                (None, Some(_)) => None,
                (None, None) => Some(item.clone()),
                (Some(local), None) => Some((*local).clone()),
                (Some(local), Some(base)) => Some(QuickNoteChecklistItem {
                    id: item.id.clone(),
                    text: if local.text != base.text {
                        local.text.clone()
                    } else {
                        item.text.clone()
                    },
                    checked: if local.checked != base.checked {
                        local.checked
                    } else {
                        item.checked
                    },
                }),
            }
        })
        .collect::<Vec<_>>();

    let placed = locally_placed(&base_by_id, local);
    let mut held = HashMap::new();
    merged.retain(|item| {
        if placed.contains(item.id.as_str()) {
            held.insert(item.id.clone(), item.clone());
            return false;
        }
        true
    });
    for (index, item) in local.iter().enumerate() {
        if !placed.contains(item.id.as_str()) {
            continue;
        }
        let value = match held.remove(&item.id) {
            Some(value) => value,
            None if !base_by_id.contains_key(item.id.as_str()) => item.clone(),
            None => continue,
        };
        let after = local[..index]
            .iter()
            .rev()
            .find_map(|previous| merged.iter().position(|kept| kept.id == previous.id));
        merged.insert(after.map_or(0, |position| position + 1), value);
    }
    merged
}

/// Ids the local side added, and ids it moved: those outside the longest run of local items that
/// keeps its base order.
fn locally_placed<'a>(
    base_by_id: &HashMap<&str, (usize, &QuickNoteChecklistItem)>,
    local: &'a [QuickNoteChecklistItem],
) -> HashSet<&'a str> {
    let known = local
        .iter()
        .filter_map(|item| {
            base_by_id
                .get(item.id.as_str())
                .map(|(index, _)| (item.id.as_str(), *index))
        })
        .collect::<Vec<_>>();
    let ranks = known.iter().map(|(_, rank)| *rank).collect::<Vec<_>>();
    let kept = longest_increasing(&ranks);
    let mut placed = local
        .iter()
        .filter(|item| !base_by_id.contains_key(item.id.as_str()))
        .map(|item| item.id.as_str())
        .collect::<HashSet<_>>();
    for ((id, _), keep) in known.iter().zip(kept) {
        if !keep {
            placed.insert(id);
        }
    }
    placed
}

/// Marks one longest strictly increasing subsequence of `sequence`, preferring earlier entries.
fn longest_increasing(sequence: &[usize]) -> Vec<bool> {
    let mut tails: Vec<usize> = Vec::new();
    let mut previous = vec![None; sequence.len()];
    for (index, value) in sequence.iter().enumerate() {
        let slot = tails.partition_point(|tail| sequence[*tail] < *value);
        if slot > 0 {
            previous[index] = Some(tails[slot - 1]);
        }
        if slot == tails.len() {
            tails.push(index);
        } else {
            tails[slot] = index;
        }
    }
    let mut kept = vec![false; sequence.len()];
    let mut cursor = tails.last().copied();
    while let Some(index) = cursor {
        kept[index] = true;
        cursor = previous[index];
    }
    kept
}

async fn item_rows(
    tx: &mut Transaction<'_, Sqlite>,
    note_id: &str,
) -> Result<Vec<ItemRow>, String> {
    sqlx::query_as::<_, ItemRow>(
        "SELECT id, note_id, text, checked, order_key FROM quick_note_checklist_items
         WHERE note_id = ? ORDER BY order_key, id",
    )
    .bind(note_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("load quick note checklist: {error}"))
}

/// Writes `merged` over the stored items of a note and returns whether anything changed.
async fn write_merged(
    tx: &mut Transaction<'_, Sqlite>,
    note_id: &str,
    current: &[ItemRow],
    merged: &[QuickNoteChecklistItem],
) -> Result<bool, String> {
    let merged_ids = merged
        .iter()
        .map(|item| item.id.as_str())
        .collect::<HashSet<_>>();
    let by_id = current
        .iter()
        .map(|row| (row.id.as_str(), row))
        .collect::<HashMap<_, _>>();
    let mut changed = false;

    for row in current
        .iter()
        .filter(|row| !merged_ids.contains(row.id.as_str()))
    {
        sqlx::query("DELETE FROM quick_note_checklist_items WHERE id = ?")
            .bind(&row.id)
            .execute(&mut **tx)
            .await
            .map_err(|error| format!("delete quick note checklist item: {error}"))?;
        changed = true;
    }

    let mut group = current
        .iter()
        .filter(|row| merged_ids.contains(row.id.as_str()))
        .map(|row| OrderedRow {
            id: row.id.clone(),
            order_key: row.order_key.clone(),
        })
        .collect::<Vec<_>>();
    let existing = merged
        .iter()
        .filter(|item| by_id.contains_key(item.id.as_str()))
        .map(|item| item.id.as_str())
        .collect::<Vec<_>>();
    let moved = order_placement::reorder(&group, &existing).map_err(|error| error.to_string())?;
    let mut keys = group
        .iter()
        .map(|row| (row.id.clone(), row.order_key.clone()))
        .collect::<HashMap<_, _>>();
    for (id, key) in moved {
        keys.insert(id, key.into_string());
    }
    group = existing
        .iter()
        .map(|id| OrderedRow {
            id: (*id).to_string(),
            order_key: keys[*id].clone(),
        })
        .collect();

    let mut inserted = HashSet::new();
    for (index, item) in merged.iter().enumerate() {
        if by_id.contains_key(item.id.as_str()) {
            continue;
        }
        let at = merged[..index]
            .iter()
            .rev()
            .find_map(|previous| group.iter().position(|row| row.id == previous.id))
            .map_or(0, |position| position + 1);
        let updates =
            order_placement::placement(&group, at, &item.id).map_err(|error| error.to_string())?;
        let (key, others) =
            order_placement::take_key(updates, &item.id).map_err(|error| error.to_string())?;
        for (id, other) in others {
            if let Some(row) = group.iter_mut().find(|row| row.id == id) {
                row.order_key = other.as_str().to_string();
            }
            keys.insert(id, other.into_string());
        }
        group.insert(
            at,
            OrderedRow {
                id: item.id.clone(),
                order_key: key.as_str().to_string(),
            },
        );
        keys.insert(item.id.clone(), key.into_string());
        inserted.insert(item.id.as_str());
    }

    for item in merged {
        let key = &keys[&item.id];
        if inserted.contains(item.id.as_str()) {
            sqlx::query(
                "INSERT INTO quick_note_checklist_items (id, note_id, text, checked, order_key)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(&item.id)
            .bind(note_id)
            .bind(&item.text)
            .bind(i64::from(item.checked))
            .bind(key)
            .execute(&mut **tx)
            .await
            .map_err(|error| format!("insert quick note checklist item: {error}"))?;
            changed = true;
            continue;
        }
        let row = by_id[item.id.as_str()];
        if row.text == item.text && (row.checked != 0) == item.checked && &row.order_key == key {
            continue;
        }
        sqlx::query(
            "UPDATE quick_note_checklist_items SET text = ?, checked = ?, order_key = ?
             WHERE id = ?",
        )
        .bind(&item.text)
        .bind(i64::from(item.checked))
        .bind(key)
        .bind(&item.id)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("update quick note checklist item: {error}"))?;
        changed = true;
    }
    Ok(changed)
}

/// Merges an editor's checklist change into the stored items of a live note and returns the
/// items as stored. A change to the items moves the note's edit time but not its revision, so
/// concurrent title and body saves of the same editor are never refused because of it.
pub async fn save_from_pool(
    pool: &SqlitePool,
    request: QuickNoteChecklistSave,
) -> Result<Vec<QuickNoteChecklistItem>, String> {
    validate_id(&request.note_id)?;
    let base = validated(&request.base)?;
    let local = validated(&request.items)?;
    if local.len() > MAX_ITEMS {
        return Err(format!(
            "a quick note checklist cannot hold more than {MAX_ITEMS} items"
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin quick note checklist save: {error}"))?;
    let live = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM quick_notes WHERE id = ? AND trashed_at IS NULL",
    )
    .bind(&request.note_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| format!("read quick note for checklist save: {error}"))?;
    if live == 0 {
        return Err("quick note not found".to_string());
    }
    let current = item_rows(&mut tx, &request.note_id).await?;
    let remote = current.iter().map(ItemRow::item).collect::<Vec<_>>();
    let merged = merge(&base, &local, &remote);
    if write_merged(&mut tx, &request.note_id, &current, &merged).await? {
        sqlx::query(
            "UPDATE quick_notes SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?",
        )
        .bind(&request.note_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("touch quick note after checklist save: {error}"))?;
    }
    let stored = item_rows(&mut tx, &request.note_id)
        .await?
        .iter()
        .map(ItemRow::item)
        .collect();
    tx.commit()
        .await
        .map_err(|error| format!("commit quick note checklist save: {error}"))?;
    Ok(stored)
}

/// Checklists of several notes. A preview keeps the first unchecked items with their text cut
/// short, and the counts always cover every item.
pub(crate) async fn load_checklists(
    pool: &SqlitePool,
    note_ids: &[String],
    preview: bool,
) -> Result<HashMap<String, Checklist>, String> {
    if note_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut query = QueryBuilder::<Sqlite>::new(
        "SELECT id, note_id, text, checked, order_key
         FROM quick_note_checklist_items WHERE note_id IN (",
    );
    {
        let mut separated = query.separated(", ");
        for id in note_ids {
            separated.push_bind(id);
        }
    }
    query.push(") ORDER BY note_id, order_key, id");
    let rows = query
        .build_query_as::<ItemRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| format!("load quick note checklists: {error}"))?;
    let mut by_note: HashMap<String, Checklist> = HashMap::new();
    for row in rows {
        let checklist = by_note.entry(row.note_id.clone()).or_default();
        checklist.size += 1;
        let checked = row.checked != 0;
        if checked {
            checklist.checked += 1;
        }
        if !preview {
            checklist.items.push(row.item());
        } else if !checked && checklist.items.len() < PREVIEW_ITEMS {
            let mut item = row.item();
            item.text = item.text.chars().take(PREVIEW_ITEM_CHARS).collect();
            checklist.items.push(item);
        }
    }
    Ok(by_note)
}

/// Copies the items of one note to another under new ids, in the same order.
pub(crate) async fn copy_items(
    tx: &mut Transaction<'_, Sqlite>,
    from: &str,
    to: &str,
) -> Result<(), String> {
    for row in item_rows(tx, from).await? {
        sqlx::query(
            "INSERT INTO quick_note_checklist_items (id, note_id, text, checked, order_key)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(new_note_id()?)
        .bind(to)
        .bind(&row.text)
        .bind(row.checked)
        .bind(&row.order_key)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("copy quick note checklist item: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, text: &str, checked: bool) -> QuickNoteChecklistItem {
        QuickNoteChecklistItem {
            id: id.to_string(),
            text: text.to_string(),
            checked,
        }
    }

    fn ids(items: &[QuickNoteChecklistItem]) -> Vec<&str> {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn unchanged_local_items_take_remote_edits() {
        let base = [item("a", "milk", false), item("b", "eggs", false)];
        let remote = [item("a", "oat milk", true), item("b", "eggs", false)];
        assert_eq!(merge(&base, &base, &remote), remote);
    }

    #[test]
    fn a_local_check_and_a_remote_text_edit_of_one_item_both_survive() {
        let base = [item("a", "milk", false)];
        let local = [item("a", "milk", true)];
        let remote = [item("a", "oat milk", false)];
        assert_eq!(merge(&base, &local, &remote), [item("a", "oat milk", true)]);
    }

    #[test]
    fn local_text_wins_over_a_remote_edit_of_the_same_text() {
        let base = [item("a", "milk", false)];
        let local = [item("a", "whole milk", false)];
        let remote = [item("a", "oat milk", false)];
        assert_eq!(
            merge(&base, &local, &remote),
            [item("a", "whole milk", false)]
        );
    }

    #[test]
    fn deletions_on_either_side_stay_deleted() {
        let base = [item("a", "a", false), item("b", "b", false)];
        let local = [item("b", "b edited", false)];
        let remote = [item("a", "a edited", false)];
        assert_eq!(merge(&base, &local, &remote), []);
    }

    #[test]
    fn local_additions_follow_their_local_predecessor() {
        let base = [item("a", "a", false), item("b", "b", false)];
        let local = [
            item("new", "first", false),
            item("a", "a", false),
            item("after", "x", false),
            item("b", "b", false),
        ];
        let remote = [
            item("a", "a", false),
            item("remote", "r", false),
            item("b", "b", false),
        ];
        assert_eq!(
            ids(&merge(&base, &local, &remote)),
            ["new", "a", "after", "remote", "b"]
        );
    }

    #[test]
    fn a_local_move_lands_after_its_new_predecessor_and_keeps_remote_order_elsewhere() {
        let base = [
            item("a", "a", false),
            item("b", "b", false),
            item("c", "c", false),
        ];
        let local = [
            item("b", "b", false),
            item("c", "c", false),
            item("a", "a", false),
        ];
        let remote = [
            item("a", "a", false),
            item("b", "b", false),
            item("r", "r", false),
            item("c", "c", false),
        ];
        assert_eq!(ids(&merge(&base, &local, &remote)), ["b", "r", "c", "a"]);
    }

    #[test]
    fn a_locally_moved_item_deleted_remotely_stays_deleted() {
        let base = [item("a", "a", false), item("b", "b", false)];
        let local = [item("b", "b", false), item("a", "a", false)];
        let remote = [item("b", "b", false)];
        assert_eq!(ids(&merge(&base, &local, &remote)), ["b"]);
    }

    #[test]
    fn item_text_is_kept_on_one_line() {
        assert_eq!(normalized_text("a\nb\tc").unwrap(), "a b c");
        assert!(normalized_text(&"x".repeat(MAX_ITEM_CHARS + 1)).is_err());
        assert!(normalized_text("a\0").is_err());
    }

    #[test]
    fn duplicate_ids_are_refused() {
        assert!(validated(&[item("a", "", false), item("a", "", true)]).is_err());
    }
}
