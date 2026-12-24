//! Which received invitations this device has announced with a system notification.
//!
//! Each presented, pending invitation is announced once per device: the ids already announced
//! live in a native-owned entry of the device preference file, so a restart never repeats one
//! and an invitation that arrived while the app was closed is announced on the first claim
//! after launch. The ledger never replicates; every device of the person announces on its own.
//!
//! A claim reads the person's choices: with invitation notifications off, pending invitations
//! are recorded as announced without a notice, so turning them on later does not replay a
//! backlog; during a Focus phase on this device nothing is announced or recorded, so the
//! notices come once Focus ends; and with notification content hidden, a notice carries
//! neither the scope title nor the inviter's name.

#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use super::CollaborationError;
use super::commands::{active_contact, invitation_id_text, scope_kind_name};
use crate::contacts::collaboration as records_store;
use ganbaru_collaboration::{CollaborationRecords, Receipt, ReceivedInvitation, ReceivedState};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tauri::{AppHandle, Runtime};

/// The device preference entry that holds the announced invitation ids.
pub(crate) const NOTICES_DEVICE_ENTRY: &str = "collaborationNotices";
/// The portable preference that turns invitation notifications on or off.
pub(crate) const NOTIFY_INVITATIONS_PATH: &str =
    "preferences.collaborationInvitationNotificationsEnabled";
/// Invitation notifications are on until turned off.
const NOTIFY_INVITATIONS_DEFAULT: bool = true;
/// The device preference that lets a notice show the scope title and the inviter's name.
pub(crate) const INCLUDE_CONTENT_PATH: &str = "preferences.collaborationNotificationIncludeContent";
/// A notice names nobody until this device opts in, so a locked screen never shows who invited.
const INCLUDE_CONTENT_DEFAULT: bool = false;

/// Version of the ledger shape. A stored ledger of another version is replaced.
const LEDGER_VERSION: u64 = 1;
/// Most announced ids the ledger keeps. A larger stored ledger is replaced, which can repeat a
/// notice but never loses an invitation.
const MAX_NOTICED: usize = 1024;
/// Length of an invitation id in lowercase hex.
const INVITATION_ID_HEX_CHARS: usize = 32;

/// The announced invitation ids with the expiry of each, after which the id is forgotten.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NoticeLedger {
    noticed: BTreeMap<String, i64>,
}

impl NoticeLedger {
    /// Reads the stored entry. A missing, malformed, oversized, or other-version entry reads as
    /// an empty ledger.
    pub(crate) fn parse(value: Option<&Value>) -> Self {
        value.and_then(Self::try_parse).unwrap_or_default()
    }

    fn try_parse(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        if record.len() != 2 || record.get("version")?.as_u64()? != LEDGER_VERSION {
            return None;
        }
        let stored = record.get("noticed")?.as_object()?;
        if stored.len() > MAX_NOTICED {
            return None;
        }
        let mut noticed = BTreeMap::new();
        for (id, expires_at_ms) in stored {
            if !is_invitation_id(id) {
                return None;
            }
            noticed.insert(id.clone(), expires_at_ms.as_i64()?);
        }
        Some(Self { noticed })
    }

    /// The entry to store.
    pub(crate) fn to_value(&self) -> Value {
        let noticed: Map<String, Value> = self
            .noticed
            .iter()
            .map(|(id, expires_at_ms)| (id.clone(), json!(expires_at_ms)))
            .collect();
        json!({ "version": LEDGER_VERSION, "noticed": noticed })
    }

    fn prune(&mut self, now_ms: i64) {
        self.noticed
            .retain(|_, expires_at_ms| *expires_at_ms > now_ms);
    }

    fn record(&mut self, candidate: &NoticeCandidate) {
        if self.noticed.len() < MAX_NOTICED {
            self.noticed
                .insert(candidate.id.clone(), candidate.expires_at_ms);
        }
    }

    fn contains(&self, id: &str) -> bool {
        self.noticed.contains_key(id)
    }
}

fn is_invitation_id(text: &str) -> bool {
    text.len() == INVITATION_ID_HEX_CHARS
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A received invitation that may be announced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoticeCandidate {
    /// The invitation id in lowercase hex.
    pub(crate) id: String,
    /// When the invitation expires, in Unix milliseconds.
    pub(crate) expires_at_ms: i64,
    /// The scope title the inviter wrote.
    pub(crate) title: String,
    /// The inviter's name when the inviter is an active contact.
    pub(crate) inviter_name: Option<String>,
    /// The kind of the shared scope.
    pub(crate) scope_kind: Option<&'static str>,
}

/// Whether and how a claim may announce invitations now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeGate {
    /// The person turned invitation notifications off.
    Disabled,
    /// A Focus phase is in progress on this device.
    Focus,
    /// Notices may be shown, with or without the scope title and the inviter's name.
    Open { include_content: bool },
}

