//! Structural scan of Yjs version 1 updates before `yrs` decodes them.
//!
//! The scan walks the same grammar `yrs` decodes, without allocating per declared count:
//! a client count, then per client a struct count, the client id, its starting clock, and its
//! structs, followed by the delete set as a client count and per client its id and clock ranges.
//! Varints are read strictly (minimal encoding, no bits beyond the target width), so every
//! accepted input decodes in `yrs` to exactly the counts and clocks checked here.

use std::collections::BTreeSet;

use yrs::Any;

use super::{TEXT_ROOT, TextError, TextLimits};

/// Largest client id `yrs` accepts: ids are 53 bits so they survive JavaScript numbers.
const MAX_CLIENT: u64 = (1 << 53) - 1;

/// Info byte of a garbage-collected range.
const GC: u8 = 0;
/// Info byte of a skipped range.
const SKIP: u8 = 10;
/// Info flag: the item names its left origin.
const HAS_ORIGIN: u8 = 0b1000_0000;
/// Info flag: the item names its right origin.
const HAS_RIGHT_ORIGIN: u8 = 0b0100_0000;
/// Info flag: the item is a map entry under a key.
const HAS_PARENT_SUB: u8 = 0b0010_0000;
/// Info bit no encoder sets.
const RESERVED: u8 = 0b0001_0000;
/// Info bits holding the content kind.
const CONTENT: u8 = 0b0000_1111;

const CONTENT_DELETED: u8 = 1;
const CONTENT_JSON: u8 = 2;
const CONTENT_BINARY: u8 = 3;
const CONTENT_STRING: u8 = 4;
const CONTENT_EMBED: u8 = 5;
const CONTENT_FORMAT: u8 = 6;
const CONTENT_TYPE: u8 = 7;
const CONTENT_ANY: u8 = 8;
const CONTENT_DOC: u8 = 9;

/// Parent info value naming a root type by its name.
const PARENT_ROOT: u64 = 1;

/// What a scanned update declares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateShape {
    /// Clients with structs.
    pub clients: usize,
    /// Structs across all clients.
    pub structs: usize,
    /// Clients in the delete set.
    pub delete_clients: usize,
    /// Clock ranges in the delete set.
    pub delete_ranges: usize,
}

impl UpdateShape {
    /// Structs and delete ranges together: the references whose integration can split an
    /// existing item.
    pub fn refs(&self) -> usize {
        self.structs.saturating_add(self.delete_ranges)
    }
}

/// The bounds one kind of input is scanned against.
struct Bounds {
    what: &'static str,
    bytes: usize,
    structs: usize,
    delete_ranges: usize,
    refs: usize,
}

/// Checks that `bytes` is one bounded text update with no trailing bytes.
pub fn check_update(bytes: &[u8], limits: &TextLimits) -> Result<UpdateShape, TextError> {
    let bounds = Bounds {
        what: "update",
        bytes: limits.max_update_bytes,
        structs: limits.max_update_structs,
        delete_ranges: limits.max_update_delete_ranges,
        refs: usize::MAX,
    };
    scan(bytes, &bounds, limits)
}

/// Checks that `bytes` is one bounded integrated document state.
pub fn check_state(bytes: &[u8], limits: &TextLimits) -> Result<UpdateShape, TextError> {
    let bounds = Bounds {
        what: "state",
        bytes: limits.max_state_bytes,
        structs: limits.max_state_structs,
        delete_ranges: limits.max_state_delete_ranges,
        refs: usize::MAX,
    };
    scan(bytes, &bounds, limits)
}

/// Checks that `bytes` is one bounded pending part of a document.
pub fn check_pending(bytes: &[u8], limits: &TextLimits) -> Result<UpdateShape, TextError> {
    let bounds = Bounds {
        what: "pending part",
        bytes: limits.max_pending_bytes,
        structs: limits.max_pending_refs,
        delete_ranges: limits.max_pending_refs,
        refs: limits.max_pending_refs,
    };
    scan(bytes, &bounds, limits)
}

