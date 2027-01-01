//! The model and the editing rules of a Notes page.
//!
//! This crate knows nothing about GPUI, a database, or a runtime. The view paints a [`Document`]
//! and turns input into an [`Edit`]; undo and saving use the same [`Edit`]. Every offset is in
//! bytes; only [`utf16`] converts for platform text input.

pub mod block;
pub mod document;
pub mod edit;
pub mod position;
pub mod rich_text;
pub mod utf16;

pub use block::{Block, BlockContent, BlockError, BlockId, BlockKind, HeadingLevel, Parent};
pub use document::{Document, DocumentError, Row};
pub use edit::{ApplyError, Change, Edit, EditKind, Placement};
pub use position::{Position, Selection};
pub use rich_text::{
    Atom, AtomKind, Color, Content, Hue, RichText, RichTextError, Span, Style, StylePatch, Toggle,
};

#[cfg(test)]
mod tests;
