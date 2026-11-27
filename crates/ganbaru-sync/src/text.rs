//! Bounded decoding and merging of collaborative text documents.
//!
//! A text document is a Yjs document holding one root text named [`TEXT_ROOT`], exchanged as
//! Yjs version 1 updates and stored as two version 1 updates: the integrated state and the
//! pending part whose dependencies have not arrived. Updates come from other people, so every
//! input passes a structural scan before `yrs` sees it. The scan accepts only what plain and
//! formatted text needs (GC and skip ranges, deleted runs, strings, embeds and formatting marks
//! carrying canonical JSON scalars, all under the one named root), bounds byte size, client
//! count, struct count, delete ranges, and value sizes, and rejects clock overflow, client ids
//! above 53 bits, overlong varints, duplicate clients, and trailing bytes.
//!
//! The scan exists because `yrs` decoding alone is not safe on hostile bytes: its `Any` decoding
//! recurses without a depth limit, so nested arrays overflow the stack and abort; its clock and
//! range arithmetic overflows (a panic in debug builds, silent wrapping in release); declared
//! counts drive fallible but real reservations; and it ignores trailing bytes.
//!
//! Integration cost is bounded separately. Every struct and every delete range of an incoming
//! update or of the pending part can split an existing item, and a split walks and copies that
//! item's text, so a merge bounds its references, and those references times its input bytes.
//! The integrated state adds no splits: its blocks are already split wherever its own origins
//! and deletions point, which is why the pending part is stored apart from it. Every struct,
//! the state's included since a merge integrates the state again, can scan past the items
//! inserted concurrently at its position, so the merge bounds the square of the structs it
//! integrates, and a state within its bounds always reloads. Merging runs in a
//! scratch document inside `catch_unwind` as a backstop, and both merged parts are bounded
//! again before they are returned.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yrs::updates::decoder::{Decode, Decoder, DecoderV1};
use yrs::updates::encoder::{Encode, EncoderV1};
use yrs::{Doc, GetString, ReadTxn, StateVector, Transact, Update};

use crate::apply::MAX_BYTES_PER_APPLY;

mod scan;

pub use scan::{UpdateShape, check_pending, check_state, check_update};

#[cfg(test)]
mod tests;

// The merge relies on unwinding to contain a `yrs` panic; aborting would take the process down.
#[cfg(panic = "abort")]
compile_error!("ganbaru-sync text merging requires the unwind panic strategy");

/// Name of the one root text every document holds.
pub const TEXT_ROOT: &str = "text";

/// Client id of the scratch document a merge runs in. Merges never author content, so sharing
/// the id with an input's author is harmless: only that author's structs carry it.
const SCRATCH_CLIENT: u64 = 0;

/// Bounds for text updates, stored documents, and merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLimits {
    /// Largest accepted update, in bytes.
    pub max_update_bytes: usize,
    /// Most structs one update may declare.
    pub max_update_structs: usize,
    /// Most delete ranges one update may declare.
    pub max_update_delete_ranges: usize,
    /// Largest integrated state, in bytes.
    pub max_state_bytes: usize,
    /// Most structs an integrated state may hold.
    pub max_state_structs: usize,
    /// Most delete ranges an integrated state may hold.
    pub max_state_delete_ranges: usize,
    /// Largest pending part, in bytes.
    pub max_pending_bytes: usize,
    /// Most structs and delete ranges together the pending part may hold.
    pub max_pending_refs: usize,
    /// Most clients any one input may name in its structs or its delete set.
    pub max_clients: usize,
    /// Largest embed or formatting value and formatting key, in bytes.
    pub max_value_bytes: usize,
    /// Most updates merged in one call.
    pub max_updates: usize,
    /// Most bytes one merge reads across the stored parts and the updates.
    pub max_merge_bytes: usize,
    /// Most structs and delete ranges together one merge integrates from the pending part and
    /// the updates, which bounds how many existing items the merge can split.
    pub max_merge_refs: usize,
    /// Most conflict scan steps one merge may need, estimated as the square of the structs it
    /// integrates: the stored state's structs plus its references. Items inserted concurrently
    /// at one position are ordered by scanning one another, so each integrated struct can step
    /// over every struct integrated before it, the state's own structs included.
    pub max_merge_scan_steps: usize,
    /// Most bytes one merge may walk while splitting items, estimated as its references times
    /// its input bytes. A split walks the item's text to the split point and copies both
    /// halves, so a reference can cost the length of the longest item once.
    pub max_merge_split_bytes: usize,
}

