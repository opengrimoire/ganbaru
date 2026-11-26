//! Collaboration adapter: value checks for `collaboration_records`, the member directory, and
//! the scope context, and the rank that orders concurrent record states.
//!
//! Records and states travel as lowercase hexadecimal text of encodings the collaboration crate
//! owns and decodes, bounded, before it trusts a row. This adapter checks what every replica can
//! check without that codec: the kind is known, both values are canonical hex within their
//! bounds, and a state carries its rank byte.

use ganbaru_sync_contracts::bounds::{
    MAX_COLLABORATION_RECORD_BYTES, MAX_COLLABORATION_STATE_BYTES, MAX_SCOPE_CONTEXT_TITLE_CHARS,
};
use ganbaru_sync_contracts::chat_agents::{
    PERSON_PARTICIPANT_KEY_DIGITS, PUBLISHED_AGENT_KEY_DIGITS, PUBLISHED_AGENT_KEY_PREFIX,
    published_agent_owner,
};
use ganbaru_sync_contracts::{Field, GroupId, TableId, Value};

use ganbaru_contacts::validate_display_text;

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::domains::enrollment::decode_hex;
use crate::manifest::vault::collaboration::{
    ADAPTER, AGENTS_TABLE, MEMBERS_TABLE, RECORDS_TABLE, SCOPE_CONTEXT_TABLE, agent_group,
    context_group, group, member_group,
};

/// Checks a member directory row: the name must pass the display text checks every client applies
/// before it shows another person's name, so a name that could not be shown never replicates.
fn validate_member(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != member_group::PROFILE {
        return Ok(());
    }
    let [Field::Text(name), Field::Integer(_)] = value.fields() else {
        return Err(AdapterError("member profile"));
    };
    validate_display_text(name, 4 * MAX_MEMBER_NAME_CHARS)
        .map_err(|_| AdapterError("member name is not displayable"))
}

/// Checks a published agent row: the agent id is a published agent's id whose owner is the row's
/// person, so the write rule that binds the row to its person also binds the agent, and the name
/// and provider label pass the display text checks.
fn validate_agent(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == agent_group::IDENTITY {
        let [Field::Text(_), Field::Text(person), Field::Text(agent)] = value.fields() else {
            return Err(AdapterError("published agent identity"));
        };
        if published_agent_owner(agent).as_deref() != Some(person.as_str()) {
            return Err(AdapterError("published agent of another person"));
        }
        return Ok(());
    }
    if group != agent_group::PROFILE {
        return Ok(());
    }
    let [Field::Text(name), Field::Integer(_), Field::Text(label)] = value.fields() else {
        return Err(AdapterError("published agent profile"));
    };
    validate_display_text(name, 4 * MAX_MEMBER_NAME_CHARS)
        .map_err(|_| AdapterError("agent name is not displayable"))?;
    validate_display_text(label, 4 * MAX_PROVIDER_LABEL_CHARS)
        .map_err(|_| AdapterError("agent provider label is not displayable"))
}

/// Checks a scope context row: the kind is one the device shell knows and the title passes the
/// display text checks, so a manager's row that no shell could store or show never replicates.
/// The value rules bound the trimmed title, the icon, and the color slot; the shell bounds the
/// title with its padding, so the padded length is checked here.
fn validate_context(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != context_group::ANCESTOR {
        return Ok(());
    }
    let [Field::Text(kind), Field::Text(title), _, _] = value.fields() else {
        return Err(AdapterError("scope context ancestor"));
    };
    if !CONTEXT_KINDS.contains(&kind.as_str()) {
        return Err(AdapterError("scope context kind"));
    }
    if title.chars().count() > MAX_SCOPE_CONTEXT_TITLE_CHARS {
        return Err(AdapterError("scope context title is too long"));
    }
    validate_display_text(title, 4 * MAX_SCOPE_CONTEXT_TITLE_CHARS)
        .map_err(|_| AdapterError("scope context title is not displayable"))
}

/// Ancestor kinds a scope context names, the ancestor kinds of a device shell.
pub const CONTEXT_KINDS: [&str; 2] = ["project", "notes_folder"];

/// Longest scope context kind.
pub const MAX_CONTEXT_KIND_CHARS: usize = 12;

/// Record kinds, each also the prefix of its row keys before `:`.
pub const RECORD_KINDS: [&str; 4] = ["issued", "code", "received", "join"];

/// Longest record kind.
pub const MAX_KIND_CHARS: usize = 8;

/// Longest row key: the longest kind, `:`, and the hex of a 16-byte id.
pub const MAX_RECORD_KEY_CHARS: usize = MAX_KIND_CHARS + 1 + 32;

/// Largest `record` text.
pub const MAX_RECORD_CHARS: usize = 2 * MAX_COLLABORATION_RECORD_BYTES;

/// Characters of a space id in lowercase hexadecimal.
pub const MAX_SPACE_ID_CHARS: usize = 32;

