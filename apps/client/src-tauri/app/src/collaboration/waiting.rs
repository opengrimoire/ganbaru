//! The invitation codes this device redeemed that still wait for the inviter's approval.
//!
//! A redeemed code is listed in Received as waiting until an invitation from its inviter
//! arrives, the person removes it, or the inviter's approval window lapses. A refusal from the
//! inviter marks it revoked or expired, and it stays listed that way until it is removed or
//! lapses. The trace lives in a native-owned entry of the device preference file, so it survives a restart and never
//! replicates, and redeeming a code this device already redeemed is refused before anything is
//! sent. The stored entry is untrusted input: a malformed, oversized, or other-version entry
//! reads as empty.

use super::CollaborationError;
use super::codes::parse_code_id;
use super::commands::invitation_id_text;
use crate::vault::preferences::WAITING_DEVICE_ENTRY;
use ganbaru_collaboration::limits::MAX_INVITATION_LIFETIME_MS;
use ganbaru_collaboration::{CodeRefusalReason, CollaborationRecords, shows_name};
use ganbaru_contacts::{MAX_DISPLAY_NAME_BYTES, PersonPublicKey};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tauri::{AppHandle, Runtime};

/// Version of the stored shape. A stored entry of another version is replaced.
const WAITING_VERSION: u64 = 1;
/// Most waiting codes kept. Recording one more drops the one that lapses first.
const MAX_WAITING: usize = 64;
/// Most invitation ids remembered per code as already listed when it was redeemed.
const MAX_KNOWN_INVITATIONS: usize = 64;
/// Length of an invitation id in lowercase hex.
const INVITATION_ID_HEX_CHARS: usize = 32;

/// One redeemed code waiting for approval, as the inbox lists it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaitingCodeView {
    code_id: String,
    inviter_key: String,
    inviter_name: Option<String>,
    verification_code: String,
    /// Invitations from the inviter already listed when the code was redeemed; a new one ends
    /// the wait.
    known_invitation_ids: Vec<String>,
    state: WaitingState,
}

/// Where a redeemed code stands as far as this device knows.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WaitingState {
    /// The inviter has not answered.
    Waiting,
    /// The inviter answered that it revoked the code, so no approval follows.
    Revoked,
    /// The inviter answered that the code had expired when the redemption reached it.
    Expired,
}

impl WaitingState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "waiting" => Some(Self::Waiting),
            "revoked" => Some(Self::Revoked),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }
}

/// One stored waiting code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WaitingEntry {
    pub(crate) inviter_key: String,
    pub(crate) inviter_name: Option<String>,
    pub(crate) known_invitation_ids: Vec<String>,
    /// When the inviter can no longer approve the redemption.
    pub(crate) lapses_at_ms: i64,
    pub(crate) state: WaitingState,
}

/// The waiting codes by code id.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WaitingLedger {
    codes: BTreeMap<String, WaitingEntry>,
}

impl WaitingLedger {
    /// Reads the stored entry; anything that is not a valid current-version ledger reads as
    /// empty.
    pub(crate) fn parse(value: Option<&Value>) -> Self {
        value.and_then(Self::try_parse).unwrap_or_default()
    }

    fn try_parse(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        if record.len() != 2 || record.get("version")?.as_u64()? != WAITING_VERSION {
            return None;
        }
        let stored = record.get("codes")?.as_object()?;
        if stored.len() > MAX_WAITING {
            return None;
        }
        let mut codes = BTreeMap::new();
        for (code_id, entry) in stored {
            parse_code_id(code_id).ok()?;
            codes.insert(code_id.clone(), parse_entry(entry)?);
        }
        Some(Self { codes })
    }

    /// The stored form.
    pub(crate) fn to_value(&self) -> Value {
        let codes: Map<String, Value> = self
            .codes
            .iter()
            .map(|(code_id, entry)| {
                (
                    code_id.clone(),
                    json!({
                        "inviterKey": entry.inviter_key,
                        "inviterName": entry.inviter_name,
                        "knownInvitationIds": entry.known_invitation_ids,
                        "lapsesAtMs": entry.lapses_at_ms,
                        "state": entry.state.as_str(),
                    }),
                )
            })
            .collect();
        json!({ "version": WAITING_VERSION, "codes": codes })
    }

    /// Forgets every code whose approval window has lapsed at `now_ms`.
    pub(crate) fn prune(&mut self, now_ms: i64) {
        self.codes.retain(|_, entry| entry.lapses_at_ms > now_ms);
    }

