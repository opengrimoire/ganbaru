//! The block tree of one page and its visible rows.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::block::{Block, BlockContent, BlockId, BlockKind, Parent};
use crate::edit::{ApplyError, Placement};

/// A visible block with what its place in the page gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The block.
    pub id: BlockId,
    /// How far the row is indented: the depth in the tree and the indentation of each block on
    /// the way.
    pub depth: u32,
    /// The depth in the tree only.
    pub level: u32,
    /// The number of a numbered list item.
    pub ordinal: Option<u32>,
}

/// Blocks that do not make a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// Two blocks have this id.
    DuplicateBlock(BlockId),
    /// The document does not have this block.
    UnknownBlock(BlockId),
    /// The block is not a child of the block that was loaded.
    WrongParent(BlockId),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateBlock(id) => write!(formatter, "the page has block {id} twice"),
            Self::UnknownBlock(id) => write!(formatter, "the page has no block {id}"),
            Self::WrongParent(id) => write!(formatter, "block {id} belongs to another parent"),
        }
    }
}

impl std::error::Error for DocumentError {}

/// The blocks of one page.
///
/// A change of the text of a block costs the same on every page. A change of the structure builds
/// the visible rows again, which is one pass over the blocks.
#[derive(Clone, Debug)]
pub struct Document {
    page_id: Arc<str>,
    blocks: HashMap<BlockId, Arc<Block>>,
    top: Vec<BlockId>,
    children: HashMap<BlockId, Vec<BlockId>>,
    rows: Vec<Row>,
    row_by_id: HashMap<BlockId, usize>,
    generation: u64,
}

impl Document {
    /// Makes the document of a page. Siblings must be in their stored order; parents and children
    /// can come in any order.
    ///
    /// # Errors
    ///
    /// Returns an error when two blocks have the same id.
    pub fn new(
        page_id: impl Into<Arc<str>>,
        blocks: impl IntoIterator<Item = Block>,
    ) -> Result<Self, DocumentError> {
        let mut document = Self {
            page_id: page_id.into(),
            blocks: HashMap::new(),
            top: Vec::new(),
            children: HashMap::new(),
            rows: Vec::new(),
            row_by_id: HashMap::new(),
            generation: 0,
        };
        for block in blocks {
            document.add_loaded(block)?;
        }
        document.rebuild_rows();
        Ok(document)
    }

    fn add_loaded(&mut self, block: Block) -> Result<(), DocumentError> {
        if self.blocks.contains_key(&block.id) {
            return Err(DocumentError::DuplicateBlock(block.id));
        }
        self.siblings_mut(&block.parent).push(block.id.clone());
        self.blocks.insert(block.id.clone(), Arc::new(block));
        Ok(())
    }

    /// Adds the children of a block that was loaded without them.
    ///
    /// # Errors
    ///
    /// Returns an error when the block is unknown, already has children, or a child does not fit.
    /// The document does not change then.
    pub fn load_children(
        &mut self,
        parent: &BlockId,
        blocks: Vec<Block>,
    ) -> Result<(), DocumentError> {
        if !self.blocks.contains_key(parent) {
            return Err(DocumentError::UnknownBlock(parent.clone()));
        }
        if let Some(child) = self.children(parent).first() {
            return Err(DocumentError::DuplicateBlock(child.clone()));
        }
        let mut seen = std::collections::HashSet::new();
        for block in &blocks {
            if block.parent.block() != Some(parent) {
                return Err(DocumentError::WrongParent(block.id.clone()));
            }
            if self.blocks.contains_key(&block.id) || !seen.insert(&block.id) {
                return Err(DocumentError::DuplicateBlock(block.id.clone()));
            }
        }
        for block in blocks {
            self.add_loaded(block)?;
        }
        self.sync_has_children(&Parent::Block(parent.clone()));
        self.finish_change(true);
        Ok(())
    }

    /// The page of the document.
    #[must_use]
    pub fn page_id(&self) -> &str {
        &self.page_id
    }

    /// A number that grows with each change, so that a cache knows when it is old.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// How many blocks the document holds, also the hidden ones.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether the page has no blocks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// A block by its id.
    #[must_use]
    pub fn block(&self, id: &BlockId) -> Option<&Arc<Block>> {
        self.blocks.get(id)
    }

    /// The type, text, and payload of a block.
    #[must_use]
    pub fn content(&self, id: &BlockId) -> Option<&Arc<BlockContent>> {
        self.blocks.get(id).map(|block| &block.content)
    }

    /// The visible rows from top to bottom. A closed toggle hides its children.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The index of the row of a block, or nothing when the block is hidden.
    #[must_use]
    pub fn row_index(&self, id: &BlockId) -> Option<usize> {
        self.row_by_id.get(id).copied()
    }

    /// The row of a visible block.
    #[must_use]
    pub fn row(&self, id: &BlockId) -> Option<&Row> {
        self.rows.get(self.row_index(id)?)
    }

