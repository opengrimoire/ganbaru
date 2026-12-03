//! Collaboration adapter: value checks for `collaboration_records`, the member directory, the
//! scope context, published agents, and agent grants, and the ranks that order concurrent record
//! states and concurrent grants.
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
    is_person_participant_key, published_agent_owner,
};
use ganbaru_sync_contracts::{Field, GroupId, TableId, Value};

use ganbaru_contacts::{CARD_TEXT_PREFIX, MAX_CARD_BYTES, validate_display_text};

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::domains::enrollment::decode_hex;
use crate::manifest::vault::collaboration::{
    ADAPTER, AGENTS_TABLE, GRANTS_TABLE, MEMBERS_TABLE, RECORDS_TABLE, SCOPE_CONTEXT_TABLE,
    agent_group, context_group, grant_group, group, member_group,
};

/// Checks a member directory row: the name, and the full name when the member shares one, must
/// pass the display text checks every client applies before it shows another person's name, so a
/// name that could not be shown never replicates. A published card must have the card text shape;
/// readers verify its signature and its key, since this group carries no person to check it
/// against.
fn validate_member(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != member_group::PROFILE {
        return Ok(());
    }
    let [
        Field::Text(name),
        Field::Integer(_),
        Field::Text(full_name),
        Field::Text(card),
    ] = value.fields()
    else {
        return Err(AdapterError("member profile"));
    };
    validate_display_text(name, 4 * MAX_MEMBER_NAME_CHARS)
        .map_err(|_| AdapterError("member name is not displayable"))?;
    if !card.is_empty() && !is_card_text_shape(card) {
        return Err(AdapterError("member card is not card text"));
    }
    if full_name.is_empty() {
        return Ok(());
    }
    validate_display_text(full_name, 4 * MAX_MEMBER_FULL_NAME_CHARS)
        .map_err(|_| AdapterError("member full name is not displayable"))
}

