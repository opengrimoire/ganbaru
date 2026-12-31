//! The text that has the focus, as every platform tells it.

/// Most characters before the caret that are kept.
pub(crate) const MAX_BEFORE: usize = 64;

/// The kind of text that has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// No text has the focus.
    Nowhere,
    /// Words can be written.
    Text,
    /// A password or a PIN, where nothing is ever written.
    Secret,
}

/// The text that has the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub place: Place,
    /// The characters before the caret, when the app of the text tells them.
    pub before: Option<String>,
    /// Counts how often the pending words became final or the caret went elsewhere. A write that
    /// was planned for another visit does not happen.
    pub visit: u64,
}

/// The focus or the caret changed since the write was planned, or the text takes no words now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved;

/// The end of `characters`, as long as [`Focus::before`] can be.
pub(crate) fn last_characters(characters: &[char]) -> String {
    characters[characters.len().saturating_sub(MAX_BEFORE)..]
        .iter()
        .collect()
}
