//! Changes of an older manifest version read under this one.
//!
//! A manifest version may add groups to a table an earlier version carried (see
//! [`crate::manifest::GroupAddition`]). Every replica reads an operation's changes through
//! [`Engine::upgrade`] before validating, merging, or reading values from them, so a create
//! sealed before a group existed still writes every group, with the group's default, on every
//! replica alike. The signed bytes stay as they were sealed.

use std::collections::BTreeMap;

use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, GroupId, GroupValue, Operation, TableId, Value,
};

use crate::Engine;
use crate::codec::encode_table;
use crate::error::{SyncError, SyncResult};
use crate::validate::{Invalid, group_value};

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

    /// Upgrades changes stamped with manifest `version`: refuses a group that version predates,
    /// and fills every later group of a create, or of a write adding a derived-key row again,
    /// with its default. Other writes keep only what they wrote.
    pub(crate) fn upgrade(&self, version: u16, changes: &mut [Change]) -> Result<(), Invalid> {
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
}
