//! The styled text of one block.
//!
//! A block keeps one flat string and an ordered list of spans that cover it. The labels of
//! mentions and equations are part of the string, so every offset means the same thing for the
//! text, the spans, and the view.

mod edit;
mod json;
mod preserve;
mod ranges;

use std::ops::Range;
use std::sync::Arc;

use serde_json::Value;

pub use edit::{StylePatch, Toggle};
pub use json::RichTextError;

/// A text or background color that a span or a block can have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Color {
    /// The color of the surrounding text.
    #[default]
    Default,
    /// A text color.
    Text(Hue),
    /// A color behind the text.
    Background(Hue),
}

/// The hue of a [`Color`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Hue {
    Gray,
    Brown,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Red,
}

impl Hue {
    /// Every hue in the order of the color menu.
    pub const ALL: [Self; 9] = [
        Self::Gray,
        Self::Brown,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
    ];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gray => "gray",
            Self::Brown => "brown",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
        }
    }
}

impl Color {
    /// Reads a stored color name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        if name == "default" {
            return Some(Self::Default);
        }
        let (hue, background) = match name.strip_suffix("_background") {
            Some(hue) => (hue, true),
            None => (name, false),
        };
        let hue = Hue::ALL.into_iter().find(|known| known.name() == hue)?;
        Some(if background {
            Self::Background(hue)
        } else {
            Self::Text(hue)
        })
    }

    /// The stored name.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Default => "default".to_owned(),
            Self::Text(hue) => hue.name().to_owned(),
            Self::Background(hue) => format!("{}_background", hue.name()),
        }
    }
}

/// The look and the link of a span.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub color: Color,
    /// The address that the text opens, as stored.
    pub link: Option<Arc<str>>,
}

impl Style {
    /// Whether the span looks like plain text.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// What kind of inline object an [`Atom`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomKind {
    /// A mention of a page, a person, a date, and so on.
    Mention,
    /// An inline equation.
    Equation,
    /// An inline type that this version does not know.
    Unknown,
}

/// An inline object that edits never split. It keeps its exact stored JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    kind: AtomKind,
    json: Value,
}

impl Atom {
    /// The kind of object.
    #[must_use]
    pub const fn kind(&self) -> AtomKind {
        self.kind
    }

    /// The stored rich text item.
    #[must_use]
    pub const fn json(&self) -> &Value {
        &self.json
    }
}

/// What a span holds.
#[derive(Clone, Debug)]
pub enum Content {
    /// Editable text. `origin` is the stored item when it says more than the text and the style,
    /// so that a write keeps fields that this version does not know.
    Text {
        /// The stored item, or nothing when the text and the style describe it in full.
        origin: Option<Arc<Value>>,
    },
    /// An inline object that is one unit.
    Atom(Arc<Atom>),
}

impl Content {
    const PLAIN: Self = Self::Text { origin: None };

    /// Whether the span is one unit for the caret.
    #[must_use]
    pub const fn is_atom(&self) -> bool {
        matches!(self, Self::Atom(_))
    }
}

impl PartialEq for Content {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text { origin: None }, Self::Text { origin: None }) => true,
            (
                Self::Text { origin: Some(left) },
                Self::Text {
                    origin: Some(right),
                },
            ) => Arc::ptr_eq(left, right) || left == right,
            (Self::Atom(left), Self::Atom(right)) => Arc::ptr_eq(left, right) || left == right,
            _ => false,
        }
    }
}

/// A run of text with one style, or one inline object.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// Length in bytes of the part of the text that the span covers.
    pub len: usize,
    /// The look of the span.
    pub style: Style,
    /// What the span holds.
    pub content: Content,
}

/// The text of one block with its spans. The lengths of the spans add up to the length of the text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText {
    text: String,
    spans: Vec<Span>,
}

impl RichText {
    /// One span of plain text. An empty block stores one empty span.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self::styled(text, Style::default())
    }

    /// One span of text with a style.
    #[must_use]
    pub fn styled(text: impl Into<String>, style: Style) -> Self {
        let text = text.into();
        let spans = vec![Span {
            len: text.len(),
            style,
            content: Content::PLAIN,
        }];
        Self { text, spans }
    }

    /// The flat text, with the labels of inline objects.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The spans in order.
    #[must_use]
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// The length of the text in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Whether the text has no characters. An inline object without a label counts as content.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && !self.spans.iter().any(|span| span.content.is_atom())
    }

    /// The spans with the bytes that each one covers.
    pub fn ranges(&self) -> impl Iterator<Item = (Range<usize>, &Span)> {
        let mut start = 0;
        self.spans.iter().map(move |span| {
            let range = start..start + span.len;
            start = range.end;
            (range, span)
        })
    }

    /// Whether the text has a link, an inline object, or a style.
    #[must_use]
    pub fn has_formatting(&self) -> bool {
        self.spans
            .iter()
            .any(|span| span.content.is_atom() || !span.style.is_plain())
    }
}
