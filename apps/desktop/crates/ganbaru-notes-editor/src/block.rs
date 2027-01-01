//! One block: its type, its text, and the rest of its stored payload.

use std::borrow::Borrow;
use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::rich_text::{Color, RichText, RichTextError};

const RICH_TEXT: &str = "rich_text";
const COLOR: &str = "color";
const CHECKED: &str = "checked";
const OPEN: &str = "ganbaru_open";
const INDENT: &str = "ganbaru_indent";
const TOGGLEABLE: &str = "is_toggleable";

/// The identity of a block. A copy is cheap.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(Arc<str>);

impl BlockId {
    /// The stored id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for BlockId {
    fn from(id: &str) -> Self {
        Self(Arc::from(id))
    }
}

impl From<String> for BlockId {
    fn from(id: String) -> Self {
        Self(Arc::from(id))
    }
}

impl Borrow<str> for BlockId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BlockId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The level of a heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum HeadingLevel {
    One,
    Two,
    Three,
    Four,
    Five,
    Six,
}

/// The type of a block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum BlockKind {
    Paragraph,
    Heading(HeadingLevel),
    BulletedListItem,
    NumberedListItem,
    ToDo,
    Toggle,
    Quote,
    Callout,
    Code,
    Divider,
    /// A link to a page inside this one.
    ChildPage,
    /// A type that the editor shows as one unit, with its stored name.
    Other(Arc<str>),
}

impl BlockKind {
    /// Reads a stored type name.
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name {
            "paragraph" => Self::Paragraph,
            "heading_1" => Self::Heading(HeadingLevel::One),
            "heading_2" => Self::Heading(HeadingLevel::Two),
            "heading_3" => Self::Heading(HeadingLevel::Three),
            "heading_4" => Self::Heading(HeadingLevel::Four),
            "heading_5" => Self::Heading(HeadingLevel::Five),
            "heading_6" => Self::Heading(HeadingLevel::Six),
            "bulleted_list_item" => Self::BulletedListItem,
            "numbered_list_item" => Self::NumberedListItem,
            "to_do" => Self::ToDo,
            "toggle" => Self::Toggle,
            "quote" => Self::Quote,
            "callout" => Self::Callout,
            "code" => Self::Code,
            "divider" => Self::Divider,
            "child_page" => Self::ChildPage,
            other => Self::Other(Arc::from(other)),
        }
    }

    /// The stored type name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Heading(HeadingLevel::One) => "heading_1",
            Self::Heading(HeadingLevel::Two) => "heading_2",
            Self::Heading(HeadingLevel::Three) => "heading_3",
            Self::Heading(HeadingLevel::Four) => "heading_4",
            Self::Heading(HeadingLevel::Five) => "heading_5",
            Self::Heading(HeadingLevel::Six) => "heading_6",
            Self::BulletedListItem => "bulleted_list_item",
            Self::NumberedListItem => "numbered_list_item",
            Self::ToDo => "to_do",
            Self::Toggle => "toggle",
            Self::Quote => "quote",
            Self::Callout => "callout",
            Self::Code => "code",
            Self::Divider => "divider",
            Self::ChildPage => "child_page",
            Self::Other(name) => name,
        }
    }

    /// Whether the user types in the block. Any other block is one unit for the selection.
    #[must_use]
    pub const fn is_text(&self) -> bool {
        !matches!(self, Self::Divider | Self::ChildPage | Self::Other(_))
    }

    /// Whether the text can have styles and inline objects. Code is plain text.
    #[must_use]
    pub const fn allows_formatting(&self) -> bool {
        self.is_text() && !matches!(self, Self::Code)
    }

    /// Whether the block has a color of its own.
    #[must_use]
    pub fn has_color(&self) -> bool {
        self.allows_formatting() || self.name() == "table_of_contents"
    }

    /// Whether Enter divides the text of the block into two blocks.
    #[must_use]
    pub const fn splits_on_enter(&self) -> bool {
        self.allows_formatting()
    }

    /// The type of the block that Enter adds after this one.
    #[must_use]
    pub fn sibling_on_enter(&self) -> Self {
        match self {
            Self::BulletedListItem | Self::NumberedListItem | Self::ToDo => self.clone(),
            _ => Self::Paragraph,
        }
    }

    /// Whether Enter in an empty block of this type makes it a paragraph.
    #[must_use]
    pub const fn resets_on_empty_enter(&self) -> bool {
        matches!(
            self,
            Self::BulletedListItem | Self::NumberedListItem | Self::ToDo | Self::Quote
        )
    }

    /// Whether Backspace at the start of the block makes it a paragraph before it merges.
    #[must_use]
    pub const fn resets_on_backspace(&self) -> bool {
        self.allows_formatting() && !matches!(self, Self::Paragraph)
    }
}

