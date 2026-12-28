//! Deterministic three-way merge of a block's stored text.
//!
//! The merge is a pure function of the base and the two sides. It returns the same bytes on every
//! device, whichever side is called left, or it abstains and the caller falls back to the conflict
//! the user resolves. The output holds only tokens of the two sides.

use std::collections::HashSet;

use serde_json::Value;

use crate::block_storage::{BLOCK_TEXT_KEYS, MAX_BLOCK_TEXT_BYTES};
use crate::blocking::run_blocking;
use crate::validation::validate_rich_text_item;

#[cfg(test)]
mod bounded_tests;
mod canonical;
mod diff;
mod parse;
mod segments;
#[cfg(test)]
mod tests;
mod tokens;

use canonical::canonical_json;
use diff::Sequence;
pub use diff::{MAX_EDIT_DISTANCE, MAX_MIDDLE_TOKENS};
use parse::parse_json;
use tokens::TokenTable;

/// The result of merging two edits of one base text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeOutcome {
    /// The merged `text` object, in canonical encoding.
    Merged(String),
    /// The two edits need a decision by the user.
    Abstained(AbstainReason),
}

/// Why a merge abstained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbstainReason {
    /// An input or the result is above [`MAX_BLOCK_TEXT_BYTES`].
    TooLarge,
    /// An input is not a text object, or holds a value with no canonical encoding.
    Malformed,
    /// An input or the result fails rich text validation.
    InvalidRichText,
    /// Both sides changed the text and the keys are not the same in all three versions.
    KeysDiffer,
    /// Both sides changed the text and the cells are not the same in all three versions.
    CellsDiffer,
    /// A changed range is above [`MAX_MIDDLE_TOKENS`].
    TooManyTokens,
    /// A side is further than [`MAX_EDIT_DISTANCE`] from the base.
    TooManyEdits,
    /// The two sides changed the same or touching tokens differently, or their edits together form
    /// a token of neither side.
    Overlap,
}

/// Merges two encoded `text` objects that changed from one encoded base.
///
/// When at most one side changed, or both made the same change, that side is the result whatever
/// its keys. Otherwise `rich_text` and `caption` merge independently, and any difference in `cells`
/// or in the set of keys abstains. Every result is in canonical encoding, so a side that is
/// returned whole keeps its content but not necessarily its bytes.
#[must_use]
pub fn merge_block_text(base: &str, left: &str, right: &str) -> MergeOutcome {
    match try_merge(base, left, right) {
        Ok(text) => MergeOutcome::Merged(text),
        Err(reason) => MergeOutcome::Abstained(reason),
    }
}

fn try_merge(base: &str, left: &str, right: &str) -> Result<String, AbstainReason> {
    let mut table = TokenTable::default();
    let base = BlockText::parse(base, &mut table)?;
    let left = BlockText::parse(left, &mut table)?;
    let right = BlockText::parse(right, &mut table)?;
    let merged = if left == right || right == base {
        left
    } else if left == base {
        right
    } else {
        merge_both_changed(&base, &left, &right, &mut table)?
    };
    let encoded = merged.encode(&table)?;
    // The result passes the same checks as an input before anyone stores it.
    if BlockText::parse(&encoded, &mut table)? != merged {
        return Err(AbstainReason::Overlap);
    }
    Ok(encoded)
}

fn merge_both_changed(
    base: &BlockText,
    left: &BlockText,
    right: &BlockText,
    table: &mut TokenTable,
) -> Result<BlockText, AbstainReason> {
    if base.keys() != left.keys() || base.keys() != right.keys() {
        return Err(AbstainReason::KeysDiffer);
    }
    if base.cells != left.cells || base.cells != right.cells {
        return Err(AbstainReason::CellsDiffer);
    }
    Ok(BlockText {
        rich_text: merge_key(&base.rich_text, &left.rich_text, &right.rich_text, table)?,
        caption: merge_key(&base.caption, &left.caption, &right.caption, table)?,
        cells: base.cells.clone(),
    })
}

fn merge_key(
    base: &Option<Sequence>,
    left: &Option<Sequence>,
    right: &Option<Sequence>,
    table: &mut TokenTable,
) -> Result<Option<Sequence>, AbstainReason> {
    match (base, left, right) {
        (Some(base), Some(left), Some(right)) => {
            let ids = diff::merge_ids(base, left, right)?;
            read_merged(ids, [base, left, right], table).map(Some)
        }
        (None, None, None) => Ok(None),
        _ => Err(AbstainReason::KeysDiffer),
    }
}