    /// Whether this device redeemed `code_id` and the inviter can still approve it.
    pub(crate) fn holds(&self, code_id: &str, now_ms: i64) -> bool {
        self.codes
            .get(code_id)
            .is_some_and(|entry| entry.lapses_at_ms > now_ms)
    }

    /// Records a redeemed code, replacing an earlier code from the same inviter, and drops the
    /// code that lapses first when the ledger is full.
    pub(crate) fn record(&mut self, code_id: String, entry: WaitingEntry, now_ms: i64) {
        self.prune(now_ms);
        self.codes
            .retain(|_, kept| kept.inviter_key != entry.inviter_key);
        if self.codes.len() >= MAX_WAITING
            && let Some(first) = self
                .codes
                .iter()
                .min_by_key(|(_, kept)| kept.lapses_at_ms)
                .map(|(id, _)| id.clone())
        {
            self.codes.remove(&first);
        }
        self.codes.insert(code_id, entry);
    }

    /// Forgets the codes redeemed from `inviter_key`. Returns whether any was forgotten.
    pub(crate) fn forget_inviter(&mut self, inviter_key: &str) -> bool {
        let before = self.codes.len();
        self.codes
            .retain(|_, entry| entry.inviter_key != inviter_key);
        self.codes.len() != before
    }

    /// Marks `code_id` refused for `reason` when `inviter_key`, the person whose refusal
    /// arrived, is the inviter this device redeemed it from. Returns whether a waiting code
    /// changed.
    pub(crate) fn mark_refused(
        &mut self,
        code_id: &str,
        inviter_key: &str,
        reason: CodeRefusalReason,
    ) -> bool {
        match self.codes.get_mut(code_id) {
            Some(entry)
                if entry.inviter_key == inviter_key && entry.state == WaitingState::Waiting =>
            {
                entry.state = match reason {
                    CodeRefusalReason::Revoked => WaitingState::Revoked,
                    CodeRefusalReason::Expired => WaitingState::Expired,
                };
                true
            }
            _ => false,
        }
    }

    /// The codes still waiting, not yet refused, each with the inviter it was redeemed from.
    pub(crate) fn awaiting_refusal(&self) -> impl Iterator<Item = (&str, &str)> {
        self.codes
            .iter()
            .filter(|(_, entry)| entry.state == WaitingState::Waiting)
            .map(|(id, entry)| (id.as_str(), entry.inviter_key.as_str()))
    }

    /// The codes still waiting at `now_ms`, soonest to lapse last.
    pub(crate) fn views(&self, now_ms: i64) -> Vec<WaitingCodeView> {
        let mut listed: Vec<(&String, &WaitingEntry)> = self
            .codes
            .iter()
            .filter(|(_, entry)| entry.lapses_at_ms > now_ms)
            .collect();
        listed.sort_by_key(|(_, entry)| entry.lapses_at_ms);
        listed
            .into_iter()
            .filter_map(|(code_id, entry)| {
                let key = PersonPublicKey::from_text(&entry.inviter_key).ok()?;
                Some(WaitingCodeView {
                    code_id: code_id.clone(),
                    inviter_key: entry.inviter_key.clone(),
                    inviter_name: entry.inviter_name.clone(),
                    verification_code: key.verification_code(),
                    known_invitation_ids: entry.known_invitation_ids.clone(),
                    state: entry.state,
                })
            })
            .collect()
    }
}

fn parse_entry(value: &Value) -> Option<WaitingEntry> {
    let record = value.as_object()?;
    if record.len() != 5 {
        return None;
    }
    let inviter_key = record.get("inviterKey")?.as_str()?;
    PersonPublicKey::from_text(inviter_key).ok()?;
    let inviter_name = match record.get("inviterName")? {
        Value::Null => None,
        Value::String(name) if name.len() <= MAX_DISPLAY_NAME_BYTES && shows_name(name) => {
            Some(name.clone())
        }
        _ => return None,
    };
    let known = record.get("knownInvitationIds")?.as_array()?;
    if known.len() > MAX_KNOWN_INVITATIONS {
        return None;
    }
    let known_invitation_ids = known
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|id| is_invitation_id(id))
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(WaitingEntry {
        inviter_key: inviter_key.to_owned(),
        inviter_name,
        known_invitation_ids,
        lapses_at_ms: record.get("lapsesAtMs")?.as_i64()?,
        state: WaitingState::parse(record.get("state")?.as_str()?)?,
    })
}