/// Characters of a person contact id: `person:` and 32 characters.
pub const MAX_PERSON_ID_CHARS: usize = 39;

/// Most characters of a member display name.
pub const MAX_MEMBER_NAME_CHARS: usize = 40;

/// Characters of a published agent id: `agent-of:`, the owner's 32 digest characters, `:`, and
/// 32 hexadecimal digits.
pub const MAX_PUBLISHED_AGENT_ID_CHARS: usize = PUBLISHED_AGENT_KEY_PREFIX.len()
    + PERSON_PARTICIPANT_KEY_DIGITS
    + 1
    + PUBLISHED_AGENT_KEY_DIGITS;

/// Most characters of the provider label a published agent shows.
pub const MAX_PROVIDER_LABEL_CHARS: usize = 40;

/// Largest `state` text.
pub const MAX_STATE_CHARS: usize = 2 * MAX_COLLABORATION_STATE_BYTES;

/// Highest merge rank a state carries: a record has at most three lifecycle stages.
pub const MAX_STATE_RANK: u8 = 2;

/// The merge rank a state text leads with, or `None` for a state that does not decode.
pub fn state_rank(state: &str) -> Option<u8> {
    decode_hex(state, MAX_COLLABORATION_STATE_BYTES)
        .ok()?
        .first()
        .copied()
}

/// Adapter of the collaboration records domain.
#[derive(Debug, Default, Clone, Copy)]
pub struct CollaborationAdapter;

