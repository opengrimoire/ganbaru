//! Withheld columns: values that stay with one person and that a shared space holds only empty.
//!
//! A write rule may list columns whose values belong to one person's own data, such as a task's
//! date reminders or the Focus playlist a project plays. Every change sealed into a shared
//! space, and every restatement a share writes, carries those columns empty, so a value set
//! before the share or written alongside a shared edit never reaches the space. The space's
//! version then materializes on the person's own devices too, which clears the value there:
//! sharing a scope gives up the values it withholds. The judge still denies a received change
//! that carries a value, see [`crate::enforce`].

use ganbaru_sync_contracts::{Change, Field, GroupValue, Value};

use crate::Engine;
use crate::error::{SyncResult, corrupt};
use crate::manifest::{ColumnType, TableSpec};

/// The empty value a shared space holds in a withheld column of type `ty`, or `None` for a type
/// that has none.
pub(crate) fn empty_value(ty: ColumnType) -> Option<Field> {
    match ty {
        ColumnType::Text { .. } => Some(Field::Text(String::new())),
        ColumnType::OptionalText { .. }
        | ColumnType::OptionalInteger { .. }
        | ColumnType::OptionalTimestamp => Some(Field::Null),
        _ => None,
    }
}

/// `group` of a row of `table` with every withheld column emptied, unchanged when the group
/// holds none or already holds them empty.
///
/// # Errors
///
/// Returns a corruption error when the manifest lists a withheld column without an empty value.
pub(crate) fn withhold_group(
    engine: &Engine,
    table: &TableSpec,
    group: GroupValue,
) -> SyncResult<GroupValue> {
    let Some(rule) = engine
        .manifest()
        .scope(table.id)
        .and_then(|scope| scope.write)
    else {
        return Ok(group);
    };
    let Some(spec) = table.group(group.group) else {
        return Ok(group);
    };
    let columns = spec.columns();
    let mut fields: Option<Vec<Field>> = None;
    for column in rule.withheld {
        let Some(index) = columns.iter().position(|spec| spec.name == *column) else {
            continue;
        };
        let empty = empty_value(columns[index].ty)
            .ok_or_else(|| corrupt(format!("{}.{column} has no empty value", table.name)))?;
        if group.value.fields().get(index) == Some(&empty) {
            continue;
        }
        let fields = fields.get_or_insert_with(|| group.value.fields().to_vec());
        if let Some(field) = fields.get_mut(index) {
            *field = empty;
        }
    }
    match fields {
        None => Ok(group),
        Some(fields) => {
            let value = Value::new(fields)
                .map_err(|_| corrupt("an emptied withheld value breaks its bounds"))?;
            Ok(GroupValue::new(table.id, group.group, value))
        }
    }
}

/// `change` as a shared space carries it, every withheld column of its table emptied.
///
/// # Errors
///
/// Returns a corruption error for a change of an unknown table, or one [`withhold_group`]
/// refuses.
pub(crate) fn withhold(engine: &Engine, mut change: Change) -> SyncResult<Change> {
    let table = engine
        .manifest()
        .table(change.table)
        .ok_or_else(|| corrupt("a change of an unknown table"))?;
    change.groups = change
        .groups
        .into_iter()
        .map(|group| withhold_group(engine, table, group))
        .collect::<SyncResult<_>>()?;
    Ok(change)
}
