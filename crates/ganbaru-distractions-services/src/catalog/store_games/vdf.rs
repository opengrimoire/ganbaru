//! Valve's text and binary key-value formats, reduced to finding values by key.

/// One string value of a text document, with the number of objects around it.
#[derive(Debug, PartialEq, Eq)]
pub struct TextValue {
    pub depth: usize,
    pub key: String,
    pub value: String,
}

/// Lists the string values of a text document in order. Reading stops at a malformed token.
pub fn text_values(text: &str) -> Vec<TextValue> {
    let mut values = Vec::new();
    let mut depth = 0usize;
    let mut key: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                key = None;
                depth += 1;
            }
            '}' => {
                key = None;
                depth = depth.saturating_sub(1);
            }
            '"' => {
                let mut token = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some('n') => token.push('\n'),
                            Some('t') => token.push('\t'),
                            Some(escaped) => token.push(escaped),
                            None => return values,
                        },
                        Some(ch) => token.push(ch),
                        None => return values,
                    }
                }
                match key.take() {
                    Some(key) => values.push(TextValue {
                        depth,
                        key,
                        value: token,
                    }),
                    None => key = Some(token),
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().find(|ch| *ch == '\n');
            }
            ch if ch.is_whitespace() => {}
            _ => return values,
        }
    }
    values
}

const OBJECT: u8 = 0x00;
const STRING: u8 = 0x01;
const INT32: u8 = 0x02;
const FLOAT32: u8 = 0x03;
const POINTER: u8 = 0x04;
const COLOR: u8 = 0x06;
const UINT64: u8 = 0x07;
const OBJECT_END: u8 = 0x08;
const INT64: u8 = 0x0a;

/// Finds the string at `object`/`key` one level below the root of a binary document whose keys
/// are positions in a separate string table.
pub fn binary_string(mut data: &[u8], object: u32, key: u32) -> Option<&[u8]> {
    let mut depth = 0usize;
    let mut in_object = false;
    loop {
        let (&kind, rest) = data.split_first()?;
        data = rest;
        if kind == OBJECT_END {
            depth = depth.checked_sub(1)?;
            in_object &= depth >= 2;
            if depth == 0 {
                return None;
            }
            continue;
        }
        let (found, rest) = data.split_first_chunk::<4>()?;
        let found = u32::from_le_bytes(*found);
        data = rest;
        match kind {
            OBJECT => {
                depth += 1;
                in_object |= depth == 2 && found == object;
            }
            STRING => {
                let end = data.iter().position(|byte| *byte == 0)?;
                if in_object && depth == 2 && found == key {
                    return Some(&data[..end]);
                }
                data = &data[end + 1..];
            }
            INT32 | FLOAT32 | POINTER | COLOR => data = data.get(4..)?,
            UINT64 | INT64 => data = data.get(8..)?,
            _ => return None,
        }
    }
}
