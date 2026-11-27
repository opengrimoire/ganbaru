//! Bounded decoding and merging of collaborative text documents.
//!
//! A text document is a Yjs document holding one root text named [`TEXT_ROOT`], exchanged as
//! Yjs version 1 updates and stored as one compacted version 1 state. Updates come from other
//! people, so every input passes a structural scan before `yrs` sees it. The scan accepts only
//! what plain and formatted text needs (GC and skip ranges, deleted runs, strings, embeds carried
//! as JSON, and formatting marks under the one named root), bounds byte size, client count,
//! struct count, delete ranges, and value sizes, and rejects clock overflow, client ids above 53
//! bits, overlong varints, duplicate clients, and trailing bytes.
//!
//! The scan exists because `yrs` decoding alone is not safe on hostile bytes: its `Any` decoding
//! recurses without a depth limit, so nested arrays overflow the stack and abort; its clock and
//! range arithmetic overflows (a panic in debug builds, silent wrapping in release); declared
//! counts drive fallible but real reservations; and it ignores trailing bytes. Merging then runs
//! in a scratch document inside `catch_unwind` as a backstop, and the merged state is bounded
//! again, pending structs included, before it is returned.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yrs::updates::decoder::{Decode, Decoder, DecoderV1};
use yrs::{Doc, GetString, ReadTxn, StateVector, Transact, Update};

use crate::apply::MAX_BYTES_PER_APPLY;

mod scan;

pub use scan::{UpdateShape, check_state, check_update};

#[cfg(test)]
mod tests;

/// Name of the one root text every document holds.
pub const TEXT_ROOT: &str = "text";

/// Client id of the scratch document a merge runs in. Merges never author content, so sharing
/// the id with an input's author is harmless: only that author's structs carry it.
const SCRATCH_CLIENT: u64 = 0;

/// Bounds for text updates and document states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLimits {
    /// Largest accepted update, in bytes.
    pub max_update_bytes: usize,
    /// Largest accepted document state, in bytes, before and after a merge.
    pub max_state_bytes: usize,
    /// Most updates merged in one call.
    pub max_updates: usize,
    /// Most clients one update or state may name in its structs or its delete set.
    pub max_clients: usize,
    /// Most structs one update or state may declare.
    pub max_structs: usize,
    /// Most delete ranges one update or state may declare.
    pub max_delete_ranges: usize,
    /// Largest embed or formatting value and formatting key, in bytes.
    pub max_value_bytes: usize,
    /// Most bytes one merge reads across the state and its updates.
    pub max_merge_bytes: usize,
    /// Most structs one merge decodes across the state and its updates, which bounds the
    /// memory of the scratch document.
    pub max_merge_structs: usize,
}

impl TextLimits {
    /// Limits for Notes block text: a block holds at most 256 KiB of rendered rich text, so an
    /// update converting a full block fits with room for formatting, and a state keeps space for
    /// the deleted-run structure of a long editing history.
    pub const STANDARD: Self = Self {
        max_update_bytes: 512 * 1024,
        max_state_bytes: 1024 * 1024,
        max_updates: 64,
        max_clients: 4096,
        max_structs: 65_536,
        max_delete_ranges: 65_536,
        max_value_bytes: 16 * 1024,
        max_merge_bytes: 4 * 1024 * 1024,
        max_merge_structs: 262_144,
    };
}

const _: () = assert!(TextLimits::STANDARD.max_update_bytes <= MAX_BYTES_PER_APPLY);

/// Why a text update or state was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// An input or the merged state is larger than its bound.
    Oversized {
        /// What was too large.
        what: &'static str,
        /// Its size in bytes.
        len: usize,
        /// The bound in bytes.
        max: usize,
    },
    /// An input declares more of something than its bound allows.
    TooMany {
        /// What was counted.
        what: &'static str,
        /// The declared or given count.
        count: usize,
        /// The bound.
        max: usize,
    },
    /// The bytes do not follow the version 1 update format.
    Malformed(&'static str),
    /// The bytes are well formed but hold something a text document never contains.
    Unsupported(&'static str),
    /// Bytes remain after a complete update.
    TrailingBytes,
    /// `yrs` refused an input that passed the scan.
    Rejected(String),
    /// `yrs` panicked while merging an input that passed the scan.
    Panicked,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oversized { what, len, max } => {
                write!(f, "text {what} is {len} bytes, above the bound of {max}")
            }
            Self::TooMany { what, count, max } => {
                write!(
                    f,
                    "text update declares {count} {what}, above the bound of {max}"
                )
            }
            Self::Malformed(reason) => write!(f, "malformed text update: {reason}"),
            Self::Unsupported(reason) => write!(f, "unsupported text content: {reason}"),
            Self::TrailingBytes => f.write_str("text update has trailing bytes"),
            Self::Rejected(reason) => write!(f, "text update refused by the CRDT: {reason}"),
            Self::Panicked => f.write_str("text merge panicked"),
        }
    }
}

