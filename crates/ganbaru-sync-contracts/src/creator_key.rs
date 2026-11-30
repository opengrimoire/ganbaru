//! Row keys that commit to the person who creates the row.
//!
//! A creator-bound row, such as a comment or a Chat message, is created under a key of the form
//! `{prefix}:{tag}:{unique}`, where the tag is [`creator_tag`] of the creating person's id. A
//! replica accepts the create of such a row only from a writer of the person the key names, so
//! a create sealed by anyone else under a key another person minted is refused by its content
//! alone, whatever the operation saw and whatever clock it carries.

use crate::ids::{RowKey, hex};
use sha2::{Digest, Sha256};
use std::fmt;

/// Hexadecimal digits of [`creator_tag`]: 128 bits, so finding a second person whose tag
/// matches a given one costs a second preimage of SHA-256 truncated to that length.
pub const CREATOR_TAG_HEX_CHARS: usize = 32;

/// Domain separating creator tags from every other digest of a person id.
const CREATOR_TAG_DOMAIN: &[u8] = b"ganbaru creator tag v1";

/// The tag a creator-bound key carries for the person with contact id `person_id`: the first
/// [`CREATOR_TAG_HEX_CHARS`] lowercase hexadecimal digits of SHA-256 over the domain, a NUL,
/// and the id.
pub fn creator_tag(person_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CREATOR_TAG_DOMAIN);
    hasher.update([0u8]);
    hasher.update(person_id.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    hex(&digest[..CREATOR_TAG_HEX_CHARS / 2])
}

/// Why a creator-bound key could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatorKeyError {
    /// The prefix is empty or holds a character other than lowercase ASCII letters, digits,
    /// `_`, and `-`.
    Prefix,
    /// The unique part is empty or holds NUL.
    Unique,
    /// The key would exceed the row key bound.
    Length,
}

impl fmt::Display for CreatorKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Prefix => "creator key prefix must be lowercase ASCII, digits, '_', or '-'",
            Self::Unique => "creator key unique part must be non-empty and without NUL",
            Self::Length => "creator key exceeds the row key bound",
        })
    }
}

impl std::error::Error for CreatorKeyError {}

fn valid_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && prefix.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

/// The key `{prefix}:{tag}:{unique}` of a row the person with contact id `person_id` creates,
/// where `unique` is a random id or a digest of what identifies the row for that person.
pub fn creator_key(prefix: &str, person_id: &str, unique: &str) -> Result<RowKey, CreatorKeyError> {
    if !valid_prefix(prefix) {
        return Err(CreatorKeyError::Prefix);
    }
    if unique.is_empty() || unique.contains('\0') {
        return Err(CreatorKeyError::Unique);
    }
    RowKey::new(format!("{prefix}:{}:{unique}", creator_tag(person_id)))
        .map_err(|_| CreatorKeyError::Length)
}

/// Whether `key` has the creator-bound form and its tag is the one of the person with contact
/// id `person_id`.
pub fn key_commits_to(key: &str, person_id: &str) -> bool {
    key_creator_tag(key).is_some_and(|tag| tag == creator_tag(person_id))
}

/// The creator tag of a key of the creator-bound form, or `None` for any other key.
pub fn key_creator_tag(key: &str) -> Option<&str> {
    let (prefix, rest) = key.split_once(':')?;
    if !valid_prefix(prefix) {
        return None;
    }
    let (tag, unique) = rest.split_at_checked(CREATOR_TAG_HEX_CHARS)?;
    let unique = unique.strip_prefix(':')?;
    let hex_tag = tag
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    (hex_tag && !unique.is_empty()).then_some(tag)
}