/// The type, the text, and the payload of a block: what an edit of one block changes.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockContent {
    kind: BlockKind,
    text: RichText,
    /// The stored payload without the text.
    payload: Map<String, Value>,
}

impl BlockContent {
    /// A new block with this text. Block types without text ignore it.
    #[must_use]
    pub fn new(kind: BlockKind, text: RichText, color: Color) -> Self {
        let mut payload = Map::new();
        if kind.has_color() {
            payload.insert(COLOR.to_owned(), color.name().into());
        }
        match kind {
            BlockKind::ToDo => {
                payload.insert(CHECKED.to_owned(), false.into());
            }
            BlockKind::Toggle => {
                payload.insert(OPEN.to_owned(), true.into());
            }
            BlockKind::Callout => {
                let icon = json!({ "type": "icon", "icon": { "name": "info", "color": "gray" } });
                payload.insert("icon".to_owned(), icon);
            }
            BlockKind::Code => {
                payload.insert("caption".to_owned(), json!([]));
                payload.insert("language".to_owned(), "plain text".into());
            }
            _ => {}
        }
        let text = if !kind.is_text() {
            RichText::default()
        } else if text.spans().is_empty() {
            RichText::plain("")
        } else {
            text
        };
        Self {
            kind,
            text,
            payload,
        }
    }

    /// A new empty paragraph.
    #[must_use]
    pub fn empty_paragraph() -> Self {
        Self::new(BlockKind::Paragraph, RichText::plain(""), Color::Default)
    }

    /// Reads the payload of a stored block.
    ///
    /// # Errors
    ///
    /// Returns an error when a text block has no valid text.
    pub fn from_json(kind: BlockKind, payload: &Value) -> Result<Self, BlockError> {
        Self::from_json_with_labels(kind, payload, |_| None)
    }

    /// Reads the payload of a stored block with a source for the labels of inline objects.
    ///
    /// # Errors
    ///
    /// Returns an error when a text block has no valid text.
    pub fn from_json_with_labels(
        kind: BlockKind,
        payload: &Value,
        label: impl Fn(&Value) -> Option<String>,
    ) -> Result<Self, BlockError> {
        let object = payload.as_object().ok_or(BlockError::Field("payload"))?;
        let mut payload = object.clone();
        let text = if kind.is_text() {
            let text = payload
                .remove(RICH_TEXT)
                .ok_or(BlockError::Field(RICH_TEXT))?;
            RichText::from_json_with_labels(&text, label).map_err(BlockError::Text)?
        } else {
            RichText::default()
        };
        Ok(Self {
            kind,
            text,
            payload,
        })
    }