    /// The children of a block in order, also when they are hidden.
    #[must_use]
    pub fn children(&self, id: &BlockId) -> &[BlockId] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    /// The children of the page or of a block in order.
    #[must_use]
    pub fn siblings(&self, parent: &Parent) -> &[BlockId] {
        match parent {
            Parent::Page => &self.top,
            Parent::Block(id) => self.children(id),
        }
    }

    /// Whether the document knows the children of a block. A block can be loaded without them.
    #[must_use]
    pub fn has_loaded_children(&self, id: &BlockId) -> bool {
        self.block(id)
            .is_some_and(|block| !block.has_children || !self.children(id).is_empty())
    }

    /// The place of a block between its siblings.
    #[must_use]
    pub fn placement(&self, id: &BlockId) -> Option<Placement> {
        let parent = self.block(id)?.parent.clone();
        let siblings = self.siblings(&parent);
        let index = siblings.iter().position(|sibling| sibling == id)?;
        let after = index.checked_sub(1).map(|before| siblings[before].clone());
        Some(Placement { parent, after })
    }

    /// Whether `id` is `ancestor` or is somewhere inside it.
    #[must_use]
    pub fn is_inside(&self, id: &BlockId, ancestor: &BlockId) -> bool {
        // The count ends the walk when stored parents make a circle.
        let mut current = Some(id);
        for _ in 0..=self.blocks.len() {
            match current {
                Some(id) if id == ancestor => return true,
                Some(id) => current = self.block(id).and_then(|block| block.parent.block()),
                None => return false,
            }
        }
        false
    }

    /// The rows of the children of one block, for a layout that shows them in its own place, such
    /// as a column.
    #[must_use]
    pub fn rows_inside(&self, id: &BlockId) -> Vec<Row> {
        self.collect_rows(&Parent::Block(id.clone()))
    }

    /// Records the revisions of a saved block. This is not a change of the document.
    pub fn set_revisions(&mut self, id: &BlockId, edit: &str, content: &str) {
        if let Some(block) = self.blocks.get_mut(id) {
            let block = Arc::make_mut(block);
            block.edit_revision = Some(edit.into());
            block.content_revision = Some(content.into());
        }
    }

    fn siblings_mut(&mut self, parent: &Parent) -> &mut Vec<BlockId> {
        match parent {
            Parent::Page => &mut self.top,
            Parent::Block(id) => self.children.entry(id.clone()).or_default(),
        }
    }

    pub(crate) fn finish_change(&mut self, structure: bool) {
        self.generation += 1;
        if structure {
            self.rebuild_rows();
        }
    }