fn scan(bytes: &[u8], bounds: &Bounds, limits: &TextLimits) -> Result<UpdateShape, TextError> {
    if bytes.len() > bounds.bytes {
        return Err(TextError::Oversized {
            what: bounds.what,
            len: bytes.len(),
            max: bounds.bytes,
        });
    }
    let mut reader = Reader { bytes, pos: 0 };
    let mut shape = UpdateShape {
        clients: reader.count("clients", limits.max_clients)?,
        ..UpdateShape::default()
    };
    let mut seen = BTreeSet::new();
    for _ in 0..shape.clients {
        let structs = reader.var_u32()?;
        shape.structs = bounded_sum(shape.structs, structs, "structs", bounds.structs)?;
        if !seen.insert(reader.client()?) {
            return Err(TextError::Malformed("client listed twice"));
        }
        let mut clock = reader.var_u32()?;
        for _ in 0..structs {
            let len = reader.block(limits)?;
            clock = clock
                .checked_add(len)
                .ok_or(TextError::Malformed("clock overflow"))?;
        }
    }
    shape.delete_clients = reader.count("delete clients", limits.max_clients)?;
    seen.clear();
    for _ in 0..shape.delete_clients {
        if !seen.insert(reader.client()?) {
            return Err(TextError::Malformed("delete client listed twice"));
        }
        let ranges = reader.var_u32()?;
        shape.delete_ranges = bounded_sum(
            shape.delete_ranges,
            ranges,
            "delete ranges",
            bounds.delete_ranges,
        )?;
        if shape.refs() > bounds.refs {
            return Err(TextError::TooMany {
                what: "structs and delete ranges",
                count: shape.refs(),
                max: bounds.refs,
            });
        }
        for _ in 0..ranges {
            let clock = reader.var_u32()?;
            let len = nonzero(reader.var_u32()?, "empty delete range")?;
            clock
                .checked_add(len)
                .ok_or(TextError::Malformed("delete range overflow"))?;
        }
    }
    if reader.pos == bytes.len() {
        Ok(shape)
    } else {
        Err(TextError::TrailingBytes)
    }
}

/// Adds a declared count to a running total, refusing a total above `max`.
fn bounded_sum(
    total: usize,
    count: u32,
    what: &'static str,
    max: usize,
) -> Result<usize, TextError> {
    let sum = usize::try_from(count)
        .ok()
        .and_then(|count| total.checked_add(count))
        .unwrap_or(usize::MAX);
    if sum > max {
        return Err(TextError::TooMany {
            what,
            count: sum,
            max,
        });
    }
    Ok(sum)
}

fn nonzero(len: u32, reason: &'static str) -> Result<u32, TextError> {
    if len == 0 {
        Err(TextError::Malformed(reason))
    } else {
        Ok(len)
    }
}

