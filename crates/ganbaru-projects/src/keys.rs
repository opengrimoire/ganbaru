//! Derived row keys for Projects rows identified by other rows, and creator keys of task history.
//!
//! Every device derives the same key from the same identity, so concurrent writes of one link, value, or preference
//! address one row. A task change event key instead commits to the person who records the change, see
//! [`change_event_key`].

use ganbaru_sync_contracts::{creator_key, derived_key};
use ring::rand::{SecureRandom, SystemRandom};

/// Prefix of priority keys, over the project and priority id.
pub const PRIORITY_KEY_PREFIX: &str = "project-priority";
/// Prefix of dependency keys, over the blocking and blocked task.
pub const DEPENDENCY_KEY_PREFIX: &str = "dependency";
/// Prefix of task tag link keys, over the task and tag.
pub const TASK_TAG_KEY_PREFIX: &str = "task-tag";
/// Prefix of task person keys, over the task, role, and person id.
pub const TASK_PERSON_KEY_PREFIX: &str = "task-person";
/// Prefix of project agent keys, over the project and agent participant id.
pub const PROJECT_AGENT_KEY_PREFIX: &str = "project-agent";
/// Prefix of custom field value keys, over the task and field.
pub const CUSTOM_FIELD_VALUE_KEY_PREFIX: &str = "custom-field-value";
/// Prefix of view preference keys, over the view and preference key.
pub const VIEW_PREFERENCE_KEY_PREFIX: &str = "view-preference";
/// Prefix of task event link keys, over the task and Calendar event.
pub const TASK_EVENT_KEY_PREFIX: &str = "task-event";
/// Prefix of task change event keys, which commit to the person who records the change.
pub const CHANGE_EVENT_KEY_PREFIX: &str = "task-change";
/// Random bytes in the unique part of a task change event key.
const CHANGE_EVENT_UNIQUE_BYTES: usize = 16;

fn key(prefix: &str, parts: &[&str]) -> Result<String, String> {
    derived_key(prefix, parts)
        .map(|key| key.as_str().to_string())
        .map_err(|error| format!("derive {prefix} key: {error}"))
}

/// A random version 4 UUID, the form the frontend gives new Projects rows.
pub(crate) fn new_row_id() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "secure random generator is unavailable".to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Key of a project priority.
pub fn priority_key(project_id: &str, priority_id: &str) -> Result<String, String> {
    key(PRIORITY_KEY_PREFIX, &[project_id, priority_id])
}

/// Key and id of a dependency between two tasks.
pub fn dependency_key(blocking_task_id: &str, blocked_task_id: &str) -> Result<String, String> {
    key(DEPENDENCY_KEY_PREFIX, &[blocking_task_id, blocked_task_id])
}

/// Key of a task tag link.
pub fn task_tag_key(task_id: &str, tag_id: &str) -> Result<String, String> {
    key(TASK_TAG_KEY_PREFIX, &[task_id, tag_id])
}

/// Key of a participant, a person or an agent, in `role` on a task.
pub fn task_person_key(task_id: &str, role: &str, participant_id: &str) -> Result<String, String> {
    key(TASK_PERSON_KEY_PREFIX, &[task_id, role, participant_id])
}

/// Key of an agent added to a project.
pub fn project_agent_key(project_id: &str, agent_id: &str) -> Result<String, String> {
    key(PROJECT_AGENT_KEY_PREFIX, &[project_id, agent_id])
}

/// Key of a custom field value.
pub fn custom_field_value_key(task_id: &str, field_id: &str) -> Result<String, String> {
    key(CUSTOM_FIELD_VALUE_KEY_PREFIX, &[task_id, field_id])
}

/// Key of a view preference.
pub fn view_preference_key(view_id: &str, preference_key: &str) -> Result<String, String> {
    key(VIEW_PREFERENCE_KEY_PREFIX, &[view_id, preference_key])
}

/// Key of a link between a task and a Calendar event.
pub fn task_event_key(task_id: &str, event_id: &str) -> Result<String, String> {
    key(TASK_EVENT_KEY_PREFIX, &[task_id, event_id])
}

/// A fresh key of a task change event recorded by the person with contact id `actor`.
///
/// The key commits to that person, so a shared space accepts its Create only from a writer of
/// the person. Without an actor (a vault with no person identity yet) the key is plain random
/// hex, which no shared space accepts; sharing the project adopts such rows first, see
/// [`crate::adopt_unattributed_activity`].
///
/// # Errors
///
/// Returns a message when the random generator fails or the key cannot be built.
pub fn change_event_key(actor: Option<&str>) -> Result<String, String> {
    let mut bytes = [0_u8; CHANGE_EVENT_UNIQUE_BYTES];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "secure random generator is unavailable".to_string())?;
    let unique: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    match actor {
        Some(actor) => creator_key(CHANGE_EVENT_KEY_PREFIX, actor, &unique)
            .map(|key| key.into_string())
            .map_err(|error| format!("mint {CHANGE_EVENT_KEY_PREFIX} key: {error}")),
        None => Ok(unique),
    }
}

/// The key a task change event under key `old_id` takes when the person with contact id
/// `actor` adopts it.
///
/// The unique part is the hex SHA-256 of `old_id`, so every device of the person that adopts the
/// same row mints the same key and their adoptions converge on one row.
///
/// # Errors
///
/// Returns a message when the key cannot be built.
pub fn adopted_change_event_key(actor: &str, old_id: &str) -> Result<String, String> {
    let digest = ring::digest::digest(&ring::digest::SHA256, old_id.as_bytes());
    let unique: String = digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    creator_key(CHANGE_EVENT_KEY_PREFIX, actor, &unique)
        .map(|key| key.into_string())
        .map_err(|error| format!("mint adopted {CHANGE_EVENT_KEY_PREFIX} key: {error}"))
}

#[cfg(test)]
mod tests {
    use ganbaru_sync::manifest::vault::{calendar, projects};

    #[test]
    fn key_prefixes_match_the_sync_manifest() {
        assert_eq!(super::PRIORITY_KEY_PREFIX, projects::PRIORITY_KEY_PREFIX);
        assert_eq!(
            super::DEPENDENCY_KEY_PREFIX,
            projects::DEPENDENCY_KEY_PREFIX
        );
        assert_eq!(super::TASK_TAG_KEY_PREFIX, projects::TASK_TAG_KEY_PREFIX);
        assert_eq!(
            super::TASK_PERSON_KEY_PREFIX,
            projects::TASK_PERSON_KEY_PREFIX
        );
        assert_eq!(
            super::PROJECT_AGENT_KEY_PREFIX,
            projects::PROJECT_AGENT_KEY_PREFIX
        );
        assert_eq!(
            super::CUSTOM_FIELD_VALUE_KEY_PREFIX,
            projects::CUSTOM_FIELD_VALUE_KEY_PREFIX
        );
        assert_eq!(
            super::VIEW_PREFERENCE_KEY_PREFIX,
            projects::VIEW_PREFERENCE_KEY_PREFIX
        );
        assert_eq!(
            super::TASK_EVENT_KEY_PREFIX,
            calendar::TASK_EVENT_KEY_PREFIX
        );
    }
}