impl TextLimits {
    /// Limits for Notes block text. A block holds at most 256 KiB of rendered rich text, so an
    /// update converting a full block fits, and the state keeps room for the deleted-run
    /// structure of a long editing history. Updates are small next to the stored budgets: an
    /// edit saved from a diff names a few structs, and one maximal update never fills a state.
    /// The work budgets keep the worst merge, a conflict scan at about 100 ns per step or a
    /// split walk at about 1 ns per byte, within the time `text_merge_worst_case_*` tests
    /// assert. The state struct bound follows from the scan budget: a full state reloads and
    /// still admits an update of the most structs. Against a state near its bounds the budgets
    /// admit fewer references per merge than one update may carry, so a caller merges larger
    /// backlogs in smaller batches.
    pub const STANDARD: Self = Self {
        max_update_bytes: 512 * 1024,
        max_update_structs: 1024,
        max_update_delete_ranges: 1024,
        max_state_bytes: 1024 * 1024,
        max_state_structs: 4096,
        max_state_delete_ranges: 65_536,
        max_pending_bytes: 1024 * 1024,
        max_pending_refs: 4096,
        max_clients: 4096,
        max_value_bytes: 16 * 1024,
        max_updates: 64,
        max_merge_bytes: 4 * 1024 * 1024,
        max_merge_refs: 8192,
        max_merge_scan_steps: 1 << 25,
        max_merge_split_bytes: 1 << 30,
    };
}

const _: () = {
    let limits = TextLimits::STANDARD;
    assert!(limits.max_update_bytes <= MAX_BYTES_PER_APPLY);
    assert!(limits.max_update_bytes < limits.max_state_bytes);
    assert!(limits.max_update_structs < limits.max_state_structs);
    assert!(limits.max_update_delete_ranges < limits.max_state_delete_ranges);
    // The reference and byte bounds never refuse a maximal update next to full stored parts;
    // the work budgets may, and the caller then merges in smaller batches.
    assert!(
        limits.max_update_structs + limits.max_update_delete_ranges + limits.max_pending_refs
            <= limits.max_merge_refs
    );
    assert!(
        limits.max_state_bytes + limits.max_pending_bytes + limits.max_update_bytes
            <= limits.max_merge_bytes
    );
    // A full state always reloads and admits an update of the most structs.
    let reload = limits.max_state_structs + limits.max_update_structs;
    assert!(reload * reload <= limits.max_merge_scan_steps);
    // One maximal update always merges into a new document.
    let update_refs = limits.max_update_structs + limits.max_update_delete_ranges;
    assert!(update_refs * update_refs <= limits.max_merge_scan_steps);
    assert!(update_refs * limits.max_update_bytes <= limits.max_merge_split_bytes);
};

/// Why one input or merged part was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// An input or a merged part is larger than its bound.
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
    /// `yrs` panicked while merging inputs that passed the scan.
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
                    "text input declares {count} {what}, above the bound of {max}"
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

/// Why a merge failed, classified by what the failure says about the operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// An update is invalid on its own bytes: malformed, unsupported, or over a per-update
    /// limit. Every replica reaches the same verdict for the same bytes, so this is the only
    /// failure that may hold the operation carrying the update invalid.
    Operation {
        /// Position of the update in the merged slice.
        index: usize,
        /// What is wrong with it.
        error: TextError,
    },
    /// The stored state or pending part fails its scan. This is local data damage, not a fault
    /// of any operation.
    Stored(TextError),
    /// The merge would exceed a budget, or `yrs` refused or panicked on inputs that each passed
    /// the scan. The outcome depends on what else is merged, on batching, and on delivery
    /// order, so it never invalidates an operation; a caller must decide it from the full set
    /// of operations, the same way on every replica.
    Budget(TextError),
}

