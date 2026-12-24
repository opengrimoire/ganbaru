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

/// What the id of an agent a person published into shared spaces starts with.
pub const PUBLISHED_AGENT_KEY_PREFIX: &str = "agent-of:";
/// Lowercase hexadecimal digits that follow the owner's digest in a published agent's id.
pub const PUBLISHED_AGENT_KEY_DIGITS: usize = 32;

/// Most agents one person publishes into one space, so a member cannot fill every other
/// member's directory.
pub const MAX_PUBLISHED_AGENTS_PER_PERSON: i64 = 8;

/// SQL condition that holds when the `collaboration_space_agents` row under the SQL alias `alias` is
/// one of the first [`MAX_PUBLISHED_AGENTS_PER_PERSON`] its person published in its space,
/// ordered by agent id. A row past the cap, which only a client that skips the publish command
/// writes, counts as unpublished on every device whatever order the rows arrived in.
pub fn published_agent_within_cap_sql(alias: &'static str) -> String {
    format!(
        "(SELECT count(*) FROM collaboration_space_agents earlier
          WHERE earlier.space_id = {alias}.space_id AND earlier.person_id = {alias}.person_id
            AND earlier.agent_id < {alias}.agent_id) < {MAX_PUBLISHED_AGENTS_PER_PERSON}"
    )
}

/// The id under which the person `person_id` publishes their agent `local_agent_id` into shared
/// spaces, or `None` when `person_id` is not a person's participant id or `local_agent_id` is
/// empty.
///
/// The id is [`PUBLISHED_AGENT_KEY_PREFIX`], the owner's key digest, a colon, and
/// [`PUBLISHED_AGENT_KEY_DIGITS`] hexadecimal digits of a SHA-256 over both ids. It names its
/// owner, so sync admission binds every row that names the agent to the person whose devices
/// wrote it, and every device of the owner derives the same id from the same local agent.
pub fn published_agent_key(person_id: &str, local_agent_id: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    if !is_person_participant_key(person_id) || local_agent_id.is_empty() {
        return None;
    }
    let digest = person_id.strip_prefix(PERSON_PARTICIPANT_KEY_PREFIX)?;
    let mut hash = Sha256::new();
    hash.update(PUBLISHED_AGENT_KEY_PREFIX.as_bytes());
    hash.update([0]);
    hash.update(person_id.as_bytes());
    hash.update([0]);
    hash.update(local_agent_id.as_bytes());
    let hex: String = hash.finalize()[..PUBLISHED_AGENT_KEY_DIGITS / 2]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(format!("{PUBLISHED_AGENT_KEY_PREFIX}{digest}:{hex}"))
}

/// The participant id of the person who owns the published agent `key`, or `None` when `key` is
/// not a published agent's id as [`published_agent_key`] writes it.
pub fn published_agent_owner(key: &str) -> Option<String> {
    let rest = key.strip_prefix(PUBLISHED_AGENT_KEY_PREFIX)?;
    let (digest, hex) = rest.split_once(':')?;
    let owner = format!("{PERSON_PARTICIPANT_KEY_PREFIX}{digest}");
    let hex_ok = hex.len() == PUBLISHED_AGENT_KEY_DIGITS
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    (hex_ok && is_person_participant_key(&owner)).then_some(owner)
}

/// The person a participant id answers for: a person's own id, or the owner of a published
/// agent. Any other id, a local or built-in agent among them, answers for no one.
pub fn participant_person(key: &str) -> Option<String> {
    if is_person_participant_key(key) {
        Some(key.to_string())
    } else {
        published_agent_owner(key)
    }
}

/// Derived key prefix of the participant id of a built-in model line agent, see
/// `ganbaru_chat::conversion::line_agent_id`.
pub const LINE_AGENT_KEY_PREFIX: &str = "agent-model";
/// Derived key prefix of the participant id of the agent of one catalog model, see
/// `ganbaru_chat::conversion::catalog_agent_id`.
pub const CATALOG_AGENT_KEY_PREFIX: &str = "agent-catalog";