/// Reads merged tokens back from their encoding. Other tokens, or a unit of none of the `sources`,
/// mean the two edits joined into a word that nobody wrote.
fn read_merged(
    ids: Vec<u32>,
    sources: [&Sequence; 3],
    table: &mut TokenTable,
) -> Result<Sequence, AbstainReason> {
    let merged = parse_runs(&parse_json(&table.render(&ids)?)?, table)?;
    let known: HashSet<&[u32]> = sources.into_iter().flat_map(Sequence::units).collect();
    if merged.ids == ids && merged.units().all(|unit| known.contains(unit)) {
        Ok(merged)
    } else {
        Err(AbstainReason::Overlap)
    }
}

/// A validated `text` object as token ids of one [`TokenTable`]. Two values are equal exactly when
/// their content is.
#[derive(PartialEq, Eq)]
struct BlockText {
    rich_text: Option<Sequence>,
    caption: Option<Sequence>,
    cells: Option<Vec<Sequence>>,
}

impl BlockText {
    fn parse(encoded: &str, table: &mut TokenTable) -> Result<Self, AbstainReason> {
        if encoded.len() > MAX_BLOCK_TEXT_BYTES {
            return Err(AbstainReason::TooLarge);
        }
        let Value::Object(object) = parse_json(encoded)? else {
            return Err(AbstainReason::Malformed);
        };
        if object
            .keys()
            .any(|key| !BLOCK_TEXT_KEYS.contains(&key.as_str()))
        {
            return Err(AbstainReason::Malformed);
        }
        let mut runs = |key: &str| {
            object
                .get(key)
                .map(|value| parse_runs(value, table))
                .transpose()
        };
        let rich_text = runs("rich_text")?;
        let caption = runs("caption")?;
        let cells = object
            .get("cells")
            .map(|cells| {
                cells
                    .as_array()
                    .ok_or(AbstainReason::Malformed)?
                    .iter()
                    .map(|cell| parse_runs(cell, table))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        Ok(Self {
            rich_text,
            caption,
            cells,
        })
    }

    /// Which of the three keys are present.
    fn keys(&self) -> [bool; 3] {
        [
            self.rich_text.is_some(),
            self.caption.is_some(),
            self.cells.is_some(),
        ]
    }

    /// The canonical encoding, with keys in sorted order.
    fn encode(&self, table: &TokenTable) -> Result<String, AbstainReason> {
        let mut entries = Vec::new();
        if let Some(runs) = &self.caption {
            entries.push(format!("\"caption\":{}", table.render(&runs.ids)?));
        }
        if let Some(cells) = &self.cells {
            let cells = cells
                .iter()
                .map(|cell| table.render(&cell.ids))
                .collect::<Result<Vec<_>, _>>()?;
            entries.push(format!("\"cells\":[{}]", cells.join(",")));
        }
        if let Some(runs) = &self.rich_text {
            entries.push(format!("\"rich_text\":{}", table.render(&runs.ids)?));
        }
        Ok(format!("{{{}}}", entries.join(",")))
    }
}

fn parse_runs(value: &Value, table: &mut TokenTable) -> Result<Sequence, AbstainReason> {
    let items = value.as_array().ok_or(AbstainReason::Malformed)?;
    for item in items {
        validate_rich_text_item(item).map_err(|_| AbstainReason::InvalidRichText)?;
        // Empty runs disappear from the tokens, so their encoding is checked here as well.
        canonical_json(item)?;
    }
    table.tokenize(items)
}

/// Merges two edits of one encoded block text group on a blocking worker, or returns none when
/// they need the user's choice.
pub async fn merge_bounded_block_text(
    base: String,
    left: String,
    right: String,
) -> Result<Option<String>, String> {
    let bounded = |text: &String| text.len() <= MAX_BLOCK_TEXT_BYTES;
    if ![&base, &left, &right].into_iter().all(bounded) {
        return Ok(None);
    }
    run_blocking(move || {
        Ok(match merge_block_text(&base, &left, &right) {
            MergeOutcome::Merged(merged) => Some(merged),
            MergeOutcome::Abstained(_) => None,
        })
    })
    .await
}
