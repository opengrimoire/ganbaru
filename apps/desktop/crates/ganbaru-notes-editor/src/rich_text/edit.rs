//! Slices, replacements, styles, and links.

use std::ops::Range;
use std::sync::Arc;

use super::{Color, Content, RichText, Span, Style};

/// A style that a shortcut or a menu turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Toggle {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Code,
}

/// The styles to change. A field without a value keeps the style of each span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct StylePatch {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
    pub code: Option<bool>,
    pub color: Option<Color>,
}

impl StylePatch {
    /// Turns one style on or off.
    #[must_use]
    pub fn set(toggle: Toggle, on: bool) -> Self {
        let mut patch = Self::default();
        let field = match toggle {
            Toggle::Bold => &mut patch.bold,
            Toggle::Italic => &mut patch.italic,
            Toggle::Underline => &mut patch.underline,
            Toggle::Strikethrough => &mut patch.strikethrough,
            Toggle::Code => &mut patch.code,
        };
        *field = Some(on);
        patch
    }

    /// Changes only the color.
    #[must_use]
    pub fn color(color: Color) -> Self {
        Self {
            color: Some(color),
            ..Self::default()
        }
    }

    fn apply(&self, style: &mut Style) {
        style.bold = self.bold.unwrap_or(style.bold);
        style.italic = self.italic.unwrap_or(style.italic);
        style.underline = self.underline.unwrap_or(style.underline);
        style.strikethrough = self.strikethrough.unwrap_or(style.strikethrough);
        style.code = self.code.unwrap_or(style.code);
        style.color = self.color.unwrap_or(style.color);
    }
}

impl Style {
    /// Whether a style that can be toggled is on.
    #[must_use]
    pub const fn has(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::Bold => self.bold,
            Toggle::Italic => self.italic,
            Toggle::Underline => self.underline,
            Toggle::Strikethrough => self.strikethrough,
            Toggle::Code => self.code,
        }
    }
}

impl RichText {
    /// Adds a span and merges it into the last one when both are text of the same style.
    pub(super) fn push_merged(&mut self, text: &str, span: &Span) {
        if span.content.is_atom() {
            self.push_raw(text, span.style.clone(), span.content.clone());
            return;
        }
        if text.is_empty() {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if last.style == span.style && last.content == span.content => {
                last.len += text.len();
                self.text.push_str(text);
            }
            _ => self.push_raw(text, span.style.clone(), span.content.clone()),
        }
    }

    pub(super) fn push_plain(&mut self, text: &str) {
        let span = Span {
            len: text.len(),
            style: Style::default(),
            content: Content::PLAIN,
        };
        self.push_merged(text, &span);
    }

    pub(super) fn extend_merged(&mut self, other: &Self) {
        for (range, span) in other.ranges() {
            self.push_merged(&other.text[range], span);
        }
    }

    /// An edit never leaves a block without a span, because the stored form has one empty item.
    pub(super) fn or_empty(self) -> Self {
        if self.spans.is_empty() {
            Self::plain("")
        } else {
            self
        }
    }