fn is_invitation_id(id: &str) -> bool {
    id.len() == INVITATION_ID_HEX_CHARS
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The entry for a code from `inviter` redeemed at `now_ms`: the invitations from that inviter
/// already received, so only a later one ends the wait, and the inviter's approval window.
pub(crate) fn entry_for(
    records: &CollaborationRecords,
    inviter: &PersonPublicKey,
    inviter_name: Option<String>,
    now_ms: i64,
) -> WaitingEntry {
    let known_invitation_ids = records
        .inbox
        .entries()
        .filter(|entry| entry.invitation.invitation.inviter() == *inviter)
        .map(|entry| invitation_id_text(&entry.invitation.invitation.id))
        .take(MAX_KNOWN_INVITATIONS)
        .collect();
    WaitingEntry {
        inviter_key: inviter.to_text(),
        inviter_name,
        known_invitation_ids,
        lapses_at_ms: now_ms.saturating_add(MAX_INVITATION_LIFETIME_MS),
        state: WaitingState::Waiting,
    }
}

/// Reads the waiting codes of the active vault on this device.
pub(crate) fn load<R: Runtime>(app: &AppHandle<R>) -> Result<WaitingLedger, CollaborationError> {
    let stored = crate::vault::access(app)
        .and_then(|vault| vault.device_entry(WAITING_DEVICE_ENTRY))
        .map_err(CollaborationError::Failed)?;
    Ok(WaitingLedger::parse(stored.as_ref()))
}

/// Applies `change` to the stored waiting codes under the device file lock.
pub(crate) fn update<R: Runtime, T>(
    app: &AppHandle<R>,
    now_ms: i64,
    change: impl FnOnce(&mut WaitingLedger) -> T,
) -> Result<T, CollaborationError> {
    crate::vault::access(app)
        .map_err(CollaborationError::Failed)?
        .update_device_entry(
            WAITING_DEVICE_ENTRY,
            |stored| {
                let mut ledger = WaitingLedger::parse(stored);
                ledger.prune(now_ms);
                let result = change(&mut ledger);
                Ok((ledger.to_value(), result))
            },
            CollaborationError::Failed,
        )
}

/// The codes this device redeemed that still wait for approval.
#[tauri::command]
pub async fn collaboration_waiting_codes<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<WaitingCodeView>, CollaborationError> {
    let now_ms = crate::vault::now_utc().timestamp_millis();
    Ok(load(&app)?.views(now_ms))
}

/// Stops listing the codes redeemed from `inviter_key` as waiting.
#[tauri::command]
pub async fn collaboration_forget_waiting_code<R: Runtime>(
    app: AppHandle<R>,
    inviter_key: String,
) -> Result<(), CollaborationError> {
    PersonPublicKey::from_text(&inviter_key)
        .map_err(|_| CollaborationError::InvalidRequest("the inviter key is malformed".into()))?;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    update(&app, now_ms, |ledger| ledger.forget_inviter(&inviter_key))?;
    super::emit_changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_contacts::PersonKeyPair;

    const NOW: i64 = 1_000_000;

    fn key(seed: u8) -> String {
        PersonKeyPair::from_seed(&[seed; 32])
            .unwrap()
            .public_key()
            .to_text()
    }

    fn entry(seed: u8, lapses_at_ms: i64) -> WaitingEntry {
        WaitingEntry {
            inviter_key: key(seed),
            inviter_name: Some("Alice".to_string()),
            known_invitation_ids: vec!["a".repeat(32)],
            lapses_at_ms,
            state: WaitingState::Waiting,
        }
    }

    #[test]
    fn only_the_inviter_of_a_waiting_code_marks_it_revoked() {
        let mut ledger = WaitingLedger::default();
        ledger.record(code_id('1'), entry(1, NOW + 10), NOW);
        assert!(!ledger.mark_refused(&code_id('1'), &key(2), CodeRefusalReason::Revoked));
        assert!(!ledger.mark_refused(&code_id('2'), &key(1), CodeRefusalReason::Revoked));
        assert_eq!(ledger.views(NOW)[0].state, WaitingState::Waiting);
        assert!(ledger.mark_refused(&code_id('1'), &key(1), CodeRefusalReason::Revoked));
        assert!(!ledger.mark_refused(&code_id('1'), &key(1), CodeRefusalReason::Revoked));
        let restored = WaitingLedger::parse(Some(&ledger.to_value()));
        assert_eq!(restored, ledger);
        assert_eq!(restored.views(NOW)[0].state, WaitingState::Revoked);
        assert!(restored.holds(&code_id('1'), NOW));
        assert!(restored.views(NOW + 10).is_empty());
    }

    #[test]
    fn an_expired_refusal_marks_the_code_expired_and_survives_a_restart() {
        let mut ledger = WaitingLedger::default();
        ledger.record(code_id('1'), entry(1, NOW + 10), NOW);
        assert!(ledger.mark_refused(&code_id('1'), &key(1), CodeRefusalReason::Expired));
        assert!(!ledger.mark_refused(&code_id('1'), &key(1), CodeRefusalReason::Revoked));
        let restored = WaitingLedger::parse(Some(&ledger.to_value()));
        assert_eq!(restored.views(NOW)[0].state, WaitingState::Expired);
        assert_eq!(restored.awaiting_refusal().count(), 0);
    }

    fn code_id(byte: char) -> String {
        byte.to_string().repeat(32)
    }

    #[test]
    fn a_recorded_code_survives_a_store_and_read_and_lists_with_its_verification_code() {
        let mut ledger = WaitingLedger::default();
        ledger.record(code_id('1'), entry(1, NOW + 10), NOW);
        let restored = WaitingLedger::parse(Some(&ledger.to_value()));
        assert_eq!(restored, ledger);
        assert!(restored.holds(&code_id('1'), NOW));
        let views = restored.views(NOW);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].inviter_name.as_deref(), Some("Alice"));
        assert_eq!(
            views[0].verification_code,
            PersonKeyPair::from_seed(&[1; 32])
                .unwrap()
                .public_key()
                .verification_code()
        );
    }

    #[test]
    fn a_newer_code_from_the_same_inviter_replaces_the_earlier_one_and_lapsed_codes_go() {
        let mut ledger = WaitingLedger::default();
        ledger.record(code_id('1'), entry(1, NOW + 10), NOW);
        ledger.record(code_id('2'), entry(1, NOW + 20), NOW);
        assert!(!ledger.holds(&code_id('1'), NOW));
        assert!(ledger.holds(&code_id('2'), NOW));
        assert!(!ledger.holds(&code_id('2'), NOW + 20));
        assert!(ledger.views(NOW + 20).is_empty());
        assert!(ledger.forget_inviter(&key(1)));
        assert!(!ledger.forget_inviter(&key(1)));
    }

    #[test]
    fn a_full_ledger_drops_the_code_that_lapses_first() {
        let mut ledger = WaitingLedger::default();
        for index in 0..MAX_WAITING {
            let seed = u8::try_from(index + 1).unwrap();
            ledger.record(
                format!("{index:032x}"),
                entry(seed, NOW + 100 + i64::from(seed)),
                NOW,
            );
        }
        ledger.record(code_id('f'), entry(200, NOW + 500), NOW);
        assert_eq!(ledger.codes.len(), MAX_WAITING);
        assert!(!ledger.holds(&format!("{:032x}", 0), NOW));
        assert!(ledger.holds(&code_id('f'), NOW));
    }

    #[test]
    fn a_malformed_foreign_or_oversized_stored_entry_reads_as_empty() {
        let good = json!({ "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "state": "waiting" });
        let oversized_known: Vec<String> = (0..=MAX_KNOWN_INVITATIONS)
            .map(|index| format!("{index:032x}"))
            .collect();
        for value in [
            json!(null),
            json!({ "version": 0, "codes": { code_id('1'): good } }),
            json!({ "version": WAITING_VERSION + 1, "codes": { code_id('1'): good } }),
            json!({ "version": WAITING_VERSION, "codes": {}, "extra": true }),
            json!({ "version": WAITING_VERSION, "codes": { "xyz": good } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": "nope", "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "state": "waiting" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": "x".repeat(MAX_DISPLAY_NAME_BYTES + 1), "knownInvitationIds": [], "lapsesAtMs": 5, "state": "waiting" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": ["ABC"], "lapsesAtMs": 5, "state": "waiting" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": oversized_known, "lapsesAtMs": 5, "state": "waiting" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": "5", "state": "waiting" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "state": "waiting", "extra": 1 } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "extra": 1 } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "state": "declined" } } }),
            json!({ "version": WAITING_VERSION, "codes": { code_id('1'): { "inviterKey": key(1), "inviterName": null, "knownInvitationIds": [], "lapsesAtMs": 5, "state": 1 } } }),
        ] {
            assert_eq!(
                WaitingLedger::parse(Some(&value)),
                WaitingLedger::default(),
                "{value}"
            );
        }
        let many: Map<String, Value> = (0..=MAX_WAITING)
            .map(|index| (format!("{index:032x}"), good.clone()))
            .collect();
        let value = json!({ "version": WAITING_VERSION, "codes": many });
        assert_eq!(WaitingLedger::parse(Some(&value)), WaitingLedger::default());
        let valid = json!({ "version": WAITING_VERSION, "codes": { code_id('1'): good } });
        assert_eq!(WaitingLedger::parse(Some(&valid)).codes.len(), 1);
    }
}
