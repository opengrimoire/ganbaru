//! Keys of Chat participants: agents a person named and people.
//!
//! Sync admission and the Chat agent removal both read these, so a deletion one replica seals is
//! a deletion every replica accepts.

/// What the random id of an agent a person named starts with.
pub const NAMED_AGENT_KEY_PREFIX: &str = "agent:";
/// Lowercase hexadecimal digits after [`NAMED_AGENT_KEY_PREFIX`] in a named agent's id.
pub const NAMED_AGENT_KEY_DIGITS: usize = 32;
/// Table id of `chat_participants` in the sync manifest. Chat reads it to keep a participant's
/// sync capture in step with a change of the row key.
pub const PARTICIPANTS_SYNC_TABLE_ID: u16 = 352;
/// What the id of a person's participant starts with: the contact id of the person key.
pub const PERSON_PARTICIPANT_KEY_PREFIX: &str = "person:";
/// Characters of the key digest after [`PERSON_PARTICIPANT_KEY_PREFIX`] in a person's id.
pub const PERSON_PARTICIPANT_KEY_DIGITS: usize = 32;
/// The id of the participant that is the person who owns `public_key_text`, the base64url text of
/// a person public key, or `None` when the text is not a valid key. Every device derives the same
/// id from the same key, so the participant replicates under one identity.
pub fn person_participant_key(public_key_text: &str) -> Option<String> {
    ganbaru_contacts::PersonPublicKey::from_text(public_key_text)
        .ok()
        .map(|key| key.contact_id())
}

/// Whether `key` is the id of a person's participant: [`PERSON_PARTICIPANT_KEY_PREFIX`] followed
/// by [`PERSON_PARTICIPANT_KEY_DIGITS`] base64url characters, as `PersonPublicKey::contact_id`
/// writes it.
pub fn is_person_participant_key(key: &str) -> bool {
    key.strip_prefix(PERSON_PARTICIPANT_KEY_PREFIX)
        .is_some_and(|digest| {
            digest.len() == PERSON_PARTICIPANT_KEY_DIGITS
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

/// Whether `key` is the random id of an agent a person named: [`NAMED_AGENT_KEY_PREFIX`]
/// followed by [`NAMED_AGENT_KEY_DIGITS`] lowercase hexadecimal digits.
///
/// Only such an agent may be deleted. A person's participant id derives from their person key,
/// and a built-in agent's id is derived from its provider, so a device that detects the provider
/// again would recreate it under a key a published deletion keeps from coming back.
pub fn is_named_agent_key(key: &str) -> bool {
    key.strip_prefix(NAMED_AGENT_KEY_PREFIX)
        .is_some_and(|digits| {
            digits.len() == NAMED_AGENT_KEY_DIGITS
                && digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_random_agent_id_names_a_deletable_agent() {
        assert!(is_named_agent_key("agent:0123456789abcdef0123456789abcdef"));
        for key in [
            "participant:owner",
            "person:0123456789abcdef0123456789abcdef",
            "agent:0123456789ABCDEF0123456789ABCDEF",
            "agent:0123456789abcdef0123456789abcde",
            "agent:0123456789abcdef0123456789abcdef0",
            "agent:0123456789abcdef0123456789abcdeg",
            "agent-model:0123456789abcdef0123456789abcdef",
            "agent-catalog:0123456789abcdef0123456789abcdef",
            "agent:",
        ] {
            assert!(!is_named_agent_key(key), "{key}");
        }
    }

    #[test]
    fn only_a_contact_id_shaped_key_names_a_person() {
        assert!(is_person_participant_key(
            "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab"
        ));
        for key in [
            "participant:owner",
            "person:",
            "person:short",
            "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9AbC",
            "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9A+",
            "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9A=",
            "Person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab",
            "agent:0123456789abcdef0123456789abcdef",
        ] {
            assert!(!is_person_participant_key(key), "{key}");
        }
    }
}