    /// Orders and clamps a range, and grows it over every character that it touches in part.
    pub(crate) fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let (start, end) = (range.start.min(range.end), range.start.max(range.end));
        let mut start = start.min(self.len());
        let mut end = end.min(self.len());
        while !self.text.is_char_boundary(start) {
            start -= 1;
        }
        while !self.text.is_char_boundary(end) {
            end += 1;
        }
        start..end
    }

    /// The part of the text in `range`. An inline object that the range covers only in part is
    /// left out.
    #[must_use]
    pub fn slice(&self, range: Range<usize>) -> Self {
        let range = self.clamp(range);
        let mut output = Self::default();
        for (covered, span) in self.ranges() {
            output.push_part(self, &covered, span, &range);
        }
        output
    }

    fn push_part(
        &mut self,
        source: &Self,
        covered: &Range<usize>,
        span: &Span,
        wanted: &Range<usize>,
    ) {
        let start = covered.start.max(wanted.start);
        let end = covered.end.min(wanted.end);
        let whole = start == covered.start && end == covered.end;
        if span.content.is_atom() {
            if whole {
                self.push_raw(
                    &source.text[start..end],
                    span.style.clone(),
                    span.content.clone(),
                );
            }
        } else if start < end {
            if whole {
                self.push_raw(
                    &source.text[start..end],
                    span.style.clone(),
                    span.content.clone(),
                );
            } else {
                self.push_merged(&source.text[start..end], span);
            }
        }
    }

    /// Divides the text at a range that the caller removes.
    ///
    /// An inline object without a label at the start of the range stays before it, and one at the
    /// end stays after it. So no edit removes an object that the user cannot see.
    fn around(&self, range: &Range<usize>) -> (Self, Self) {
        let mut before = Self::default();
        let mut after = Self::default();
        for (covered, span) in self.ranges() {
            let empty_atom = covered.is_empty() && span.content.is_atom();
            if empty_atom && covered.start == range.end && !range.is_empty() {
                after.push_raw("", span.style.clone(), span.content.clone());
            } else if empty_atom && covered.start > range.start && covered.start <= range.end {
                continue;
            } else if covered.end <= range.start {
                before.push_part(self, &covered, span, &(0..range.start));
            } else if covered.start >= range.end {
                after.push_part(self, &covered, span, &(range.end..self.len()));
            } else if !span.content.is_atom() {
                before.push_part(self, &covered, span, &(0..range.start));
                after.push_part(self, &covered, span, &(range.end..self.len()));
            }
        }
        (before, after)
    }

    /// Puts `replacement` in the place of `range`.
    ///
    /// The range grows over inline objects that it touches in part, and a caret inside an object
    /// moves to its nearest edge.
    #[must_use]
    pub fn replace(&self, range: Range<usize>, replacement: &Self) -> Self {
        let (before, after) = self.around(&self.snap_range(range));
        let mut output = Self::default();
        output.extend_merged(&before);
        output.extend_merged(replacement);
        output.extend_merged(&after);
        output.or_empty()
    }

    /// Divides the text for two blocks. The selected text is in neither part.
    #[must_use]
    pub fn split(&self, range: Range<usize>) -> (Self, Self) {
        let (before, after) = self.around(&self.snap_range(range));
        (before.or_empty(), after.or_empty())
    }

    /// Adds the text of another block at the end.
    #[must_use]
    pub fn concat(&self, other: &Self) -> Self {
        self.replace(self.len()..self.len(), other)
    }

    fn restyle(&self, range: Range<usize>, change: impl Fn(&mut Style)) -> Self {
        let range = self.clamp(range);
        if range.is_empty() {
            return self.clone();
        }
        let mut output = Self::default();
        for (covered, span) in self.ranges() {
            if covered.end <= range.start || covered.start >= range.end || span.content.is_atom() {
                output.push_raw(
                    &self.text[covered],
                    span.style.clone(),
                    span.content.clone(),
                );
                continue;
            }
            let start = covered.start.max(range.start);
            let end = covered.end.min(range.end);
            output.push_part(self, &covered, span, &(covered.start..start));
            let mut changed = span.clone();
            change(&mut changed.style);
            output.push_merged(&self.text[start..end], &changed);
            output.push_part(self, &covered, span, &(end..covered.end));
        }
        output.or_empty()
    }

    /// Changes the style of the text in `range`. Inline objects keep theirs.
    #[must_use]
    pub fn with_style(&self, range: Range<usize>, patch: &StylePatch) -> Self {
        self.restyle(range, |style| patch.apply(style))
    }

    /// Links the text in `range` to `url`, or removes its links. The caller checks the address.
    #[must_use]
    pub fn with_link(&self, range: Range<usize>, url: Option<&str>) -> Self {
        let link: Option<Arc<str>> = url.map(Arc::from);
        self.restyle(range, |style| style.link.clone_from(&link))
    }

    /// The style that new text at a caret would have, or the style that a whole range shares.
    ///
    /// A style of a range is on only when all of its text has it. The link is never part of the
    /// answer, see [`RichText::link_at`].
    #[must_use]
    pub fn style_in(&self, range: Range<usize>) -> Style {
        let range = self.clamp(range);
        let style = if range.is_empty() {
            self.style_at(range.start)
        } else {
            self.shared_style(&range)
        };
        Style {
            link: None,
            ..style
        }
    }

    fn style_at(&self, offset: usize) -> Style {
        let mut previous = Style::default();
        for (covered, span) in self.ranges().filter(|(_, span)| !span.content.is_atom()) {
            if covered.contains(&offset) {
                return span.style.clone();
            }
            if covered.end == offset && !covered.is_empty() {
                previous = span.style.clone();
            }
        }
        previous
    }

    fn shared_style(&self, range: &Range<usize>) -> Style {
        let mut shared: Option<Style> = None;
        for (covered, span) in self.ranges() {
            if span.content.is_atom() || covered.end <= range.start || covered.start >= range.end {
                continue;
            }
            let style = &span.style;
            shared = Some(match shared {
                None => style.clone(),
                Some(common) => Style {
                    bold: common.bold && style.bold,
                    italic: common.italic && style.italic,
                    underline: common.underline && style.underline,
                    strikethrough: common.strikethrough && style.strikethrough,
                    code: common.code && style.code,
                    color: if common.color == style.color {
                        common.color
                    } else {
                        Color::Default
                    },
                    link: None,
                },
            });
        }
        shared.unwrap_or_default()
    }

    /// The link of a selection with the text to edit.
    ///
    /// For a caret the range is the whole link around it. For a selection the address is the one
    /// that its links share, and the range is the selection.
    #[must_use]
    pub fn link_at(&self, range: Range<usize>) -> (Range<usize>, Option<Arc<str>>) {
        let range = self.clamp(range);
        let links: Vec<(Range<usize>, Option<&Arc<str>>)> = self
            .ranges()
            .filter(|(covered, _)| !covered.is_empty())
            .map(|(covered, span)| {
                (
                    covered,
                    span.style.link.as_ref().filter(|_| !span.content.is_atom()),
                )
            })
            .collect();
        if !range.is_empty() {
            let mut found = links
                .iter()
                .filter(|(covered, _)| covered.end > range.start && covered.start < range.end)
                .filter_map(|(_, link)| *link);
            let first = found.next().cloned();
            let shared = first.filter(|first| found.all(|link| link == first));
            return (range, shared);
        }
        let Some(index) = links.iter().position(|(covered, link)| {
            link.is_some() && covered.start <= range.start && range.start <= covered.end
        }) else {
            return (range, None);
        };
        let link = links[index].1;
        let same = |(_, other): &&(Range<usize>, Option<&Arc<str>>)| *other == link;
        let first = index - links[..index].iter().rev().take_while(same).count();
        let last = index + links[index + 1..].iter().take_while(same).count();
        (links[first].0.start..links[last].0.end, link.cloned())
    }
}