/// One invitation notice as the interface shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InvitationNoticeView {
    /// The invitation id, which the notification opens.
    pub(crate) id: String,
    /// The scope title, or `None` while notification content is hidden.
    pub(crate) title: Option<String>,
    /// The inviter's contact name, or `None` while content is hidden or the inviter is no
    /// active contact.
    pub(crate) inviter_name: Option<String>,
    /// The kind of the shared scope.
    pub(crate) scope_kind: Option<&'static str>,
}

/// The invitations of `records` that a notice may announce at `now_ms`: presented, pending,
/// and unexpired. Held and dropped invitations are never announced.
pub(crate) fn announceable(
    records: &CollaborationRecords,
    now_ms: i64,
) -> impl Iterator<Item = &ReceivedInvitation> {
    records.inbox.entries().filter(move |entry| {
        matches!(entry.receipt, Receipt::Presented { .. })
            && entry.state == ReceivedState::Pending
            && entry.invitation.invitation.expires_at_ms > now_ms
    })
}

/// The candidate `entry` makes, with the inviter's contact name when `inviter_name` has one.
pub(crate) fn candidate_of(
    entry: &ReceivedInvitation,
    inviter_name: Option<String>,
) -> NoticeCandidate {
    let offered = &entry.invitation.invitation;
    NoticeCandidate {
        id: invitation_id_text(&offered.id),
        expires_at_ms: offered.expires_at_ms,
        title: offered.title.clone(),
        inviter_name,
        scope_kind: offered.scope_kind().map(scope_kind_name),
    }
}

/// Claims the notices `gate` allows among `candidates` at `now_ms` and records them in
/// `ledger`. Each candidate is announced once; expired ids are forgotten first.
pub(crate) fn claim(
    ledger: &mut NoticeLedger,
    candidates: &[NoticeCandidate],
    gate: NoticeGate,
    now_ms: i64,
) -> Vec<InvitationNoticeView> {
    ledger.prune(now_ms);
    let include_content = match gate {
        NoticeGate::Focus => return Vec::new(),
        NoticeGate::Disabled => {
            for candidate in candidates {
                ledger.record(candidate);
            }
            return Vec::new();
        }
        NoticeGate::Open { include_content } => include_content,
    };
    let mut notices = Vec::new();
    for candidate in candidates {
        if candidate.expires_at_ms <= now_ms || ledger.contains(&candidate.id) {
            continue;
        }
        ledger.record(candidate);
        notices.push(InvitationNoticeView {
            id: candidate.id.clone(),
            title: include_content.then(|| candidate.title.clone()),
            inviter_name: candidate.inviter_name.clone().filter(|_| include_content),
            scope_kind: candidate.scope_kind,
        });
    }
    notices
}