impl DomainAdapter for CollaborationAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn derived(
        &self,
        _table: TableId,
        _group: GroupId,
        _value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        Ok(Vec::new())
    }

    fn priority(&self, table: TableId, group: GroupId, value: &Value) -> u8 {
        if table != RECORDS_TABLE || group != group::STATE {
            return 0;
        }
        match value.fields() {
            [Field::Text(state)] => state_rank(state).unwrap_or(0),
            _ => 0,
        }
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        if table == MEMBERS_TABLE {
            return validate_member(group, value);
        }
        if table == SCOPE_CONTEXT_TABLE {
            return validate_context(group, value);
        }
        if table == AGENTS_TABLE {
            return validate_agent(group, value);
        }
        if table != RECORDS_TABLE {
            return Ok(());
        }
        if group == group::RECORD {
            let [Field::Text(kind), Field::Text(record)] = value.fields() else {
                return Err(AdapterError("collaboration record"));
            };
            if !RECORD_KINDS.contains(&kind.as_str()) {
                return Err(AdapterError("collaboration record kind"));
            }
            let bytes = decode_hex(record, MAX_COLLABORATION_RECORD_BYTES)
                .map_err(|_| AdapterError("collaboration record does not decode"))?;
            if bytes.is_empty() {
                return Err(AdapterError("empty collaboration record"));
            }
        } else if group == group::STATE {
            let [Field::Text(state)] = value.fields() else {
                return Err(AdapterError("collaboration state"));
            };
            let rank =
                state_rank(state).ok_or(AdapterError("collaboration state does not decode"))?;
            if rank > MAX_STATE_RANK {
                return Err(AdapterError("collaboration state rank"));
            }
        }
        Ok(())
    }

    /// Collaboration records never surface conflicts, so rows present nothing.
    fn presentation(&self, _table: TableId, _values: &[(GroupId, Value)]) -> Presentation {
        Presentation::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(fields: Vec<Field>) -> Value {
        Value::new(fields).unwrap()
    }

    fn text(value: &str) -> Field {
        Field::Text(value.to_owned())
    }

    #[test]
    fn a_published_agent_belongs_to_the_person_its_id_names() {
        use ganbaru_sync_contracts::chat_agents::published_agent_key;
        let adapter = CollaborationAdapter;
        let owner = "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab";
        let other = "person:ZyX-_9ZyX-_9ZyX-_9ZyX-_9ZyX-_9Zy";
        let agent = published_agent_key(owner, "agent-model:codex").unwrap();
        assert_eq!(agent.len(), MAX_PUBLISHED_AGENT_ID_CHARS);
        let identity = |person: &str, agent: &str| {
            adapter.validate(
                AGENTS_TABLE,
                agent_group::IDENTITY,
                &value(vec![
                    text("0".repeat(32).as_str()),
                    text(person),
                    text(agent),
                ]),
            )
        };
        assert_eq!(identity(owner, &agent), Ok(()));
        assert!(identity(other, &agent).is_err(), "another person's agent");
        assert!(identity(owner, "agent:0123456789abcdef0123456789abcdef").is_err());
        assert!(identity(owner, "agent-model:codex").is_err());
        assert!(identity(owner, owner).is_err());
        let profile = |name: &str, label: &str| {
            adapter.validate(
                AGENTS_TABLE,
                agent_group::PROFILE,
                &value(vec![text(name), Field::Integer(10), text(label)]),
            )
        };
        assert_eq!(profile("Helper", "Codex"), Ok(()));
        assert!(profile("Help\u{202e}er", "Codex").is_err(), "bidi override");
        assert!(
            profile("Helper", "Co\u{0}dex").is_err(),
            "control character"
        );
        assert!(
            adapter
                .validate(AGENTS_TABLE, agent_group::PROFILE, &value(vec![text("x")]))
                .is_err()
        );
    }

    #[test]
    fn collaboration_records_refuse_unknown_kinds_and_non_canonical_hex() {
        let adapter = CollaborationAdapter;
        let record = |kind: &str, record: &str| {
            adapter.validate(
                RECORDS_TABLE,
                group::RECORD,
                &value(vec![text(kind), text(record)]),
            )
        };
        assert_eq!(record("issued", "0102"), Ok(()));
        assert_eq!(record("join", "ff"), Ok(()));
        assert!(record("other", "0102").is_err(), "unknown kind");
        assert!(record("code", "").is_err(), "empty record");
        assert!(record("code", "0A").is_err(), "uppercase");
        assert!(record("code", "012").is_err(), "odd length");
        let too_long = "00".repeat(MAX_COLLABORATION_RECORD_BYTES + 1);
        assert!(record("code", &too_long).is_err(), "longer than the bound");
        assert!(
            adapter
                .validate(RECORDS_TABLE, group::RECORD, &value(vec![text("code")]))
                .is_err()
        );
    }

    #[test]
    fn collaboration_states_need_a_rank_and_order_by_it() {
        let adapter = CollaborationAdapter;
        let state = |field| adapter.validate(RECORDS_TABLE, group::STATE, &value(vec![field]));
        assert_eq!(state(text("00")), Ok(()));
        assert_eq!(state(text("0204")), Ok(()));
        assert!(state(text("03")).is_err(), "no record has a fourth stage");
        assert!(state(text("")).is_err(), "no rank byte");
        assert!(state(Field::Integer(1)).is_err());
        let too_long = "00".repeat(MAX_COLLABORATION_STATE_BYTES + 1);
        assert!(state(text(&too_long)).is_err());
        let rank =
            |state: &str| adapter.priority(RECORDS_TABLE, group::STATE, &value(vec![text(state)]));
        assert_eq!(rank("00ff"), 0);
        assert_eq!(rank("0200"), 2);
        assert_eq!(rank("zz"), 0, "an invalid state never outranks a valid one");
        assert_eq!(
            adapter.priority(RECORDS_TABLE, group::RECORD, &value(vec![text("0200")])),
            0
        );
    }

    #[test]
    fn a_scope_context_needs_a_shell_kind_and_a_displayable_title() {
        let adapter = CollaborationAdapter;
        let ancestor = |kind: &str, title: &str| {
            adapter.validate(
                SCOPE_CONTEXT_TABLE,
                context_group::ANCESTOR,
                &value(vec![
                    text(kind),
                    text(title),
                    Field::Null,
                    Field::Integer(3),
                ]),
            )
        };
        assert_eq!(ancestor("project", "Launch"), Ok(()));
        assert_eq!(ancestor("notes_folder", "Research"), Ok(()));
        assert!(
            ancestor("chat_channel", "Launch").is_err(),
            "not an ancestor kind"
        );
        assert!(ancestor("Project", "Launch").is_err(), "kinds are exact");
        assert!(ancestor("project", "a\u{202E}b").is_err(), "bidi override");
        assert!(ancestor("project", "   ").is_err(), "blank title");
        let too_long = "\u{1F600}".repeat(MAX_SCOPE_CONTEXT_TITLE_CHARS + 1);
        assert!(ancestor("project", &too_long).is_err());
        let padded = format!(" {} ", "a".repeat(MAX_SCOPE_CONTEXT_TITLE_CHARS));
        assert!(
            ancestor("project", &padded).is_err(),
            "the shell bounds padding too"
        );
        assert!(
            adapter
                .validate(
                    SCOPE_CONTEXT_TABLE,
                    context_group::ANCESTOR,
                    &value(vec![text("project"), text("Launch")]),
                )
                .is_err(),
            "a short value is refused"
        );
        assert_eq!(
            adapter.validate(
                SCOPE_CONTEXT_TABLE,
                context_group::IDENTITY,
                &value(vec![text("00"), Field::Integer(0)]),
            ),
            Ok(()),
            "identity values are left to the value rules"
        );
        let longest = CONTEXT_KINDS.iter().map(|kind| kind.len()).max().unwrap();
        assert_eq!(longest, MAX_CONTEXT_KIND_CHARS);
    }

    #[test]
    fn collaboration_record_keys_fit_the_longest_kind() {
        let longest = RECORD_KINDS.iter().map(|kind| kind.len()).max().unwrap();
        assert_eq!(longest, MAX_KIND_CHARS);
        assert_eq!(MAX_RECORD_KEY_CHARS, MAX_KIND_CHARS + 1 + 32);
    }
}