    /// The stored payload, with the text.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut payload = self.payload.clone();
        if self.kind.is_text() {
            payload.insert(RICH_TEXT.to_owned(), self.text.to_json());
        }
        Value::Object(payload)
    }

    /// The type of the block.
    #[must_use]
    pub const fn kind(&self) -> &BlockKind {
        &self.kind
    }

    /// The text of the block. It is empty for a block type without text.
    #[must_use]
    pub const fn text(&self) -> &RichText {
        &self.text
    }

    /// The stored payload without the text, for the fields that have no accessor.
    #[must_use]
    pub const fn payload(&self) -> &Map<String, Value> {
        &self.payload
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.payload.get(name).and_then(Value::as_bool)
    }

    /// The color of the block.
    #[must_use]
    pub fn color(&self) -> Color {
        self.payload
            .get(COLOR)
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or_default()
    }

    /// Whether a to-do is done.
    #[must_use]
    pub fn is_checked(&self) -> bool {
        self.kind == BlockKind::ToDo && self.flag(CHECKED) == Some(true)
    }

    /// Whether the block hides and shows its children: a toggle or a toggle heading.
    #[must_use]
    pub fn is_toggleable(&self) -> bool {
        match self.kind {
            BlockKind::Toggle => true,
            BlockKind::Heading(_) => self.flag(TOGGLEABLE) == Some(true),
            _ => false,
        }
    }

    /// Whether the block shows its children. Only a toggleable block can be closed.
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.is_toggleable() || self.flag(OPEN) != Some(false)
    }

    /// The visual indentation, which is not a change of parent.
    #[must_use]
    pub fn indent(&self) -> u32 {
        self.payload
            .get(INDENT)
            .and_then(Value::as_u64)
            .and_then(|indent| u32::try_from(indent).ok())
            .unwrap_or(0)
    }

    /// The language of a code block.
    #[must_use]
    pub fn language(&self) -> Option<&str> {
        self.payload.get("language").and_then(Value::as_str)
    }

    /// The title of a link to a page.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.payload.get("title").and_then(Value::as_str)
    }

    /// Whether other blocks can be inside this one.
    #[must_use]
    pub fn accepts_children(&self) -> bool {
        match &self.kind {
            BlockKind::Paragraph
            | BlockKind::BulletedListItem
            | BlockKind::NumberedListItem
            | BlockKind::ToDo
            | BlockKind::Toggle
            | BlockKind::Callout
            | BlockKind::Quote => true,
            BlockKind::Heading(_) => self.is_toggleable(),
            BlockKind::Code | BlockKind::Divider | BlockKind::ChildPage => false,
            BlockKind::Other(name) => match name.as_ref() {
                "child_database" | "column_list" | "column" | "table" | "tab" | "template"
                | "button" => true,
                // A copy of a synced block shows the children of its source.
                "synced_block" => self.payload.get("synced_from").is_some_and(Value::is_null),
                _ => false,
            },
        }
    }

    /// Whether a block of type `child` can be inside this one.
    #[must_use]
    pub fn accepts_child(&self, child: &BlockKind) -> bool {
        match (self.kind.name(), child.name()) {
            ("column_list", child) => child == "column",
            ("table", child) => child == "table_row",
            ("tab", child) => child == "paragraph",
            (_, "column" | "table_row") => false,
            _ => self.accepts_children(),
        }
    }

    /// Whether the children have rows of their own on the page.
    #[must_use]
    pub fn shows_children(&self) -> bool {
        match &self.kind {
            BlockKind::ChildPage => false,
            BlockKind::Heading(_) => self.is_toggleable() && self.is_open(),
            BlockKind::Toggle => self.is_open(),
            BlockKind::Other(name) => match name.as_ref() {
                "column_list" | "column" | "table" | "table_row" | "tab" => false,
                "synced_block" => self.accepts_children(),
                _ => true,
            },
            _ => true,
        }
    }

    fn with_field(&self, name: &str, value: Option<Value>) -> Self {
        let mut next = self.clone();
        match value {
            Some(value) => next.payload.insert(name.to_owned(), value),
            None => next.payload.remove(name),
        };
        next
    }

    /// The block with another text.
    #[must_use]
    pub fn with_text(&self, text: RichText) -> Self {
        Self {
            kind: self.kind.clone(),
            text,
            payload: self.payload.clone(),
        }
    }

    /// The block with another indentation.
    #[must_use]
    pub fn with_indent(&self, indent: u32) -> Self {
        self.with_field(INDENT, (indent > 0).then(|| indent.into()))
    }

    /// A toggleable block that shows or hides its children. Other blocks do not change.
    #[must_use]
    pub fn with_open(&self, open: bool) -> Self {
        if self.is_toggleable() {
            self.with_field(OPEN, Some(open.into()))
        } else {
            self.clone()
        }
    }

    /// A to-do that is done or not. Other blocks do not change.
    #[must_use]
    pub fn with_checked(&self, checked: bool) -> Self {
        if self.kind == BlockKind::ToDo {
            self.with_field(CHECKED, Some(checked.into()))
        } else {
            self.clone()
        }
    }

    /// The block with another color, when its type has one.
    #[must_use]
    pub fn with_color(&self, color: Color) -> Self {
        if self.kind.has_color() {
            self.with_field(COLOR, Some(color.name().into()))
        } else {
            self.clone()
        }
    }

    /// The block as another type, with its text, color, and indentation.
    #[must_use]
    pub fn converted(&self, kind: BlockKind) -> Self {
        let color = if kind.has_color() {
            self.color()
        } else {
            Color::Default
        };
        let text = if kind == BlockKind::Code {
            RichText::plain(self.text.text())
        } else {
            self.text.clone()
        };
        let next = Self::new(kind, text, color).with_indent(self.indent());
        if next.kind == BlockKind::Callout {
            next.with_default_callout_icon()
        } else {
            next
        }
    }

    /// An empty block of another type that keeps only the indentation.
    #[must_use]
    pub fn replaced(&self, kind: BlockKind) -> Self {
        let color = if kind == BlockKind::Callout {
            Color::Background(crate::rich_text::Hue::Gray)
        } else {
            Color::Default
        };
        let next = Self::new(kind, RichText::plain(""), color).with_indent(self.indent());
        if next.kind == BlockKind::Callout {
            next.with_default_callout_icon()
        } else {
            next
        }
    }

    /// The icon of a callout that the user makes from another block.
    fn with_default_callout_icon(&self) -> Self {
        self.with_field("icon", Some(json!({ "type": "emoji", "emoji": "💡" })))
    }
}

