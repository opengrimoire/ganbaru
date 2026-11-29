//! Telling the redeemer of a code that the inviter revoked it.
//!
//! When the inviter revokes a code someone redeemed, or a redemption arrives for a code the
//! inviter already revoked, the issuing device sends a code refusal to the redeemer's mailbox,
//! so the redeemer's Received list says the code was revoked instead of waiting for an approval
//! that never comes. The refusal answers one signed redemption that carried the code's token, so
//! a stranger who never held the code learns nothing and cannot make the inviter send more than
//! the redemptions it sends. Sending is best effort: a refusal that cannot be delivered leaves
//! the redeemer waiting until the approval window lapses, as before.
//!
//! On the redeemer's device the mailbox pass collects each refusal and applies it to the
//! waiting ledger after the pass, marking a waiting code revoked only when the refusal's sender
//! is the inviter the code was redeemed from.

use super::code_id_text;
use crate::collaboration::pass::{PassContext, deposit_to_address};
#[cfg(desktop)]
use crate::collaboration::waiting;
use ganbaru_collaboration::{
    CodeId, CodeRefusal, ContactAddress, code_refusal_message, read_code_refusal,
};
use ganbaru_contacts::{PersonKeyPair, SignedCard};
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use std::sync::Mutex;
#[cfg(desktop)]
use tauri::{AppHandle, Runtime};

/// Most refusals one pass collects; the waiting ledger holds no more codes than this.
const MAX_REFUSALS_PER_PASS: usize = 64;

/// One admitted refusal: the code id and the sender's person key, both as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReceivedRefusal {
    pub(crate) code_id: String,
    pub(crate) inviter_key: String,
}

/// The code refusals one mailbox pass admitted, applied to the waiting ledger after the pass.
#[derive(Debug, Default)]
pub(crate) struct CodeRefusals {
    received: Mutex<Vec<ReceivedRefusal>>,
}

impl CodeRefusals {
    fn push(&self, refusal: ReceivedRefusal) {
        let Ok(mut received) = self.received.lock() else {
            eprintln!("collaboration: the code refusal list is poisoned");
            return;
        };
        if received.len() < MAX_REFUSALS_PER_PASS && !received.contains(&refusal) {
            received.push(refusal);
        }
    }

    /// The refusals collected so far, leaving none behind.
    #[cfg(desktop)]
    pub(crate) fn take(&self) -> Vec<ReceivedRefusal> {
        self.received
            .lock()
            .map(|mut received| std::mem::take(&mut *received))
            .unwrap_or_default()
    }
}

/// Sends the refusal of code `id`, signed by the inviter `key`, to the mailbox `redeemer`
/// publishes. Failures are logged: the redeemer then waits until the approval window lapses.
pub(crate) async fn send_refusal(
    key: &PersonKeyPair,
    redeemer: &SignedCard,
    id: &CodeId,
    now_ms: i64,
) {
    if let Err(error) = try_send_refusal(key, redeemer, id, now_ms).await {
        eprintln!("collaboration: telling the redeemer the code was revoked failed: {error}");
    }
}

async fn try_send_refusal(
    key: &PersonKeyPair,
    redeemer: &SignedCard,
    id: &CodeId,
    now_ms: i64,
) -> Result<(), String> {
    let address = ContactAddress::from_card(redeemer, &redeemer.card.public_key, None)
        .map_err(|error| error.to_string())?;
    let message = code_refusal_message(&CodeRefusal { code_id: *id }, key.public_key(), now_ms)
        .map_err(|error| error.to_string())?;
    deposit_to_address(key, &address, &message).await
}

/// Collects the refusal an opened mailbox `message` carries for the waiting ledger. A malformed
/// or expired one is logged and dropped. Nothing changes until the pass applies it.
pub(crate) fn receive_code_refusal(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    match read_code_refusal(message, context.now.timestamp_millis()) {
        Ok(refusal) => context.code_refusals.push(ReceivedRefusal {
            code_id: code_id_text(&refusal.code_id),
            inviter_key: message.sender.to_text(),
        }),
        Err(error) => eprintln!("collaboration: code refusal refused: {error}"),
    }
    Ok(false)
}

/// Marks the waiting codes the `refusals` name revoked. Returns whether any changed.
#[cfg(desktop)]
pub(crate) fn apply_code_refusals<R: Runtime>(
    app: &AppHandle<R>,
    refusals: &[ReceivedRefusal],
    now_ms: i64,
) -> Result<bool, String> {
    if refusals.is_empty() {
        return Ok(false);
    }
    waiting::update(app, now_ms, |ledger| {
        let mut changed = false;
        for refusal in refusals {
            changed |= ledger.mark_revoked(&refusal.code_id, &refusal.inviter_key);
        }
        changed
    })
    .map_err(|error| format!("{error:?}"))
}