/// Reads a notification preference at `path` from the preference view, or `default` when it is
/// unset or not a boolean.
fn preference(view: &Value, path: &str, default: bool) -> bool {
    crate::vault::preferences::value_at(view, path)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

/// The received invitations this device has not announced yet, recorded as announced. The
/// interface shows one system notification per returned notice with
/// `show_collaboration_notification`; an empty list means nothing to announce now, including
/// while notifications are off or a Focus phase runs on this device.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_claim_invitation_notices<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<InvitationNoticeView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let records = records_store::load(&pool).await?;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    let mut candidates = Vec::new();
    for entry in announceable(&records, now_ms) {
        let inviter = entry.invitation.invitation.inviter();
        let name = active_contact(&pool, &inviter)
            .await?
            .map(|contact| contact.display_name);
        candidates.push(candidate_of(entry, name));
    }
    let view = crate::vault::preferences::effective_view(&app).await?;
    let gate = if !preference(&view, NOTIFY_INVITATIONS_PATH, NOTIFY_INVITATIONS_DEFAULT) {
        NoticeGate::Disabled
    } else if crate::pomodoro::native_runtime::focus_phase_activity(&app)
        .await
        .is_some()
    {
        NoticeGate::Focus
    } else {
        NoticeGate::Open {
            include_content: preference(&view, INCLUDE_CONTENT_PATH, INCLUDE_CONTENT_DEFAULT),
        }
    };
    crate::vault::preferences::update_native_device_entry(
        &app,
        NOTICES_DEVICE_ENTRY,
        |stored| {
            let mut ledger = NoticeLedger::parse(stored);
            let notices = claim(&mut ledger, &candidates, gate, now_ms);
            Ok((ledger.to_value(), notices))
        },
        CollaborationError::from,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn candidate(byte: char, expires_at_ms: i64) -> NoticeCandidate {
        NoticeCandidate {
            id: byte.to_string().repeat(INVITATION_ID_HEX_CHARS),
            expires_at_ms,
            title: "Garden plan".to_string(),
            inviter_name: Some("Alice".to_string()),
            scope_kind: Some("project"),
        }
    }

    const OPEN: NoticeGate = NoticeGate::Open {
        include_content: true,
    };

    #[test]
    fn each_invitation_is_announced_once_even_after_the_ledger_is_stored_and_read_again() {
        let candidates = [candidate('a', NOW + 10), candidate('b', NOW + 20)];
        let mut ledger = NoticeLedger::default();
        let first = claim(&mut ledger, &candidates, OPEN, NOW);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].title.as_deref(), Some("Garden plan"));
        assert_eq!(first[0].inviter_name.as_deref(), Some("Alice"));

        let mut restored = NoticeLedger::parse(Some(&ledger.to_value()));
        assert_eq!(restored, ledger);
        assert!(claim(&mut restored, &candidates, OPEN, NOW + 1).is_empty());

        let later = [candidate('a', NOW + 10), candidate('c', NOW + 30)];
        let next = claim(&mut restored, &later, OPEN, NOW + 2);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "c".repeat(32));
    }

    #[test]
    fn an_unset_view_notifies_without_names_until_the_device_opts_in() {
        let unset = json!({});
        assert!(preference(
            &unset,
            NOTIFY_INVITATIONS_PATH,
            NOTIFY_INVITATIONS_DEFAULT
        ));
        assert!(!preference(
            &unset,
            INCLUDE_CONTENT_PATH,
            INCLUDE_CONTENT_DEFAULT
        ));
        let malformed =
            json!({ "preferences": { "collaborationNotificationIncludeContent": "yes" } });
        assert!(!preference(
            &malformed,
            INCLUDE_CONTENT_PATH,
            INCLUDE_CONTENT_DEFAULT
        ));
        let opted_in =
            json!({ "preferences": { "collaborationNotificationIncludeContent": true } });
        assert!(preference(
            &opted_in,
            INCLUDE_CONTENT_PATH,
            INCLUDE_CONTENT_DEFAULT
        ));
    }

    #[test]
    fn hidden_content_keeps_the_kind_and_drops_the_title_and_the_inviter() {
        let mut ledger = NoticeLedger::default();
        let gate = NoticeGate::Open {
            include_content: false,
        };
        let notices = claim(&mut ledger, &[candidate('a', NOW + 10)], gate, NOW);
        assert_eq!(
            notices,
            [InvitationNoticeView {
                id: "a".repeat(32),
                title: None,
                inviter_name: None,
                scope_kind: Some("project"),
            }]
        );
    }

    #[test]
    fn focus_defers_every_notice_and_records_none() {
        let candidates = [candidate('a', NOW + 10)];
        let mut ledger = NoticeLedger::default();
        assert!(claim(&mut ledger, &candidates, NoticeGate::Focus, NOW).is_empty());
        assert_eq!(ledger, NoticeLedger::default());
        assert_eq!(claim(&mut ledger, &candidates, OPEN, NOW + 1).len(), 1);
    }

    #[test]
    fn turned_off_notifications_record_the_backlog_so_turning_them_on_replays_nothing() {
        let candidates = [candidate('a', NOW + 10)];
        let mut ledger = NoticeLedger::default();
        assert!(claim(&mut ledger, &candidates, NoticeGate::Disabled, NOW).is_empty());
        assert!(claim(&mut ledger, &candidates, OPEN, NOW + 1).is_empty());
        let fresh = [candidate('a', NOW + 10), candidate('b', NOW + 10)];
        assert_eq!(claim(&mut ledger, &fresh, OPEN, NOW + 2).len(), 1);
    }

    #[test]
    fn expired_ids_are_forgotten_and_expired_candidates_never_announced() {
        let mut ledger = NoticeLedger::default();
        claim(&mut ledger, &[candidate('a', NOW + 10)], OPEN, NOW);
        assert!(claim(&mut ledger, &[candidate('b', NOW)], OPEN, NOW + 10).is_empty());
        assert_eq!(ledger, NoticeLedger::default());
    }

    #[test]
    fn a_full_ledger_still_announces_and_never_grows_past_its_bound() {
        let mut ledger = NoticeLedger::default();
        let many: Vec<NoticeCandidate> = (0..=MAX_NOTICED)
            .map(|index| NoticeCandidate {
                id: format!("{index:032x}"),
                ..candidate('a', NOW + 10)
            })
            .collect();
        assert_eq!(claim(&mut ledger, &many, OPEN, NOW).len(), MAX_NOTICED + 1);
        assert_eq!(ledger.noticed.len(), MAX_NOTICED);
    }

    #[test]
    fn a_malformed_or_foreign_stored_ledger_reads_as_empty() {
        let id = "a".repeat(32);
        for value in [
            json!(null),
            json!([]),
            json!({ "version": 2, "noticed": {} }),
            json!({ "version": 1, "noticed": { "A".repeat(32): 5 } }),
            json!({ "version": 1, "noticed": { "abc": 5 } }),
            json!({ "version": 1, "noticed": { id.clone(): "5" } }),
            json!({ "version": 1, "noticed": {}, "extra": true }),
        ] {
            assert_eq!(NoticeLedger::parse(Some(&value)), NoticeLedger::default());
        }
        let oversized: Map<String, Value> = (0..=MAX_NOTICED)
            .map(|index| (format!("{index:032x}"), json!(5)))
            .collect();
        let value = json!({ "version": 1, "noticed": oversized });
        assert_eq!(NoticeLedger::parse(Some(&value)), NoticeLedger::default());
        assert_eq!(NoticeLedger::parse(None), NoticeLedger::default());
    }
}