    fn rebuild_rows(&mut self) {
        self.rows = self.collect_rows(&Parent::Page);
        self.row_by_id = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.id.clone(), index))
            .collect();
    }

    /// Whether the block has a row of its own among its siblings.
    pub(crate) fn has_row(&self, block: &Block) -> bool {
        if block.in_trash {
            return false;
        }
        match block.content.kind() {
            BlockKind::Other(name) => !matches!(name.as_ref(), "table_row" | "column"),
            // The paragraphs of a tab block are its labels.
            BlockKind::Paragraph => {
                let parent = block.parent.block().and_then(|id| self.content(id));
                parent.is_none_or(|parent| parent.kind().name() != "tab")
            }
            _ => true,
        }
    }

    fn collect_rows(&self, root: &Parent) -> Vec<Row> {
        struct Level<'a> {
            siblings: std::slice::Iter<'a, BlockId>,
            depth: u32,
            /// The last number at each indentation.
            numbers: Vec<(u32, u32)>,
        }
        let level = |parent: &Parent, depth| Level {
            siblings: match parent {
                Parent::Page => self.top.iter(),
                Parent::Block(id) => self.children(id).iter(),
            },
            depth,
            numbers: Vec::new(),
        };
        let mut rows = Vec::with_capacity(self.blocks.len());
        // An explicit stack, because nothing limits how deep a stored page nests.
        let mut stack = vec![level(root, 0)];
        while let Some(current) = stack.last_mut() {
            let Some(id) = current.siblings.next() else {
                stack.pop();
                continue;
            };
            let Some(block) = self.blocks.get(id).filter(|block| self.has_row(block)) else {
                continue;
            };
            let indent = block.content.indent();
            let numbered = *block.content.kind() == BlockKind::NumberedListItem;
            let number = next_number(&mut current.numbers, indent, numbered);
            let depth = current.depth.saturating_add(indent);
            let structural = u32::try_from(stack.len() - 1).unwrap_or(u32::MAX);
            rows.push(Row {
                id: id.clone(),
                depth,
                level: structural,
                ordinal: numbered.then_some(number),
            });
            if block.content.shows_children() && !self.children(id).is_empty() {
                stack.push(level(&Parent::Block(id.clone()), depth.saturating_add(1)));
            }
        }
        rows
    }

    /// Makes `has_children` of the parent true to its children after a change.
    fn sync_has_children(&mut self, parent: &Parent) {
        let Some(id) = parent.block() else { return };
        let has_children = !self.children(id).is_empty();
        if let Some(block) = self.blocks.get_mut(id)
            && block.has_children != has_children
        {
            Arc::make_mut(block).has_children = has_children;
        }
    }

    pub(crate) fn step_update(
        &mut self,
        id: &BlockId,
        before: &Arc<BlockContent>,
        after: &Arc<BlockContent>,
    ) -> Result<bool, ApplyError> {
        let block = self
            .blocks
            .get_mut(id)
            .ok_or_else(|| ApplyError::UnknownBlock(id.clone()))?;
        if !Arc::ptr_eq(&block.content, before) && block.content != *before {
            return Err(ApplyError::StaleBlock(id.clone()));
        }
        Arc::make_mut(block).content = Arc::clone(after);
        Ok(before.kind() != after.kind()
            || before.indent() != after.indent()
            || before.shows_children() != after.shows_children())
    }

    /// The index for a block at `at`, when the parent and the sibling exist.
    fn index_at(&self, id: &BlockId, at: &Placement) -> Result<usize, ApplyError> {
        let invalid = || ApplyError::InvalidPlacement(id.clone());
        if at
            .parent
            .block()
            .is_some_and(|parent| !self.blocks.contains_key(parent))
        {
            return Err(invalid());
        }
        let Some(after) = &at.after else { return Ok(0) };
        let siblings = self.siblings(&at.parent);
        // Most edits are near the end of the page or near the last one, so the order is from the end.
        siblings
            .iter()
            .rposition(|sibling| sibling == after)
            .map(|at| at + 1)
            .ok_or_else(invalid)
    }

    pub(crate) fn step_insert(
        &mut self,
        block: &Arc<Block>,
        at: &Placement,
    ) -> Result<(), ApplyError> {
        if self.blocks.contains_key(&block.id) {
            return Err(ApplyError::DuplicateBlock(block.id.clone()));
        }
        if block.parent != at.parent {
            return Err(ApplyError::InvalidPlacement(block.id.clone()));
        }
        let index = self.index_at(&block.id, at)?;
        self.siblings_mut(&at.parent)
            .insert(index, block.id.clone());
        self.blocks.insert(block.id.clone(), Arc::clone(block));
        self.sync_has_children(&at.parent);
        Ok(())
    }

    pub(crate) fn step_remove(
        &mut self,
        block: &Arc<Block>,
        at: &Placement,
    ) -> Result<(), ApplyError> {
        let id = &block.id;
        let current = self
            .block(id)
            .ok_or_else(|| ApplyError::UnknownBlock(id.clone()))?;
        if current.content != block.content || self.placement(id).as_ref() != Some(at) {
            return Err(ApplyError::StaleBlock(id.clone()));
        }
        if !self.children(id).is_empty() {
            return Err(ApplyError::HasChildren(id.clone()));
        }
        self.blocks.remove(id);
        self.children.remove(id);
        self.siblings_mut(&at.parent)
            .retain(|sibling| sibling != id);
        self.sync_has_children(&at.parent);
        Ok(())
    }

    pub(crate) fn step_move(
        &mut self,
        id: &BlockId,
        from: &Placement,
        to: &Placement,
    ) -> Result<(), ApplyError> {
        if !self.blocks.contains_key(id) {
            return Err(ApplyError::UnknownBlock(id.clone()));
        }
        if self.placement(id).as_ref() != Some(from) {
            return Err(ApplyError::StaleBlock(id.clone()));
        }
        let inside = to
            .parent
            .block()
            .is_some_and(|parent| self.is_inside(parent, id));
        if inside || to.after.as_ref() == Some(id) {
            return Err(ApplyError::InvalidPlacement(id.clone()));
        }
        self.index_at(id, to)?;
        self.siblings_mut(&from.parent)
            .retain(|sibling| sibling != id);
        let index = self.index_at(id, to)?;
        self.siblings_mut(&to.parent).insert(index, id.clone());
        if from.parent != to.parent {
            if let Some(block) = self.blocks.get_mut(id) {
                Arc::make_mut(block).parent = to.parent.clone();
            }
            self.sync_has_children(&from.parent);
            self.sync_has_children(&to.parent);
        }
        Ok(())
    }
}

/// Counts a sibling and returns its number. A block that is not numbered starts the list of its
/// indentation again, and a shallower block ends the deeper lists.
fn next_number(numbers: &mut Vec<(u32, u32)>, indent: u32, numbered: bool) -> u32 {
    while numbers.last().is_some_and(|(level, _)| *level > indent) {
        numbers.pop();
    }
    let last = match numbers.last() {
        Some((level, number)) if *level == indent => *number,
        _ => {
            numbers.push((indent, 0));
            0
        }
    };
    let number = if numbered { last + 1 } else { 0 };
    if let Some(entry) = numbers.last_mut() {
        entry.1 = number;
    }
    number
}
