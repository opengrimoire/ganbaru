//! Conversion between [`RichText`] and the stored rich text array, without loss.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Atom, AtomKind, Color, Content, RichText, Span, Style};

/// A stored rich text array that cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RichTextError {
    /// The value is not an array.
    NotAnArray,
    /// The item at this index is not an object.
    NotAnObject(usize),
    /// The text item at this index has no text.
    MissingText(usize),
}

impl fmt::Display for RichTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnArray => formatter.write_str("rich text is not an array"),
            Self::NotAnObject(index) => {
                write!(formatter, "rich text item {index} is not an object")
            }
            Self::MissingText(index) => write!(formatter, "rich text item {index} has no text"),
        }
    }
}

impl std::error::Error for RichTextError {}

impl RichText {
    /// Reads a stored rich text array.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is not an array of rich text items.
    pub fn from_json(value: &Value) -> Result<Self, RichTextError> {
        Self::from_json_with_labels(value, |_| None)
    }

    /// Reads a stored rich text array and asks `label` for the text of each inline object.
    ///
    /// A mention can be stored with only an id. `label` gives its current name, which is shown but
    /// never written. Without an answer the stored text is used.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is not an array of rich text items.
    pub fn from_json_with_labels(
        value: &Value,
        label: impl Fn(&Value) -> Option<String>,
    ) -> Result<Self, RichTextError> {
        let items = value.as_array().ok_or(RichTextError::NotAnArray)?;
        let mut rich_text = Self {
            text: String::new(),
            spans: Vec::with_capacity(items.len()),
        };
        for (index, item) in items.iter().enumerate() {
            let object = item.as_object().ok_or(RichTextError::NotAnObject(index))?;
            let plain_text = object.get("plain_text").and_then(Value::as_str);
            let style = read_style(object);
            let kind = match object.get("type").and_then(Value::as_str) {
                Some("text") => None,
                Some("mention") => Some(AtomKind::Mention),
                Some("equation") => Some(AtomKind::Equation),
                _ => Some(AtomKind::Unknown),
            };
            if let Some(kind) = kind {
                let text = label(item).unwrap_or_else(|| plain_text.unwrap_or_default().to_owned());
                let atom = Atom {
                    kind,
                    json: item.clone(),
                };
                rich_text.push_raw(&text, style, Content::Atom(Arc::new(atom)));
                continue;
            }
            let text = plain_text
                .or_else(|| item.pointer("/text/content").and_then(Value::as_str))
                .ok_or(RichTextError::MissingText(index))?;
            let origin = (*item != canonical_item(text, &style)).then(|| Arc::new(item.clone()));
            rich_text.push_raw(text, style, Content::Text { origin });
        }
        Ok(rich_text)
    }

    /// The stored rich text array.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let items = self.ranges().map(|(range, span)| match &span.content {
            Content::Atom(atom) => atom.json.clone(),
            Content::Text { origin: None } => canonical_item(&self.text[range], &span.style),
            Content::Text {
                origin: Some(origin),
            } => patched_item(origin, &self.text[range], &span.style),
        });
        Value::Array(items.collect())
    }

    /// Adds a span as it is, also when it is empty or equal to the last one.
    pub(super) fn push_raw(&mut self, text: &str, style: Style, content: Content) {
        self.text.push_str(text);
        self.spans.push(Span {
            len: text.len(),
            style,
            content,
        });
    }
}

fn read_style(item: &Map<String, Value>) -> Style {
    let annotations = item.get("annotations");
    let flag = |name: &str| {
        annotations
            .and_then(|value| value.get(name))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let link = item
        .get("text")
        .and_then(|text| text.get("link"))
        .and_then(|link| link.get("url"))
        .or_else(|| item.get("href"))
        .and_then(Value::as_str);
    Style {
        bold: flag("bold"),
        italic: flag("italic"),
        underline: flag("underline"),
        strikethrough: flag("strikethrough"),
        code: flag("code"),
        color: annotations
            .and_then(|value| value.get("color"))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or_default(),
        link: link.map(Arc::from),
    }
}

fn link_json(style: &Style) -> Value {
    style
        .link
        .as_deref()
        .map_or(Value::Null, |url| json!({ "url": url }))
}

fn href_json(style: &Style) -> Value {
    style.link.as_deref().map_or(Value::Null, Value::from)
}

fn annotations(style: &Style) -> [(&'static str, Value); 6] {
    [
        ("bold", style.bold.into()),
        ("italic", style.italic.into()),
        ("strikethrough", style.strikethrough.into()),
        ("underline", style.underline.into()),
        ("code", style.code.into()),
        ("color", style.color.name().into()),
    ]
}

/// The item that the app writes for text with this style.
fn canonical_item(text: &str, style: &Style) -> Value {
    json!({
        "type": "text",
        "text": { "content": text, "link": link_json(style) },
        "annotations": Map::from_iter(
            annotations(style).map(|(name, value)| (name.to_owned(), value)),
        ),
        "plain_text": text,
        "href": href_json(style),
    })
}

/// The stored item with only the fields replaced that the span changed.
fn patched_item(origin: &Value, text: &str, style: &Style) -> Value {
    let mut item = origin.clone();
    let Some(object) = item.as_object_mut() else {
        return canonical_item(text, style);
    };
    let before = read_style(object);
    let before_text = object
        .get("plain_text")
        .or_else(|| origin.pointer("/text/content"))
        .and_then(Value::as_str);
    if before_text != Some(text) {
        object.insert("plain_text".to_owned(), text.into());
        set_member(object, "text", "content", text.into());
    }
    if before.link != style.link {
        object.insert("href".to_owned(), href_json(style));
        set_member(object, "text", "link", link_json(style));
    }
    for ((name, old), (_, new)) in annotations(&before).into_iter().zip(annotations(style)) {
        if old != new {
            set_member(object, "annotations", name, new);
        }
    }
    item
}

fn set_member(object: &mut Map<String, Value>, parent: &str, name: &str, value: Value) {
    let member = object
        .entry(parent)
        .or_insert_with(|| Value::Object(Map::new()));
    if !member.is_object() {
        *member = Value::Object(Map::new());
    }
    if let Some(member) = member.as_object_mut() {
        member.insert(name.to_owned(), value);
    }
}