impl std::error::Error for TextError {}

/// The result of merging updates into a document state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The merged document state, a version 1 update that passes [`check_state`].
    pub state: Vec<u8>,
    /// The root text without formatting or embeds.
    pub plain: String,
    /// Whether the state holds structs or deletions whose dependencies are still missing. They
    /// stay in [`Merged::state`] and integrate once a later merge supplies the dependencies.
    pub pending: bool,
}

/// Merges `updates` into `state` and returns the new state.
///
/// `state` is a previous [`Merged::state`] or empty for a new document. Every input is checked
/// against `limits` before decoding, the merge runs in a scratch document, and the merged state
/// must fit `limits.max_state_bytes`. The inputs together must fit `limits.max_merge_bytes` and
/// `limits.max_merge_structs`. Merging is commutative and idempotent: the same set of
/// updates gives the same rendered text in any order.
pub fn merge(state: &[u8], updates: &[&[u8]], limits: &TextLimits) -> Result<Merged, TextError> {
    if updates.len() > limits.max_updates {
        return Err(TextError::TooMany {
            what: "updates",
            count: updates.len(),
            max: limits.max_updates,
        });
    }
    let mut bytes = state.len();
    let mut structs = 0;
    if !state.is_empty() {
        structs = check_state(state, limits)?.structs;
    }
    for update in updates {
        let shape = check_update(update, limits)?;
        bytes = bytes.saturating_add(update.len());
        structs = structs.saturating_add(shape.structs);
    }
    if bytes > limits.max_merge_bytes {
        return Err(TextError::Oversized {
            what: "merge input",
            len: bytes,
            max: limits.max_merge_bytes,
        });
    }
    if structs > limits.max_merge_structs {
        return Err(TextError::TooMany {
            what: "structs in one merge",
            count: structs,
            max: limits.max_merge_structs,
        });
    }
    let merged = catch_unwind(AssertUnwindSafe(|| merge_checked(state, updates)))
        .map_err(|_| TextError::Panicked)??;
    if merged.state.len() > limits.max_state_bytes {
        return Err(TextError::Oversized {
            what: "merged state",
            len: merged.state.len(),
            max: limits.max_state_bytes,
        });
    }
    check_state(&merged.state, limits)?;
    Ok(merged)
}

/// Applies already checked inputs to a scratch document and encodes the result.
fn merge_checked(state: &[u8], updates: &[&[u8]]) -> Result<Merged, TextError> {
    let doc = Doc::with_client_id(SCRATCH_CLIENT);
    let text = doc.get_or_insert_text(TEXT_ROOT);
    {
        let mut txn = doc.transact_mut();
        let inputs = (!state.is_empty()).then_some(state).into_iter();
        for bytes in inputs.chain(updates.iter().copied()) {
            txn.apply_update(decode(bytes)?)
                .map_err(|error| TextError::Rejected(error.to_string()))?;
        }
    }
    let txn = doc.transact();
    Ok(Merged {
        state: txn.encode_state_as_update_v1(&StateVector::default()),
        plain: text.get_string(&txn),
        pending: txn.has_missing_updates(),
    })
}

/// Decodes one checked update, refusing bytes left after it.
fn decode(bytes: &[u8]) -> Result<Update, TextError> {
    let mut decoder = DecoderV1::from(bytes);
    let update =
        Update::decode(&mut decoder).map_err(|error| TextError::Rejected(error.to_string()))?;
    let rest = decoder
        .read_to_end()
        .map_err(|error| TextError::Rejected(error.to_string()))?;
    if rest.is_empty() {
        Ok(update)
    } else {
        Err(TextError::TrailingBytes)
    }
}
