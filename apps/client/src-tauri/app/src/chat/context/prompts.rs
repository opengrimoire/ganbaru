//! Questions only the person at this device can answer.
//!
//! The answers grant authority, so a host asks through a surface that no web content can
//! control.

use std::path::PathBuf;
use std::pin::Pin;

/// An answer that arrives when the person gives it.
pub type PromptAnswer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A question with one way to allow and one to cancel.
#[derive(Clone, Debug)]
pub struct ConfirmPrompt {
    pub title: String,
    pub message: String,
    pub allow_label: String,
    pub cancel_label: String,
}

/// A question with two answers and a way to cancel.
#[derive(Clone, Debug)]
pub struct ChoicePrompt {
    pub title: String,
    pub message: String,
    pub accept_label: String,
    pub decline_label: String,
    pub cancel_label: String,
}

/// The answer to a [`ChoicePrompt`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Accept,
    Decline,
    Cancel,
}

/// What a file picker offers.
#[derive(Clone, Debug)]
pub enum PickKind {
    /// One existing file.
    File,
    /// One existing folder, starting in `start_directory` where it is given.
    Folder { start_directory: Option<PathBuf> },
    /// Any number of files with one of `extensions`.
    Files {
        filter_name: &'static str,
        extensions: &'static [&'static str],
    },
    /// The place of a new file.
    Save {
        file_name: &'static str,
        filter_name: &'static str,
        extensions: &'static [&'static str],
    },
}

/// The outcome of a file picker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Picked {
    /// The chosen paths, at least one.
    Paths(Vec<PathBuf>),
    /// Nothing was chosen, or another file dialog is already open.
    Canceled,
    /// A chosen place is not a local path.
    NotLocal,
    /// The picker closed without reporting a result.
    Unanswered,
}

/// Asks the person at this device.
pub trait NativePrompts: Send + Sync {
    /// Whether the person allows what `prompt` describes, or `None` when it closed without a
    /// result.
    fn confirm(&self, prompt: ConfirmPrompt) -> PromptAnswer<'_, Option<bool>>;

    /// The answer to `prompt`, or `None` when it closed without a result.
    fn choose(&self, prompt: ChoicePrompt) -> PromptAnswer<'_, Option<Choice>>;

    /// Lets the person pick what `kind` offers.
    fn pick(&self, title: String, kind: PickKind) -> PromptAnswer<'_, Picked>;
}
