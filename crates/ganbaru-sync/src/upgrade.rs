//! Changes of an older manifest version read under this one.
//!
//! A manifest version may add groups to a table an earlier version carried (see
//! [`crate::manifest::GroupAddition`]) and retire tables and groups (see
//! [`crate::manifest::Retirement`]). Every replica reads an operation's changes through
//! [`Engine::upgrade`] before validating, merging, or reading values from them, so a create
//! sealed before a group existed still writes every group, with the group's default, and what
//! an older operation carries for a retired table or group is checked against its recorded shape
//! and dropped, on every replica alike. The signed bytes stay as they were sealed.

use std::collections::BTreeMap;

use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, GroupId, GroupValue, Operation, TableId, Value,
};

use crate::Engine;
use crate::codec::encode_table;
use crate::error::{SyncError, SyncResult};
use crate::validate::{self, Invalid, group_value};

/// The default value of every added group.
pub(crate) type Defaults = BTreeMap<(TableId, GroupId), Value>;

/// Builds the default value of every group the manifest's history adds: the declared column
/// defaults followed by one empty blob per owned table, each checked against the group's rules.
pub(crate) fn defaults(engine: &Engine) -> SyncResult<Defaults> {
    let manifest = engine.manifest();
    let mut defaults = Defaults::new();
    for addition in manifest.additions {
        let invalid = |problem: &str| {
            SyncError::InvalidManifest(format!(
                "table {} group {} default: {problem}",
                addition.table.0,
                addition.group.get()
            ))
        };
        let table = manifest
            .table(addition.table)
            .ok_or_else(|| invalid("unknown table"))?;
        let group = table
            .group(addition.group)
            .ok_or_else(|| invalid("unknown group"))?;
        let mut fields: Vec<_> = addition
            .defaults
            .iter()
            .map(|field| field.field())
            .collect();
        for owned in group.owned_tables() {
            let empty = encode_table(engine, table, owned, Vec::new()).map_err(invalid)?;
            fields.push(ganbaru_sync_contracts::Field::Blob(empty));
        }
        let value = Value::new(fields).map_err(|error| invalid(&error.to_string()))?;
        group_value(engine, table, group, &value).map_err(invalid)?;
        defaults.insert((table.id, group.id), value);
    }
    Ok(defaults)
}

impl Engine {
    /// The operation an envelope carries, with its changes upgraded to this manifest. `None`
    /// when the envelope does not open, or a change carries a group its version predates.
    pub(crate) fn open(&self, envelope: &Envelope<'_>) -> Option<Operation> {
        let mut operation = envelope.operation().ok()?;
        let version = u16::try_from(operation.header.manifest_version).ok()?;
        if let Content::Changes(changes) = &mut operation.content {
            self.upgrade(version, changes).ok()?;
        }
        Some(operation)
    }

    /// Upgrades changes stamped with manifest `version`: drops what they carry for retired
    /// tables and groups (see [`Self::retire`]), refuses a group that version predates, and
    /// fills every later group of a create, or of a write adding a derived-key row again, with
    /// its default. Other writes keep only what they wrote.
    pub(crate) fn upgrade(&self, version: u16, changes: &mut Vec<Change>) -> Result<(), Invalid> {
        self.retire(version, changes)?;
        let manifest = self.manifest();
        for change in changes {
            if change.groups.iter().any(|value| {
                manifest
                    .added_since(change.table, value.group)
                    .is_some_and(|since| since > version)
            }) {
                return Err("group newer than the operation");
            }
            let Some(table) = manifest.table(change.table) else {
                continue;
            };
            let fills = match change.action {
                ChangeAction::Create => true,
                ChangeAction::Write => {
                    table.derived_key.is_some()
                        && change.mask() == manifest.full_mask_at(table, version)
                }
                ChangeAction::Tombstone => false,
            };
            if !fills {
                continue;
            }
            for addition in manifest.later_groups(table.id, version) {
                let Some(value) = self.defaults.get(&(addition.table, addition.group)) else {
                    return Err("added group without a default");
                };
                let position = change
                    .groups
                    .partition_point(|written| written.group < addition.group);
                change.groups.insert(
                    position,
                    GroupValue::new(table.id, addition.group, value.clone()),
                );
            }
        }
        Ok(())
    }

    /// Drops what changes stamped with manifest `version` carry for retired tables and groups,
    /// after checking it against the recorded shape: a change of a retired table, a value of a
    /// retired group, and a write left without groups. Refuses any of them stamped at or after
    /// the version that retired it, like a table or group the manifest never had.
    pub(crate) fn retire(&self, version: u16, changes: &mut Vec<Change>) -> Result<(), Invalid> {
        let manifest = self.manifest();
        if manifest.retirements.is_empty() {
            return Ok(());
        }
        let mut kept = Vec::with_capacity(changes.len());
        for mut change in std::mem::take(changes) {
            if let Some((since, key_rule, groups)) = manifest.retired_table(change.table) {
                if version >= since {
                    return Err("retired table");
                }
                validate::retired_change(key_rule, groups, &change)?;
                continue;
            }
            let table = change.table;
            let carried = change.groups.len();
            let mut checked = Ok(());
            change.groups.retain(|value| {
                let Some((since, group)) = manifest.retired_group(table, value.group) else {
                    return true;
                };
                if checked.is_ok() {
                    checked = if version >= since {
                        Err("retired group")
                    } else {
                        validate::retired_value(group, &value.value)
                    };
                }
                false
            });
            checked?;
            let emptied = change.groups.is_empty() && carried > 0;
            if !(emptied && change.action == ChangeAction::Write) {
                kept.push(change);
            }
        }
        *changes = kept;
        Ok(())
    }
}