/// Whether `card` is the card text prefix followed by unpadded base64url within the card bound.
fn is_card_text_shape(card: &str) -> bool {
    card.len() <= MAX_MEMBER_CARD_CHARS
        && card.strip_prefix(CARD_TEXT_PREFIX).is_some_and(|body| {
            !body.is_empty()
                && body
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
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

/// Checks an agent grant row: the agent is a published agent of the row's person, the grantee
/// is another person or everyone, and the ceiling is talk, read, or ask, so no replica ever holds
/// a grant of own or a grant its owner gives themselves.
fn validate_grant(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == grant_group::IDENTITY {
        let [
            Field::Text(_),
            Field::Text(person),
            Field::Text(agent),
            Field::Text(grantee),
        ] = value.fields()
        else {
            return Err(AdapterError("agent grant identity"));
        };
        if published_agent_owner(agent).as_deref() != Some(person.as_str()) {
            return Err(AdapterError("agent grant for another person's agent"));
        }
        if grantee != GRANTEE_EVERYONE && (!is_person_participant_key(grantee) || grantee == person)
        {
            return Err(AdapterError("agent grantee"));
        }
        return Ok(());
    }
    if group != grant_group::GRANT {
        return Ok(());
    }
    let [Field::Text(ceiling), Field::Integer(0 | 1)] = value.fields() else {
        return Err(AdapterError("agent grant"));
    };
    if !GRANT_CEILINGS.contains(&ceiling.as_str()) {
        return Err(AdapterError("agent grant ceiling"));
    }
    Ok(())
}

/// A revocation outranks a concurrent grant, and a narrower ceiling outranks a wider one.
fn grant_priority(fields: &[Field]) -> u8 {
    match fields {
        [_, Field::Integer(1)] => GRANT_REVOKED_PRIORITY,
        [Field::Text(ceiling), Field::Integer(0)] => GRANT_CEILINGS
            .iter()
            .position(|candidate| candidate == ceiling)
            .and_then(|position| u8::try_from(position + 1).ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// Grant ceilings, widest first: own is never grantable.
pub const GRANT_CEILINGS: [&str; 3] = ["ask", "read", "talk"];

/// Merge rank of a revoked grant, above every ceiling.
const GRANT_REVOKED_PRIORITY: u8 = GRANT_CEILINGS.len() as u8 + 1;

/// Longest grant ceiling.
pub const MAX_GRANT_CEILING_CHARS: usize = 4;

/// The grantee of a grant to everyone in the space.
pub const GRANTEE_EVERYONE: &str = "everyone";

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
pub const RECORD_KINDS: [&str; 5] = ["issued", "code", "received", "join", "start"];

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

/// Most characters of the full name a member shares, the bound of the profile full name; empty
/// when the member shares none.
pub const MAX_MEMBER_FULL_NAME_CHARS: usize = 50;

/// Most characters of the contact card a member publishes: the card text prefix and the
/// unpadded base64url form of the largest card.
pub const MAX_MEMBER_CARD_CHARS: usize = CARD_TEXT_PREFIX.len() + (MAX_CARD_BYTES * 4).div_ceil(3);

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

/// Highest merge rank a state carries: a private conversation start has six lifecycle stages,
/// the most of any record.
pub const MAX_STATE_RANK: u8 = 5;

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
        if table == GRANTS_TABLE && group == grant_group::GRANT {
            return grant_priority(value.fields());
        }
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
        if table == GRANTS_TABLE {
            return validate_grant(group, value);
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
    fn a_member_profile_shares_a_displayable_full_name_or_none() {
        let adapter = CollaborationAdapter;
        let profile = |name: &str, full_name: &str| {
            adapter.validate(
                MEMBERS_TABLE,
                member_group::PROFILE,
                &value(vec![
                    text(name),
                    Field::Integer(10),
                    text(full_name),
                    text(""),
                ]),
            )
        };
        assert_eq!(profile("Ana", ""), Ok(()));
        assert_eq!(profile("Ana", "Ana María López"), Ok(()));
        assert!(profile("Ana", "   ").is_err(), "blank full name");
        assert!(profile("Ana", "Ana\u{202e}").is_err(), "bidi override");
        assert!(profile("", "Ana López").is_err(), "empty display name");
        assert!(
            adapter
                .validate(
                    MEMBERS_TABLE,
                    member_group::PROFILE,
                    &value(vec![text("Ana"), Field::Integer(10), text("")]),
                )
                .is_err(),
            "a profile without its card field"
        );
    }

    #[test]
    fn a_member_profile_publishes_card_text_or_no_card() {
        let adapter = CollaborationAdapter;
        let profile = |card: &str| {
            adapter.validate(
                MEMBERS_TABLE,
                member_group::PROFILE,
                &value(vec![text("Ana"), Field::Integer(10), text(""), text(card)]),
            )
        };
        assert_eq!(profile(""), Ok(()));
        assert_eq!(profile("GANB-R0JDAw_abc-12"), Ok(()));
        assert!(profile("GANB-").is_err(), "a prefix without a card");
        assert!(profile("R0JDAw").is_err(), "no card text prefix");
        assert!(profile("GANB-R0JD+w==").is_err(), "standard base64");
        let longest = format!(
            "{CARD_TEXT_PREFIX}{}",
            "A".repeat(MAX_MEMBER_CARD_CHARS - CARD_TEXT_PREFIX.len())
        );
        assert_eq!(profile(&longest), Ok(()));
        assert!(profile(&format!("{longest}A")).is_err(), "past the bound");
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
    fn an_agent_grant_names_its_owners_agent_another_grantee_and_no_own_ceiling() {
        use ganbaru_sync_contracts::chat_agents::published_agent_key;
        let adapter = CollaborationAdapter;
        let owner = "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab";
        let other = "person:ZyX-_9ZyX-_9ZyX-_9ZyX-_9ZyX-_9Zy";
        let agent = published_agent_key(owner, "agent-model:codex").unwrap();
        let identity = |person: &str, agent: &str, grantee: &str| {
            adapter.validate(
                GRANTS_TABLE,
                grant_group::IDENTITY,
                &value(vec![
                    text("0".repeat(32).as_str()),
                    text(person),
                    text(agent),
                    text(grantee),
                ]),
            )
        };
        assert_eq!(identity(owner, &agent, other), Ok(()));
        assert_eq!(identity(owner, &agent, GRANTEE_EVERYONE), Ok(()));
        assert!(identity(other, &agent, owner).is_err(), "another's agent");
        assert!(identity(owner, &agent, owner).is_err(), "the owner");
        assert!(identity(owner, &agent, "person:short").is_err());
        assert!(identity(owner, &agent, "Everyone").is_err());
        let grant = |ceiling: &str, revoked: i64| {
            adapter.validate(
                GRANTS_TABLE,
                grant_group::GRANT,
                &value(vec![text(ceiling), Field::Integer(revoked)]),
            )
        };
        for ceiling in GRANT_CEILINGS {
            assert_eq!(grant(ceiling, 0), Ok(()), "{ceiling}");
        }
        assert!(grant("own", 0).is_err(), "own is never grantable");
        assert!(grant("talk", 2).is_err());
        assert!(
            adapter
                .validate(GRANTS_TABLE, grant_group::GRANT, &value(vec![text("talk")]))
                .is_err()
        );
    }

    #[test]
    fn a_revoked_grant_outranks_every_ceiling_and_narrower_outranks_wider() {
        let adapter = CollaborationAdapter;
        let rank = |ceiling: &str, revoked: i64| {
            adapter.priority(
                GRANTS_TABLE,
                grant_group::GRANT,
                &value(vec![text(ceiling), Field::Integer(revoked)]),
            )
        };
        assert!(rank("talk", 0) > rank("read", 0));
        assert!(rank("read", 0) > rank("ask", 0));
        assert!(rank("ask", 0) > 0);
        assert!(rank("ask", 1) > rank("talk", 0));
        assert_eq!(rank("own", 0), 0);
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
        assert_eq!(record("start", "0102"), Ok(()));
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
        assert_eq!(state(text("0403")), Ok(()));
        assert_eq!(state(text("05")), Ok(()));
        assert!(state(text("06")).is_err(), "no record has a seventh stage");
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
