//! Operations a modified client could seal, for tests of the crates that receive them.
//!
//! The engine never seals these: they continue a writer's chain outside it, at any clock and
//! with no dependencies, carrying whatever changes the caller chose. The module compiles only
//! for this crate's tests and under the `test-support` feature, which only dev-dependencies
//! enable. Every helper panics on input a test would not pass.

use ganbaru_sync_contracts::{
    Change, Content, Envelope, Field, GroupValue, Header, Hlc, HlcClock, Operation, Value,
    WriterKeyPair,
};

use crate::manifest::TableSpec;
use crate::scope::column_position;

/// The operation `key` seals with `content` right after `previous`, under the same writer and
/// space, at the clock the writer's clock ticks to at `now_ms`.
///
/// # Panics
///
/// When `previous` is not a sealed operation or `key` cannot seal.
pub fn seal_after(
    previous: &[u8],
    key: &WriterKeyPair,
    content: Content,
    authorization_revision: u64,
    now_ms: u64,
) -> Vec<u8> {
    let last = Envelope::decode(previous)
        .expect("the previous operation decodes")
        .operation()
        .expect("the previous operation opens");
    let clock = HlcClock::new(last.header.clock).tick(now_ms);
    seal_at(previous, key, content, authorization_revision, clock)
}

/// The operation `key` seals with `content` right after `previous` at `clock`, which the engine
/// would only choose past the writer's last clock. It names no dependencies, so its context is
/// the writer's previous context and its previous operation.
///
/// # Panics
///
/// When `previous` is not a sealed operation or `key` cannot seal.
pub fn seal_at(
    previous: &[u8],
    key: &WriterKeyPair,
    content: Content,
    authorization_revision: u64,
    clock: Hlc,
) -> Vec<u8> {
    let envelope = Envelope::decode(previous).expect("the previous operation decodes");
    let previous = envelope.operation().expect("the previous operation opens");
    Operation {
        space: previous.space,
        writer: previous.writer,
        seq: previous.seq + 1,
        previous_hash: envelope.hash(),
        header: Header {
            clock,
            manifest_version: previous.header.manifest_version,
            authorization_revision,
            key_epoch: 0,
            group_continues: false,
            dependencies: Vec::new(),
        },
        content,
    }
    .seal(key)
    .expect("the forged operation seals")
    .into_bytes()
}

/// `change` with each column of `columns` holding its paired value and the group hashes
/// recomputed.
///
/// # Panics
///
/// When `table` has no such column or `change` does not write the column's group.
pub fn rewritten(table: &TableSpec, mut change: Change, columns: &[(&str, Field)]) -> Change {
    for (column, field) in columns {
        let (group, index) = column_position(table, column).expect("the table has the column");
        let value = change
            .groups
            .iter_mut()
            .find(|value| value.group == group.id)
            .expect("the change writes the column's group");
        let mut fields = value.value.fields().to_vec();
        fields[index] = field.clone();
        *value = GroupValue::new(
            change.table,
            group.id,
            Value::new(fields).expect("the value fits"),
        );
    }
    change
}
