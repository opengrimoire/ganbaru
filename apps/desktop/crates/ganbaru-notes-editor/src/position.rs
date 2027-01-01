//! Carets and selections over the visible rows.

use std::cmp::Ordering;
use std::ops::Range;

use crate::block::BlockId;
use crate::document::Document;

/// A caret: a byte offset in the text of a block. A block without text has only the offset zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// The block.
    pub block: BlockId,
    /// The byte offset in its text.
    pub offset: usize,
}

impl Position {
    /// A caret in a block.
    #[must_use]
    pub const fn new(block: BlockId, offset: usize) -> Self {
        Self { block, offset }
    }
}

/// A selection from where it started to where the caret is. Both can be the same position.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Selection {
    /// Where the selection started.
    pub anchor: Position,
    /// Where the caret is.
    pub head: Position,
}

impl Selection {
    /// A selection between two positions.
    #[must_use]
    pub const fn new(anchor: Position, head: Position) -> Self {
        Self { anchor, head }
    }

    /// A caret without selected content.
    #[must_use]
    pub fn caret(position: Position) -> Self {
        Self {
            anchor: position.clone(),
            head: position,
        }
    }

    /// A selection inside one block, from `range.start` to `range.end`.
    #[must_use]
    pub fn in_block(block: BlockId, range: Range<usize>) -> Self {
        Self {
            anchor: Position::new(block.clone(), range.start),
            head: Position::new(block, range.end),
        }
    }

    /// Whether nothing is selected.
    #[must_use]
    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }

    /// The block and the ordered range, when the selection is inside one block.
    #[must_use]
    pub fn single_block(&self) -> Option<(&BlockId, Range<usize>)> {
        let (anchor, head) = (self.anchor.offset, self.head.offset);
        (self.anchor.block == self.head.block)
            .then(|| (&self.anchor.block, anchor.min(head)..anchor.max(head)))
    }

    /// The two ends in the order of the page, or nothing when an end is hidden.
    #[must_use]
    pub fn ordered(&self, document: &Document) -> Option<(Position, Position)> {
        let (anchor, head) = (self.anchor.clone(), self.head.clone());
        match document.compare(&anchor, &head)? {
            Ordering::Greater => Some((head, anchor)),
            _ => Some((anchor, head)),
        }
    }

    /// The part of a block that is selected, for painting.
    #[must_use]
    pub fn range_in(&self, document: &Document, block: &BlockId) -> Option<Range<usize>> {
        let (start, end) = self.ordered(document)?;
        let row = document.row_index(block)?;
        let (first, last) = (
            document.row_index(&start.block)?,
            document.row_index(&end.block)?,
        );
        if row < first || row > last {
            return None;
        }
        let from = if row == first { start.offset } else { 0 };
        let to = if row == last {
            end.offset
        } else {
            document.text_len(block)
        };
        Some(from..to)
    }
}

impl Document {
    /// The length of the text of a block in bytes, and zero for a block without text.
    #[must_use]
    pub fn text_len(&self, id: &BlockId) -> usize {
        self.content(id).map_or(0, |content| content.text().len())
    }

    /// The order of two positions on the page, or nothing when one is hidden.
    #[must_use]
    pub fn compare(&self, left: &Position, right: &Position) -> Option<Ordering> {
        let rows = self
            .row_index(&left.block)?
            .cmp(&self.row_index(&right.block)?);
        Some(rows.then(left.offset.cmp(&right.offset)))
    }

    /// The nearest valid caret in the same block: never past the end, inside a character, or inside
    /// an inline object.
    #[must_use]
    pub fn snap(&self, position: &Position) -> Option<Position> {
        let offset = self
            .content(&position.block)?
            .text()
            .snap_offset(position.offset);
        Some(Position::new(position.block.clone(), offset))
    }

    /// The selection that covers each inline object that it touches in part.
    #[must_use]
    pub fn snap_selection(&self, selection: &Selection) -> Option<Selection> {
        if selection.is_caret() {
            return self.snap(&selection.head).map(Selection::caret);
        }
        let grow = |position: &Position, forward: bool| {
            let text = self.content(&position.block)?.text();
            let offset = text.clamp(position.offset..position.offset).start;
            let offset = text
                .atom_around(offset)
                .map_or(offset, |atom| if forward { atom.end } else { atom.start });
            Some(Position::new(position.block.clone(), offset))
        };
        let backward = self.compare(&selection.anchor, &selection.head)? == Ordering::Greater;
        Some(Selection::new(
            grow(&selection.anchor, backward)?,
            grow(&selection.head, !backward)?,
        ))
    }

    fn neighbor(&self, block: &BlockId, forward: bool) -> Option<&BlockId> {
        let index = self.row_index(block)?;
        let index = if forward {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        self.rows().get(index).map(|row| &row.id)
    }

    fn start_of(block: &BlockId) -> Position {
        Position::new(block.clone(), 0)
    }

    fn end_of(&self, block: &BlockId) -> Position {
        Position::new(block.clone(), self.text_len(block))
    }

    /// The caret at the end of a block.
    #[must_use]
    pub fn block_end(&self, block: &BlockId) -> Option<Position> {
        self.block(block).map(|_| self.end_of(block))
    }

    /// The caret at the start of the page.
    #[must_use]
    pub fn start(&self) -> Option<Position> {
        self.rows().first().map(|row| Self::start_of(&row.id))
    }

    /// The caret at the end of the page.
    #[must_use]
    pub fn end(&self) -> Option<Position> {
        self.rows().last().map(|row| self.end_of(&row.id))
    }

    /// The caret one character to the right, also into the next row. At the end of the page the
    /// position does not change.
    #[must_use]
    pub fn next_grapheme(&self, position: &Position) -> Position {
        let inside = self
            .content(&position.block)
            .and_then(|c| c.text().next_grapheme(position.offset));
        match inside {
            Some(offset) => Position::new(position.block.clone(), offset),
            None => self
                .neighbor(&position.block, true)
                .map_or_else(|| position.clone(), Self::start_of),
        }
    }

    /// The caret one character to the left, also into the row before.
    #[must_use]
    pub fn previous_grapheme(&self, position: &Position) -> Position {
        let inside = self
            .content(&position.block)
            .and_then(|c| c.text().previous_grapheme(position.offset));
        match inside {
            Some(offset) => Position::new(position.block.clone(), offset),
            None => self
                .neighbor(&position.block, false)
                .map_or_else(|| position.clone(), |block| self.end_of(block)),
        }
    }

    /// The caret at the end of the word to the right, also into the next row.
    #[must_use]
    pub fn next_word(&self, position: &Position) -> Position {
        match self.content(&position.block) {
            Some(content) if position.offset < content.text().len() => Position::new(
                position.block.clone(),
                content.text().next_word(position.offset),
            ),
            _ => self
                .neighbor(&position.block, true)
                .map_or_else(|| position.clone(), Self::start_of),
        }
    }

    /// The caret at the start of the word to the left, also into the row before.
    #[must_use]
    pub fn previous_word(&self, position: &Position) -> Position {
        match self.content(&position.block) {
            Some(content) if position.offset > 0 => Position::new(
                position.block.clone(),
                content.text().previous_word(position.offset),
            ),
            _ => self
                .neighbor(&position.block, false)
                .map_or_else(|| position.clone(), |block| self.end_of(block)),
        }
    }
}