/// Where a block is: directly on the page or inside another block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Parent {
    /// The page of the document.
    Page,
    /// Another block.
    Block(BlockId),
}

impl Parent {
    /// The parent block, or nothing for the page.
    #[must_use]
    pub const fn block(&self) -> Option<&BlockId> {
        match self {
            Self::Page => None,
            Self::Block(id) => Some(id),
        }
    }
}

/// A stored block that the editor cannot read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockError {
    /// A required field is missing or has the wrong type.
    Field(&'static str),
    /// The text of the block is not valid.
    Text(RichTextError),
}

impl fmt::Display for BlockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Field(name) => {
                write!(formatter, "the block field {name} is missing or not valid")
            }
            Self::Text(error) => write!(formatter, "the text of the block is not valid: {error}"),
        }
    }
}

impl std::error::Error for BlockError {}

/// One block of a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The identity of the block.
    pub id: BlockId,
    /// Where the block is.
    pub parent: Parent,
    /// The type, the text, and the payload.
    pub content: Arc<BlockContent>,
    /// The opaque revision that a compound edit must name. A block that was never saved has none.
    pub edit_revision: Option<Arc<str>>,
    /// The opaque revision that an update of the content must name.
    pub content_revision: Option<Arc<str>>,
    /// Whether the block has children, also when the document did not load them.
    pub has_children: bool,
    /// Whether the block is in the trash. Such a block has no row.
    pub in_trash: bool,
    /// The stored fields that the editor does not read.
    rest: Arc<Map<String, Value>>,
}

impl Block {
    /// A new block that is not stored yet.
    #[must_use]
    pub fn new(id: BlockId, parent: Parent, content: BlockContent) -> Self {
        Self {
            id,
            parent,
            content: Arc::new(content),
            edit_revision: None,
            content_revision: None,
            has_children: false,
            in_trash: false,
            rest: Arc::new(Map::new()),
        }
    }

