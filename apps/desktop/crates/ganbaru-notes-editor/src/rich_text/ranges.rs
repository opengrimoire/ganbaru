//! Caret stops: inline objects, characters as the user sees them, and words.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::RichText;

impl RichText {
    fn atoms(&self) -> impl Iterator<Item = Range<usize>> {
        self.ranges()
            .filter(|(covered, span)| span.content.is_atom() && !covered.is_empty())
            .map(|(covered, _)| covered)
    }

    /// The inline object that has `offset` strictly inside it.
    #[must_use]
    pub fn atom_around(&self, offset: usize) -> Option<Range<usize>> {
        self.atoms()
            .find(|atom| atom.start < offset && offset < atom.end)
    }

    /// The inline object that ends at `offset`.
    #[must_use]
    pub fn atom_before(&self, offset: usize) -> Option<Range<usize>> {
        self.atoms().find(|atom| atom.end == offset)
    }

    /// The inline object that starts at `offset`.
    #[must_use]
    pub fn atom_after(&self, offset: usize) -> Option<Range<usize>> {
        self.atoms().find(|atom| atom.start == offset)
    }

    /// Moves a caret that is inside an inline object to the nearest edge, or to the end when both
    /// edges are as near.
    #[must_use]
    pub fn snap_offset(&self, offset: usize) -> usize {
        let offset = self.clamp(offset..offset).start;
        match self.atom_around(offset) {
            Some(atom) => {
                let before = self.text[atom.start..offset].chars().count();
                let after = self.text[offset..atom.end].chars().count();
                if before < after { atom.start } else { atom.end }
            }
            None => offset,
        }
    }

    /// Orders a range and grows it over inline objects that it touches in part. An empty range
    /// follows [`RichText::snap_offset`].
    #[must_use]
    pub fn snap_range(&self, range: Range<usize>) -> Range<usize> {
        if range.start == range.end {
            let offset = self.snap_offset(range.start);
            return offset..offset;
        }
        let range = self.clamp(range);
        let start = self
            .atom_around(range.start)
            .map_or(range.start, |atom| atom.start);
        let end = self
            .atom_around(range.end)
            .map_or(range.end, |atom| atom.end);
        start..end
    }

    /// The caret stop after `offset`, or nothing at the end of the text.
    #[must_use]
    pub fn next_grapheme(&self, offset: usize) -> Option<usize> {
        let offset = self.clamp(offset..offset).start;
        if let Some(atom) = self.atom_after(offset).or_else(|| self.atom_around(offset)) {
            return Some(atom.end);
        }
        let limit = self
            .atoms()
            .map(|atom| atom.start)
            .find(|start| *start > offset);
        let end = limit.unwrap_or(self.len());
        self.text[offset..end]
            .graphemes(true)
            .next()
            .map(|grapheme| offset + grapheme.len())
    }

    /// The caret stop before `offset`, or nothing at the start of the text.
    #[must_use]
    pub fn previous_grapheme(&self, offset: usize) -> Option<usize> {
        let offset = self.clamp(offset..offset).start;
        if let Some(atom) = self
            .atom_before(offset)
            .or_else(|| self.atom_around(offset))
        {
            return Some(atom.start);
        }
        let limit = self.atoms().filter(|atom| atom.end < offset).last();
        let start = limit.map_or(0, |atom| atom.end);
        self.text[start..offset]
            .graphemes(true)
            .next_back()
            .map(|last| offset - last.len())
    }

    /// The words of the text. An inline object is one word.
    fn words(&self) -> Vec<Range<usize>> {
        let mut words = Vec::new();
        let mut start = 0;
        let add_text = |words: &mut Vec<Range<usize>>, part: Range<usize>| {
            words.extend(
                self.text[part.clone()]
                    .unicode_word_indices()
                    .map(|(at, word)| part.start + at..part.start + at + word.len()),
            );
        };
        for atom in self.atoms() {
            add_text(&mut words, start..atom.start);
            start = atom.end;
            words.push(atom);
        }
        add_text(&mut words, start..self.len());
        words
    }

    /// The end of the word at or after `offset`, or the end of the text.
    #[must_use]
    pub fn next_word(&self, offset: usize) -> usize {
        let words = self.words();
        words
            .iter()
            .map(|word| word.end)
            .find(|end| *end > offset)
            .unwrap_or(self.len())
    }

    /// The start of the word at or before `offset`, or the start of the text.
    #[must_use]
    pub fn previous_word(&self, offset: usize) -> usize {
        let words = self.words();
        words
            .iter()
            .rev()
            .map(|word| word.start)
            .find(|start| *start < offset)
            .unwrap_or(0)
    }

    /// The word, the inline object, or the run of other characters at `offset`, which a double
    /// click selects.
    #[must_use]
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        let offset = self.clamp(offset..offset).start;
        if let Some(atom) = self.atom_around(offset).or_else(|| self.atom_after(offset)) {
            return atom;
        }
        let start = self
            .atoms()
            .filter(|atom| atom.end <= offset)
            .last()
            .map_or(0, |a| a.end);
        let end = self
            .atoms()
            .map(|a| a.start)
            .find(|at| *at > offset)
            .unwrap_or(self.len());
        let mut last = offset..offset;
        for (at, segment) in self.text[start..end].split_word_bound_indices() {
            last = start + at..start + at + segment.len();
            if last.contains(&offset) {
                break;
            }
        }
        last
    }
}
