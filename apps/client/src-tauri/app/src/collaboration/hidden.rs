//! The finished received invitations the person cleared from the inbox on this device.
//!
//! Clearing hides a row from the view only: the received record stays, so an invitation that
//! arrives again is still refused the way its record says. A hidden id is kept until its
//! invitation expires, which is when the record itself lapses from the inbox. The ids live in
//! a native-owned entry of the device preference file, so they survive a restart and never
//! replicate. The stored entry is untrusted input: a malformed, oversized, or other-version
//! entry reads as empty.

use super::CollaborationError;
use super::commands::{invitation_id_text, parse_invitation_id};
use ganbaru_collaboration::limits::MAX_RECEIVED;
use ganbaru_collaboration::{CollaborationRecords, ReceivedState};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tauri::{AppHandle, Runtime};

/// The device preference entry that holds the hidden invitation ids.
pub(crate) const HIDDEN_DEVICE_ENTRY: &str = "collaborationHiddenInvitations";

/// Version of the stored shape. A stored entry of another version is replaced.
const HIDDEN_VERSION: u64 = 1;
/// Most hidden ids kept, the most invitations the inbox holds. Hiding one more drops the one
/// that expires first.
const MAX_HIDDEN: usize = MAX_RECEIVED;

/// Hidden invitation ids with the expiry of each invitation.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct HiddenInvitations {
    ids: BTreeMap<String, i64>,
}

impl HiddenInvitations {
    /// Reads the stored entry; anything that is not a valid current-version entry reads as
    /// empty.
    pub(crate) fn parse(value: Option<&Value>) -> Self {
        value.and_then(Self::try_parse).unwrap_or_default()
    }

    fn try_parse(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        if record.len() != 2 || record.get("version")?.as_u64()? != HIDDEN_VERSION {
            return None;
        }
        let stored = record.get("ids")?.as_object()?;
        if stored.len() > MAX_HIDDEN {
            return None;
        }
        let mut ids = BTreeMap::new();
        for (id, expires_at_ms) in stored {
            parse_invitation_id(id).ok()?;
            ids.insert(id.clone(), expires_at_ms.as_i64()?);
        }
        Some(Self { ids })
    }

    /// The stored form.
    pub(crate) fn to_value(&self) -> Value {
        let ids: Map<String, Value> = self
            .ids
            .iter()
            .map(|(id, expires_at_ms)| (id.clone(), json!(expires_at_ms)))
            .collect();
        json!({ "version": HIDDEN_VERSION, "ids": ids })
    }

    /// Forgets every id whose invitation expired at `now_ms`, when its record lapses too.
    pub(crate) fn prune(&mut self, now_ms: i64) {
        self.ids.retain(|_, expires_at_ms| *expires_at_ms > now_ms);
    }

    /// Whether the invitation `id` is hidden.
    pub(crate) fn hides(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    /// Hides each id in `ids` that names a finished invitation in `records`: one declined,
    /// accepted, or past its expiry. An open offer or an id the inbox does not hold is skipped.
    /// Returns how many were hidden.
    pub(crate) fn hide(
        &mut self,
        records: &CollaborationRecords,
        ids: &[String],
        now_ms: i64,
    ) -> usize {
        let mut hidden = 0;
        for entry in records.inbox.entries() {
            let invitation = &entry.invitation.invitation;
            let id = invitation_id_text(&invitation.id);
            let open = entry.state == ReceivedState::Pending && now_ms < invitation.expires_at_ms;
            if open || !ids.contains(&id) {
                continue;
            }
            self.ids.insert(id, invitation.expires_at_ms);
            hidden += 1;
        }
        while self.ids.len() > MAX_HIDDEN {
            let Some(first) = self
                .ids
                .iter()
                .min_by_key(|(_, expires_at_ms)| **expires_at_ms)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.ids.remove(&first);
        }
        hidden
    }
}

/// Reads the hidden ids of the active vault on this device, without the expired ones.
pub(crate) fn load<R: Runtime>(
    app: &AppHandle<R>,
    now_ms: i64,
) -> Result<HiddenInvitations, CollaborationError> {
    let stored = crate::vault::preferences::read_native_device_entry(app, HIDDEN_DEVICE_ENTRY)
        .map_err(CollaborationError::Failed)?;
    let mut hidden = HiddenInvitations::parse(stored.as_ref());
    hidden.prune(now_ms);
    Ok(hidden)
}

/// Clears the finished invitations `ids` from the inbox on this device. At most the inbox's
/// bound of ids is taken, and each must be a well-formed invitation id.
#[tauri::command]
pub async fn collaboration_hide_invitations<R: Runtime>(
    app: AppHandle<R>,
    ids: Vec<String>,
) -> Result<(), CollaborationError> {
    if ids.len() > MAX_HIDDEN {
        return Err(CollaborationError::InvalidRequest(
            "too many invitations to clear at once".to_string(),
        ));
    }
    for id in &ids {
        parse_invitation_id(id)?;
    }
    let pool = crate::contacts::contacts_pool(&app).await?;
    let records = crate::contacts::collaboration::load(&pool).await?;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    crate::vault::preferences::update_native_device_entry(
        &app,
        HIDDEN_DEVICE_ENTRY,
        |stored| {
            let mut hidden = HiddenInvitations::parse(stored);
            hidden.prune(now_ms);
            hidden.hide(&records, &ids, now_ms);
            Ok((hidden.to_value(), ()))
        },
        CollaborationError::Failed,
    )?;
    super::emit_changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_stored_entry_reads_back_and_a_malformed_foreign_or_oversized_one_reads_as_empty() {
        let mut ids = BTreeMap::new();
        ids.insert(ID.to_string(), 50);
        let hidden = HiddenInvitations { ids };
        assert_eq!(HiddenInvitations::parse(Some(&hidden.to_value())), hidden);
        let many: Map<String, Value> = (0..=MAX_HIDDEN)
            .map(|index| (format!("{index:032x}"), json!(5)))
            .collect();
        for value in [
            json!(null),
            json!({ "version": 2, "ids": {} }),
            json!({ "version": 1, "ids": {}, "extra": true }),
            json!({ "version": 1, "ids": { "XYZ": 5 } }),
            json!({ "version": 1, "ids": { ID: "5" } }),
            json!({ "version": 1, "ids": many }),
        ] {
            assert_eq!(
                HiddenInvitations::parse(Some(&value)),
                HiddenInvitations::default(),
                "{value}"
            );
        }
    }

    #[test]
    fn an_id_is_forgotten_once_its_invitation_expires() {
        let mut ids = BTreeMap::new();
        ids.insert(ID.to_string(), 50);
        let mut hidden = HiddenInvitations { ids };
        hidden.prune(49);
        assert!(hidden.hides(ID));
        hidden.prune(50);
        assert!(!hidden.hides(ID));
    }
}