impl MergeError {
    /// Position of the update this failure holds invalid, if it is an operation fault.
    pub fn invalid_update(&self) -> Option<usize> {
        match self {
            Self::Operation { index, .. } => Some(*index),
            Self::Stored(_) | Self::Budget(_) => None,
        }
    }

    /// The underlying refusal.
    pub fn error(&self) -> &TextError {
        match self {
            Self::Operation { error, .. } | Self::Stored(error) | Self::Budget(error) => error,
        }
    }
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operation { index, error } => {
                write!(f, "text update {index} is invalid: {error}")
            }
            Self::Stored(error) => write!(f, "stored text document is damaged: {error}"),
            Self::Budget(error) => write!(f, "text merge is over budget: {error}"),
        }
    }
}

impl std::error::Error for MergeError {}

/// A stored text document: the integrated state and the pending part.
///
/// Both are byte strings a previous [`merge`] returned, or empty for a new document. The bytes
/// are a deterministic encoding of the document but are not compared or hashed as an identity;
/// equality of documents is equality of what they render.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stored<'a> {
    /// The integrated state, a version 1 update that passes [`check_state`].
    pub state: &'a [u8],
    /// Structs and deletions waiting for dependencies, a version 1 update that passes
    /// [`check_pending`], or empty when nothing waits.
    pub pending: &'a [u8],
}

/// The result of merging updates into a stored document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The integrated state.
    pub state: Vec<u8>,
    /// Structs and deletions whose dependencies are still missing, empty when nothing waits.
    /// They integrate once a later merge supplies the dependencies.
    pub pending: Vec<u8>,
    /// The root text without formatting or embeds.
    pub plain: String,
}

impl Merged {
    /// The stored form to pass to the next merge.
    pub fn stored(&self) -> Stored<'_> {
        Stored {
            state: &self.state,
            pending: &self.pending,
        }
    }

    /// Whether anything waits for missing dependencies.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// Merges `updates` into `stored` and returns the new document.
///
/// Each update is scanned on its own first, so an [`MergeError::Operation`] depends only on that
/// update's bytes. The stored parts are scanned next ([`MergeError::Stored`]). The merge then
/// checks its batch budgets (update count, total bytes, total references, and conflict scan
/// scan and split work), runs in a
/// scratch document, and bounds both merged parts; each of these is a [`MergeError::Budget`].
/// Merging is commutative and idempotent for the rendered text: the same set of updates gives
/// the same text in any order.
pub fn merge(
    stored: Stored<'_>,
    updates: &[&[u8]],
    limits: &TextLimits,
) -> Result<Merged, MergeError> {
    let mut refs = 0usize;
    let mut bytes = 0usize;
    for (index, update) in updates.iter().enumerate() {
        let shape =
            check_update(update, limits).map_err(|error| MergeError::Operation { index, error })?;
        refs = refs.saturating_add(shape.refs());
        bytes = bytes.saturating_add(update.len());
    }
    let mut state_structs = 0usize;
    if !stored.state.is_empty() {
        state_structs = check_state(stored.state, limits)
            .map_err(MergeError::Stored)?
            .structs;
    }
    if !stored.pending.is_empty() {
        let shape = check_pending(stored.pending, limits).map_err(MergeError::Stored)?;
        refs = refs.saturating_add(shape.refs());
    }
    bytes = bytes
        .saturating_add(stored.state.len())
        .saturating_add(stored.pending.len());
    check_budget(updates.len(), bytes, refs, state_structs, limits).map_err(MergeError::Budget)?;
    let merged = catch_unwind(AssertUnwindSafe(|| merge_checked(stored, updates)))
        .map_err(|_| MergeError::Budget(TextError::Panicked))??;
    check_state(&merged.state, limits).map_err(MergeError::Budget)?;
    if merged.has_pending() {
        check_pending(&merged.pending, limits).map_err(MergeError::Budget)?;
    }
    Ok(merged)
}

