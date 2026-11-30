//! Organizational Chat row identifiers.
//!
//! Rows created on one device and replicated to others need ids that never collide across
//! devices, so random ids come from the operating system's secure generator instead of clocks or
//! counters. Rows whose identity is their content (a reply thread per root message, an input per
//! message) use derived ids, so every device that creates the row agrees on its id.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_sync_contracts::derived_key;
use std::fmt::Write as _;

/// Number of random bytes behind every random id.
const RANDOM_ID_BYTES: usize = 16;

/// Derived id prefix of a reply thread, keyed by its root conversation item id.
pub const REPLY_THREAD_ID_PREFIX: &str = "reply-thread";
/// Derived id prefix of a work assignment input, keyed by its message item id.
pub const ASSIGNMENT_INPUT_ID_PREFIX: &str = "assignment-input";
/// Derived id prefix of a work assignment, keyed by its triggering message, its agent, and
/// the assignment it follows when it has one.
pub const WORK_ASSIGNMENT_ID_PREFIX: &str = "work-assignment";
/// Derived id prefix of a scheduled message recurrence, keyed by its scheduled message id.
pub const SCHEDULED_RECURRENCE_ID_PREFIX: &str =
    ganbaru_sync_contracts::chat_recurrence::RECURRENCE_KEY_PREFIX;
/// Id prefix of a conversation item a person posts.
pub const CONVERSATION_ITEM_ID_PREFIX: &str = "conversation-item";
/// Id prefix of a message revision a person writes.
pub const MESSAGE_REVISION_ID_PREFIX: &str = "message-revision";
/// Id prefix of a mention reference in a message revision.
pub const MESSAGE_REFERENCE_ID_PREFIX: &str = "message-reference";
/// Id prefix of a conversation item an agent run posts, derived from its run event.
pub const ORGANIZATIONAL_ITEM_ID_PREFIX: &str = "organizational-item";
/// Id prefix of the revision of a conversation item an agent run posts.
pub const ORGANIZATIONAL_REVISION_ID_PREFIX: &str = "organizational-revision";
/// Derived id prefix of the command one occurrence of a repeating scheduled message posts
/// under, keyed by the scheduled request's command id and the occurrence key.
pub const SCHEDULED_OCCURRENCE_COMMAND_ID_PREFIX: &str = "scheduled-occurrence-command";

/// Returns `{prefix}:{32 lowercase hex}` built from 16 bytes of the operating system's secure
/// random generator.
///
/// # Errors
///
/// Returns a persistence error when the secure random generator is unavailable.
pub fn new_id(prefix: &str) -> ChatResult<String> {
    let mut bytes = [0_u8; RANDOM_ID_BYTES];
    ganbaru_atomic_files::fill_random(&mut bytes).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "The secure random generator is unavailable",
            true,
        )
    })?;
    let mut id = String::with_capacity(prefix.len() + 1 + RANDOM_ID_BYTES * 2);
    id.push_str(prefix);
    id.push(':');
    for byte in bytes {
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

/// Returns the id derived from `parts` under `prefix`, equal to
/// [`ganbaru_sync_contracts::derived_key`] for the same arguments.
///
/// # Errors
///
/// Returns a validation error when `prefix` is not a valid derived key prefix, `parts` is empty,
/// or a part contains a NUL character.
pub fn derived_id(prefix: &str, parts: &[&str]) -> ChatResult<String> {
    derived_key(prefix, parts)
        .map(|key| key.into_string())
        .map_err(|_| ChatError::validation("id", "The derived Chat id inputs are invalid"))
}

/// Returns a random id under `prefix` that commits to its creator `person_id`, see
/// [`ganbaru_sync_contracts::creator_key`]. Conversation items, message revisions, and mention
/// references take these ids, since a shared space accepts their create only from a writer of
/// the person the id names. The unique part is the random digits of [`new_id`].
///
/// # Errors
///
/// Returns a persistence error when the secure random generator is unavailable, or a validation
/// error when `prefix` is invalid.
pub fn new_creator_id(prefix: &str, person_id: &str) -> ChatResult<String> {
    let random = new_id(prefix)?;
    creator_id(prefix, person_id, unique_part(&random))
}

/// Returns the id derived from `parts` under `prefix` that commits to its creator `person_id`.
/// Every device of the person derives the same id, so a repeated create names the same row,
/// while another person's create of the same content names its own.
///
/// # Errors
///
/// Returns a validation error when `prefix` or `parts` are invalid.
pub fn derived_creator_id(prefix: &str, person_id: &str, parts: &[&str]) -> ChatResult<String> {
    let derived = derived_id(prefix, parts)?;
    creator_id(prefix, person_id, unique_part(&derived))
}

/// The `LIKE` pattern that matches the id [`derived_creator_id`] returns for `prefix` and
/// `parts` under any creator. Derived digits hold no `LIKE` wildcard, and a prefix holding `_`
/// is refused so the pattern matches only that prefix.
///
/// # Errors
///
/// Returns a validation error when `prefix` or `parts` are invalid or `prefix` holds `_`.
pub fn derived_creator_id_pattern(prefix: &str, parts: &[&str]) -> ChatResult<String> {
    if prefix.contains('_') {
        return Err(ChatError::validation(
            "id",
            "The Chat id prefix cannot form a pattern",
        ));
    }
    let derived = derived_id(prefix, parts)?;
    Ok(format!("{prefix}:%:{}", unique_part(&derived)))
}

/// Returns the id under `prefix` that commits to `person_id` with the unique part `unique`, as
/// when a requested id becomes the unique part of the key its row is stored under.
///
/// # Errors
///
/// Returns a validation error when `prefix` or `unique` are invalid or the id is too long.
pub fn creator_id(prefix: &str, person_id: &str, unique: &str) -> ChatResult<String> {
    ganbaru_sync_contracts::creator_key(prefix, person_id, unique)
        .map(|key| key.into_string())
        .map_err(|_| ChatError::validation("id", "The Chat creator id inputs are invalid"))
}

/// Returns `requested` when it already commits to `person_id`, and otherwise the id under
/// `prefix` that commits to `person_id` with the part of `requested` after its prefix as its
/// unique part, as when a client proposes the id of a row that roots a scope.
///
/// # Errors
///
/// Returns a validation error when `prefix` or `requested` are invalid or the id is too long.
pub fn creator_bound_id(prefix: &str, person_id: &str, requested: &str) -> ChatResult<String> {
    if ganbaru_sync_contracts::key_commits_to(requested, person_id) {
        return Ok(requested.to_string());
    }
    creator_id(prefix, person_id, unique_part(requested))
}

/// The digits after the prefix of an id from [`new_id`] or [`derived_id`].
fn unique_part(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, digits)| digits)
}

#[cfg(test)]
mod tests;