    /// Reads a stored block.
    ///
    /// # Errors
    ///
    /// Returns an error when a field that the editor needs is missing or not valid.
    pub fn from_json(value: &Value) -> Result<Self, BlockError> {
        Self::from_json_with_labels(value, |_| None)
    }

    /// Reads a stored block with a source for the labels of inline objects.
    ///
    /// # Errors
    ///
    /// Returns an error when a field that the editor needs is missing or not valid.
    pub fn from_json_with_labels(
        value: &Value,
        label: impl Fn(&Value) -> Option<String>,
    ) -> Result<Self, BlockError> {
        let mut rest = value.as_object().ok_or(BlockError::Field("block"))?.clone();
        let id = take_string(&mut rest, "id")?;
        let kind = BlockKind::parse(&take_string(&mut rest, "type")?);
        let payload = rest
            .remove(kind.name())
            .ok_or(BlockError::Field("payload"))?;
        let content = BlockContent::from_json_with_labels(kind, &payload, label)?;
        let parent = rest.get("parent").ok_or(BlockError::Field("parent"))?;
        let parent = match parent.get("type").and_then(Value::as_str) {
            Some("page_id") => {
                rest.remove("parent");
                Parent::Page
            }
            Some("block_id") => {
                let id = parent.get("block_id").and_then(Value::as_str);
                let parent = Parent::Block(id.ok_or(BlockError::Field("parent"))?.into());
                rest.remove("parent");
                parent
            }
            _ => return Err(BlockError::Field("parent")),
        };
        Ok(Self {
            id: id.into(),
            parent,
            content: Arc::new(content),
            edit_revision: take_revision(&mut rest, "edit_revision")?,
            content_revision: take_revision(&mut rest, "content_revision")?,
            has_children: take_bool(&mut rest, "has_children")?,
            in_trash: take_bool(&mut rest, "in_trash")?,
            rest: Arc::new(rest),
        })
    }

    /// The stored form of the block on the page `page_id`.
    #[must_use]
    pub fn to_json(&self, page_id: &str) -> Value {
        let mut block = (*self.rest).clone();
        let parent = match &self.parent {
            Parent::Page => json!({ "type": "page_id", "page_id": page_id }),
            Parent::Block(id) => json!({ "type": "block_id", "block_id": id.as_str() }),
        };
        block.insert("parent".to_owned(), parent);
        block.insert("id".to_owned(), self.id.as_str().into());
        block.insert("type".to_owned(), self.content.kind().name().into());
        block.insert(
            self.content.kind().name().to_owned(),
            self.content.to_json(),
        );
        block.insert("has_children".to_owned(), self.has_children.into());
        block.insert("in_trash".to_owned(), self.in_trash.into());
        let revisions = [
            ("edit_revision", &self.edit_revision),
            ("content_revision", &self.content_revision),
        ];
        for (name, revision) in revisions {
            if let Some(revision) = revision {
                block.insert(name.to_owned(), revision.as_ref().into());
            }
        }
        Value::Object(block)
    }
}

fn take_string(fields: &mut Map<String, Value>, name: &'static str) -> Result<String, BlockError> {
    match fields.remove(name) {
        Some(Value::String(value)) => Ok(value),
        _ => Err(BlockError::Field(name)),
    }
}

fn take_bool(fields: &mut Map<String, Value>, name: &'static str) -> Result<bool, BlockError> {
    fields
        .remove(name)
        .and_then(|value| value.as_bool())
        .ok_or(BlockError::Field(name))
}

fn take_revision(
    fields: &mut Map<String, Value>,
    name: &'static str,
) -> Result<Option<Arc<str>>, BlockError> {
    match fields.remove(name) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.into())),
        Some(_) => Err(BlockError::Field(name)),
    }
}