/// Whether `key` has the shape of an agent's participant id: an agent a person named, a built-in
/// line or catalog agent, whose ids are derived keys under [`LINE_AGENT_KEY_PREFIX`] and
/// [`CATALOG_AGENT_KEY_PREFIX`], or an agent published into shared spaces.
pub fn is_agent_participant_key(key: &str) -> bool {
    let derived = [LINE_AGENT_KEY_PREFIX, CATALOG_AGENT_KEY_PREFIX]
        .iter()
        .any(|prefix| {
            key.strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix(':'))
                .is_some_and(|digits| {
                    digits.len() == NAMED_AGENT_KEY_DIGITS
                        && digits
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
        });
    derived || is_named_agent_key(key) || published_agent_owner(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_agent_id_is_an_agent_and_nothing_else_is() {
        let published = published_agent_key(PERSON, "agent-model:codex").unwrap();
        for key in [
            "agent:0123456789abcdef0123456789abcdef",
            "agent-model:0123456789abcdef0123456789abcdef",
            "agent-catalog:0123456789abcdef0123456789abcdef",
            published.as_str(),
        ] {
            assert!(is_agent_participant_key(key), "{key}");
        }
        for key in [
            PERSON,
            "participant:someone",
            "agent-model:codex",
            "agent-model:0123456789ABCDEF0123456789ABCDEF",
            "agent-catalog:0123456789abcdef0123456789abcde",
            "agent-other:0123456789abcdef0123456789abcdef",
            "agent-model0123456789abcdef0123456789abcdef",
            "",
        ] {
            assert!(!is_agent_participant_key(key), "{key}");
        }
    }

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

    const PERSON: &str = "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab";
    const OTHER: &str = "person:ZyX-_9ZyX-_9ZyX-_9ZyX-_9ZyX-_9Zy";

    #[test]
    fn a_published_agent_id_names_its_owner_and_is_the_same_on_every_device() {
        let key = published_agent_key(PERSON, "agent:0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(
            published_agent_key(PERSON, "agent:0123456789abcdef0123456789abcdef"),
            Some(key.clone())
        );
        assert!(key.len() <= 128);
        assert_eq!(published_agent_owner(&key).as_deref(), Some(PERSON));
        assert_eq!(participant_person(&key).as_deref(), Some(PERSON));
        assert_eq!(participant_person(PERSON).as_deref(), Some(PERSON));
        let other = published_agent_key(OTHER, "agent:0123456789abcdef0123456789abcdef").unwrap();
        assert_ne!(other, key);
        assert_eq!(published_agent_owner(&other).as_deref(), Some(OTHER));
        let built_in = published_agent_key(PERSON, "agent-model:codex").unwrap();
        assert_ne!(built_in, key);
        assert_eq!(published_agent_key("agent:0123", "agent-model:codex"), None);
        assert_eq!(published_agent_key(PERSON, ""), None);
    }

    #[test]
    fn a_malformed_published_agent_id_answers_for_no_one() {
        let key = published_agent_key(PERSON, "agent-model:codex").unwrap();
        let digits = key.rsplit(':').next().unwrap().to_string();
        for bad in [
            format!("{key}0"),
            key[..key.len() - 1].to_string(),
            key.replace(&digits, &digits.to_uppercase()),
            format!("agent-of:short:{digits}"),
            format!("agent-of:{}:{digits}:", &PERSON[7..]),
            format!("agent-of:{}", &PERSON[7..]),
            format!("agent:{}:{digits}", &PERSON[7..]),
            "agent-of:".to_string(),
        ] {
            assert_eq!(published_agent_owner(&bad), None, "{bad}");
        }
        for key in [
            "agent:0123456789abcdef0123456789abcdef",
            "agent-model:0123456789abcdef0123456789abcdef",
            "agent-catalog:0123456789abcdef0123456789abcdef",
            "participant:owner",
        ] {
            assert_eq!(participant_person(key), None, "{key}");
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