/// A cursor over update bytes that never reads past the end.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn u8(&mut self) -> Result<u8, TextError> {
        let byte = *self
            .bytes
            .get(self.pos)
            .ok_or(TextError::Malformed("truncated"))?;
        self.pos += 1;
        Ok(byte)
    }

    /// Reads a minimal unsigned LEB128 varint that fits 64 bits.
    fn var_u64(&mut self) -> Result<u64, TextError> {
        let mut value: u64 = 0;
        for index in 0..10 {
            let byte = self.u8()?;
            let part = u64::from(byte & 0x7f);
            if index == 9 && part > 1 {
                return Err(TextError::Malformed("varint above 64 bits"));
            }
            value |= part << (7 * index);
            if byte & 0x80 == 0 {
                if index > 0 && byte == 0 {
                    return Err(TextError::Malformed("overlong varint"));
                }
                return Ok(value);
            }
        }
        Err(TextError::Malformed("varint too long"))
    }

    fn var_u32(&mut self) -> Result<u32, TextError> {
        u32::try_from(self.var_u64()?).map_err(|_| TextError::Malformed("varint above 32 bits"))
    }

    fn count(&mut self, what: &'static str, max: usize) -> Result<usize, TextError> {
        bounded_sum(0, self.var_u32()?, what, max)
    }

    fn client(&mut self) -> Result<u64, TextError> {
        let client = self.var_u64()?;
        if client > MAX_CLIENT {
            return Err(TextError::Malformed("client id above 53 bits"));
        }
        Ok(client)
    }

    fn id(&mut self) -> Result<(), TextError> {
        self.client()?;
        self.var_u32()?;
        Ok(())
    }

    fn string(&mut self) -> Result<&'a str, TextError> {
        let len =
            usize::try_from(self.var_u32()?).map_err(|_| TextError::Malformed("string length"))?;
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(TextError::Malformed("truncated"))?;
        let bytes = &self.bytes[self.pos..end];
        self.pos = end;
        std::str::from_utf8(bytes).map_err(|_| TextError::Malformed("string is not UTF-8"))
    }

    /// Reads a formatting key or the JSON source of a value, bounded in size.
    fn bounded_string(&mut self, limits: &TextLimits) -> Result<&'a str, TextError> {
        let value = self.string()?;
        if value.len() > limits.max_value_bytes {
            return Err(TextError::Oversized {
                what: "embed or format value",
                len: value.len(),
                max: limits.max_value_bytes,
            });
        }
        Ok(value)
    }

    /// Reads an embed or formatting value.
    ///
    /// Values are JSON scalars (strings, numbers, booleans, or null) written exactly as `yrs`
    /// writes them back. `yrs` keeps an object in a hash map with per-instance key order and
    /// rewrites numbers in its own form, so admitting objects or non-canonical scalars would let
    /// equal documents encode to different bytes and let a state grow on re-encoding.
    fn value(&mut self, limits: &TextLimits) -> Result<(), TextError> {
        let source = self.bounded_string(limits)?;
        if source.starts_with(['{', '[']) {
            return Err(TextError::Unsupported("JSON object or array value"));
        }
        let value =
            Any::from_json(source).map_err(|_| TextError::Malformed("value is not JSON"))?;
        if matches!(value, Any::Map(_) | Any::Array(_)) {
            return Err(TextError::Unsupported("JSON object or array value"));
        }
        let mut canonical = String::with_capacity(source.len());
        value.to_json(&mut canonical);
        if canonical != source {
            return Err(TextError::Malformed("value is not in canonical JSON form"));
        }
        Ok(())
    }

    /// Reads one struct and returns the clock length it occupies.
    fn block(&mut self, limits: &TextLimits) -> Result<u32, TextError> {
        let info = self.u8()?;
        if info == GC || info == SKIP {
            return nonzero(self.var_u32()?, "empty range");
        }
        if info & RESERVED != 0 {
            return Err(TextError::Malformed("reserved info bit"));
        }
        let has_origin = info & HAS_ORIGIN != 0;
        let has_right_origin = info & HAS_RIGHT_ORIGIN != 0;
        if has_origin {
            self.id()?;
        }
        if has_right_origin {
            self.id()?;
        }
        if has_origin || has_right_origin {
            if info & HAS_PARENT_SUB != 0 {
                return Err(TextError::Malformed("parent key on an item with origins"));
            }
        } else {
            if self.var_u64()? != PARENT_ROOT {
                return Err(TextError::Unsupported("nested parent"));
            }
            if self.string()? != TEXT_ROOT {
                return Err(TextError::Unsupported("root other than the text root"));
            }
            if info & HAS_PARENT_SUB != 0 {
                return Err(TextError::Unsupported("map entry"));
            }
        }
        match info & CONTENT {
            CONTENT_DELETED => nonzero(self.var_u32()?, "empty deleted run"),
            CONTENT_STRING => {
                let units = self.string()?.encode_utf16().count();
                let units = u32::try_from(units).map_err(|_| TextError::Malformed("string"))?;
                nonzero(units, "empty string")
            }
            CONTENT_EMBED => {
                self.value(limits)?;
                Ok(1)
            }
            CONTENT_FORMAT => {
                self.bounded_string(limits)?;
                self.value(limits)?;
                Ok(1)
            }
            CONTENT_JSON => Err(TextError::Unsupported("JSON array content")),
            CONTENT_BINARY => Err(TextError::Unsupported("binary content")),
            CONTENT_TYPE => Err(TextError::Unsupported("nested type")),
            CONTENT_ANY => Err(TextError::Unsupported("array content")),
            CONTENT_DOC => Err(TextError::Unsupported("subdocument")),
            _ => Err(TextError::Malformed("unknown content kind")),
        }
    }
}
