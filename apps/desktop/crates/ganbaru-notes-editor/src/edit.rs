//! The one typed form of every change, which apply, undo, and saving share.

use std::fmt;
use std::sync::Arc;

use crate::block::{Block, BlockContent, BlockId, Parent};
use crate::document::Document;
use crate::position::Selection;

/// A place between the children of a parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The page or the block that holds the block.
    pub parent: Parent,
    /// The sibling before the place, or nothing for the first child.
    pub after: Option<BlockId>,
}

/// One step of an edit. Steps apply in order, and a placement names the state at its step.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The type, the text, or the payload of a block changes.
    Update {
        /// The block.
        id: BlockId,
        /// The content before the edit.
        before: Arc<BlockContent>,
        /// The content after the edit.
        after: Arc<BlockContent>,
    },
    /// A new block, or a block that an undo brings back.
    Insert {
        /// The block. Its parent is the parent of the place.
        block: Arc<Block>,
        /// Where it goes.
        at: Placement,
    },
    /// A block that goes away. Its loaded children must go or move before it.
    Remove {
        /// The block as it was.
        block: Arc<Block>,
        /// Where it was.
        at: Placement,
    },
    /// A block that moves with everything inside it.
    Move {
        /// The block.
        id: BlockId,
        /// Where it was.
        from: Placement,
        /// Where it goes, without the block itself in the order.
        to: Placement,
    },
}

impl Change {
    fn inverse(&self) -> Self {
        match self.clone() {
            Self::Update { id, before, after } => Self::Update {
                id,
                before: after,
                after: before,
            },
            Self::Insert { block, at } => Self::Remove { block, at },
            Self::Remove { block, at } => Self::Insert { block, at },
            Self::Move { id, from, to } => Self::Move {
                id,
                from: to,
                to: from,
            },
        }
    }
}

/// What the user did. Undo groups by it, and saving names the operation with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum EditKind {
    /// Typed, deleted, or pasted text inside one block.
    Text,
    Format,
    Split,
    Merge,
    /// A new empty block.
    Append,
    Convert,
    Delete,
    Move,
    Indent,
    /// A to-do or a toggle that the user switched.
    Switch,
}

/// A complete change of a document with the selection on both sides.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// What the user did.
    pub kind: EditKind,
    /// The steps in order.
    pub changes: Vec<Change>,
    /// The selection that an undo restores.
    pub selection_before: Option<Selection>,
    /// The selection after the edit.
    pub selection_after: Option<Selection>,
}

impl Edit {
    /// The edit that restores the document exactly.
    #[must_use]
    pub fn inverse(&self) -> Self {
        Self {
            kind: self.kind,
            changes: self.changes.iter().rev().map(Change::inverse).collect(),
            selection_before: self.selection_after.clone(),
            selection_after: self.selection_before.clone(),
        }
    }

    /// Whether the edit changes only the selection.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// An edit that does not fit the document. The document did not change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// The document does not have the block.
    UnknownBlock(BlockId),
    /// The document already has the block.
    DuplicateBlock(BlockId),
    /// The block is not as the edit expects it.
    StaleBlock(BlockId),
    /// The place does not exist, or it is inside the block that moves.
    InvalidPlacement(BlockId),
    /// The block still has children.
    HasChildren(BlockId),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownBlock(id) => write!(formatter, "the document has no block {id}"),
            Self::DuplicateBlock(id) => write!(formatter, "the document already has block {id}"),
            Self::StaleBlock(id) => write!(formatter, "block {id} changed since the edit"),
            Self::InvalidPlacement(id) => write!(formatter, "block {id} cannot go to this place"),
            Self::HasChildren(id) => write!(formatter, "block {id} still has children"),
        }
    }
}

impl std::error::Error for ApplyError {}

impl Document {
    /// Applies every step of an edit, or none of them.
    ///
    /// # Errors
    ///
    /// Returns an error when a step does not fit the current document.
    pub fn apply(&mut self, edit: &Edit) -> Result<(), ApplyError> {
        let mut structure = false;
        for (index, change) in edit.changes.iter().enumerate() {
            match self.step(change) {
                Ok(changed) => structure |= changed,
                Err(error) => {
                    for done in edit.changes[..index].iter().rev() {
                        let undone = self.step(&done.inverse());
                        debug_assert!(undone.is_ok(), "the inverse of an applied step fits");
                    }
                    return Err(error);
                }
            }
        }
        if !edit.changes.is_empty() {
            self.finish_change(structure);
        }
        Ok(())
    }

    /// Applies one step and returns whether the rows can be different.
    fn step(&mut self, change: &Change) -> Result<bool, ApplyError> {
        match change {
            Change::Update { id, before, after } => self.step_update(id, before, after),
            Change::Insert { block, at } => self.step_insert(block, at).map(|()| true),
            Change::Remove { block, at } => self.step_remove(block, at).map(|()| true),
            Change::Move { id, from, to } => self.step_move(id, from, to).map(|()| true),
        }
    }
}