/// Checks the batch budgets of one merge.
fn check_budget(
    updates: usize,
    bytes: usize,
    refs: usize,
    state_structs: usize,
    limits: &TextLimits,
) -> Result<(), TextError> {
    if updates > limits.max_updates {
        return Err(TextError::TooMany {
            what: "updates in one merge",
            count: updates,
            max: limits.max_updates,
        });
    }
    if bytes > limits.max_merge_bytes {
        return Err(TextError::Oversized {
            what: "merge input",
            len: bytes,
            max: limits.max_merge_bytes,
        });
    }
    if refs > limits.max_merge_refs {
        return Err(TextError::TooMany {
            what: "structs and delete ranges in one merge",
            count: refs,
            max: limits.max_merge_refs,
        });
    }
    let integrated = state_structs.saturating_add(refs);
    let work = integrated.saturating_mul(integrated);
    if work > limits.max_merge_scan_steps {
        return Err(TextError::TooMany {
            what: "conflict scan steps in one merge",
            count: work,
            max: limits.max_merge_scan_steps,
        });
    }
    let walk = refs.saturating_mul(bytes);
    if walk > limits.max_merge_split_bytes {
        return Err(TextError::TooMany {
            what: "split walk bytes in one merge",
            count: walk,
            max: limits.max_merge_split_bytes,
        });
    }
    Ok(())
}

/// Applies already checked inputs to a scratch document and encodes the result.
fn merge_checked(stored: Stored<'_>, updates: &[&[u8]]) -> Result<Merged, MergeError> {
    let doc = Doc::with_client_id(SCRATCH_CLIENT);
    let text = doc.get_or_insert_text(TEXT_ROOT);
    {
        let mut txn = doc.transact_mut();
        for part in [stored.state, stored.pending] {
            if !part.is_empty() {
                let update = decode(part).map_err(MergeError::Stored)?;
                apply(&mut txn, update)?;
            }
        }
        for (index, bytes) in updates.iter().enumerate() {
            let update = decode(bytes).map_err(|error| MergeError::Operation { index, error })?;
            apply(&mut txn, update)?;
        }
    }
    let txn = doc.transact();
    let mut encoder = EncoderV1::new();
    txn.encode_state_as_update(&StateVector::default(), &mut encoder);
    Ok(Merged {
        state: yrs::updates::encoder::Encoder::to_vec(encoder),
        pending: encode_pending(&txn)?,
        plain: text.get_string(&txn),
    })
}

/// Integrates one decoded input. A refusal can depend on what was integrated before, so it is
/// a budget fault rather than a fault of the input.
fn apply(txn: &mut yrs::TransactionMut<'_>, update: Update) -> Result<(), MergeError> {
    txn.apply_update(update)
        .map_err(|error| MergeError::Budget(TextError::Rejected(error.to_string())))
}

/// Encodes the pending structs and the pending delete set as one update, or nothing.
fn encode_pending(txn: &yrs::Transaction<'_>) -> Result<Vec<u8>, MergeError> {
    let store = txn.store();
    let mut parts = Vec::new();
    if let Some(pending) = store.pending_update() {
        parts.push(pending.update.encode_v1());
    }
    if let Some(deletes) = store.pending_ds() {
        // An update with no structs followed by the delete set.
        let mut part = vec![0];
        part.extend(deletes.encode_v1());
        parts.push(part);
    }
    match parts.len() {
        0 => Ok(Vec::new()),
        1 => Ok(parts.remove(0)),
        _ => yrs::merge_updates_v1(&parts)
            .map_err(|error| MergeError::Budget(TextError::Rejected(error.to_string()))),
    }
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
