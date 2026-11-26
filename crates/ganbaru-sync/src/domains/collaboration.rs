//! Collaboration records adapter: value checks for `collaboration_records` and the rank that
//! orders concurrent states.
//!
//! Records and states travel as lowercase hexadecimal text of encodings the collaboration crate
//! owns and decodes, bounded, before it trusts a row. This adapter checks what every replica can
//! check without that codec: the kind is known, both values are canonical hex within their
//! bounds, and a state carries its rank byte.

use ganbaru_sync_contracts::bounds::{
    MAX_COLLABORATION_RECORD_BYTES, MAX_COLLABORATION_STATE_BYTES,
};
use ganbaru_sync_contracts::{Field, GroupId, TableId, Value};

use ganbaru_contacts::validate_display_text;

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::domains::enrollment::decode_hex;
use crate::manifest::vault::collaboration::{
    ADAPTER, MEMBERS_TABLE, RECORDS_TABLE, group, member_group,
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
    fn collaboration_record_keys_fit_the_longest_kind() {
        let longest = RECORD_KINDS.iter().map(|kind| kind.len()).max().unwrap();
        assert_eq!(longest, MAX_KIND_CHARS);
        assert_eq!(MAX_RECORD_KEY_CHARS, MAX_KIND_CHARS + 1 + 32);
    }
}
