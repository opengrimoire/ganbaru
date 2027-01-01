//! Conversion between byte offsets and the UTF-16 offsets of platform text input.
//!
//! Everything else in this crate uses bytes. An offset past the end becomes the end, and an offset
//! inside a character becomes the start of that character.

use std::ops::Range;

/// The UTF-16 offset of a byte offset.
#[must_use]
pub fn from_byte(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    text[..offset].chars().map(char::len_utf16).sum()
}

/// The byte offset of a UTF-16 offset.
#[must_use]
pub fn to_byte(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (at, character) in text.char_indices() {
        units += character.len_utf16();
        if units > offset {
            return at;
        }
    }
    text.len()
}

/// The UTF-16 range of a byte range.
#[must_use]
pub fn range_from_bytes(text: &str, range: &Range<usize>) -> Range<usize> {
    from_byte(text, range.start)..from_byte(text, range.end)
}

/// The byte range of a UTF-16 range.
#[must_use]
pub fn range_to_bytes(text: &str, range: &Range<usize>) -> Range<usize> {
    to_byte(text, range.start)..to_byte(text, range.end)
}

/// The length of the text in UTF-16 units.
#[must_use]
pub fn len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_both_ways_at_every_character() {
        let text = "a\u{301}é漢👩‍👩‍👧 שלום";
        for (byte, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(to_byte(text, from_byte(text, byte)), byte);
        }
        assert_eq!(len(text), text.encode_utf16().count());
    }

    #[test]
    fn moves_an_offset_inside_a_character_to_its_start() {
        assert_eq!(to_byte("a😀b", 2), 1);
        assert_eq!(from_byte("a😀b", 3), 1);
        assert_eq!(to_byte("a😀b", 99), 6);
    }
}
