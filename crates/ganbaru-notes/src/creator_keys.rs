//! Row keys of Notes comment threads, comments, and suggestions, which commit to the person who
//! creates the row.
//!
//! A shared space accepts the create of such a row only from a writer of the person its key
//! names, so another member cannot plant a row under a key the creator will later use. Keys are
//! minted in every vault, shared or not, so sharing a page later restates its discussion rows
//! as written. The unique part is a UUID: the frontend's request id for comments and
//! suggestions, and a fresh one for threads and copies.

use ganbaru_sync_contracts::{creator_key, key_creator_tag};

/// Key prefix of `notes_comment_threads` rows.
pub const THREAD_KEY_PREFIX: &str = "notes-thread";
/// Key prefix of `notes_comments` rows.
pub const COMMENT_KEY_PREFIX: &str = "notes-comment";
/// Key prefix of `notes_suggestions` rows.
pub const SUGGESTION_KEY_PREFIX: &str = "notes-suggestion";

/// The key of a row with `prefix`, created by `person_id`, whose unique part is `unique`.
pub fn mint(prefix: &str, person_id: &str, unique: &str) -> Result<String, String> {
    creator_key(prefix, person_id, unique)
        .map(|key| key.as_str().to_string())
        .map_err(|error| format!("mint notes {prefix} key: {error}"))
}

/// Refuses `value` unless it is a key that commits to some creator, naming `field` in the
/// error. Imported and replicated rows keep their keys, so the check does not ask whose.
pub fn require_creator_key(value: &str, field: &str) -> Result<(), String> {
    if key_creator_tag(value).is_some() {
        Ok(())
    } else {
        Err(format!("{field} must be a creator key"))
    }
}
