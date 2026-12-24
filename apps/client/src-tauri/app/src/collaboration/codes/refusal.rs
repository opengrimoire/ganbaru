//! Telling the redeemer of a code that the inviter revoked it or that it expired.
//!
//! When the inviter revokes a code someone redeemed, or a redemption arrives for a code the
//! inviter already revoked or that had expired when the relay took it, the issuing device queues
//! a code refusal for the redeemer's mailbox, so the redeemer's Received list says the code was
//! revoked or expired instead of waiting for an approval that never comes. The refusal answers one signed redemption that carried the code's
//! token, so a stranger who never held the code learns nothing.
//!
//! The redeemer's card names the relay a refusal goes to, and a leaked revoked code lets anyone
//! choose it, so refusals are bounded like any other pre-authentication work: they are sent at
//! the end of a pass, after the mailbox connection closed, at most
//! [`MAX_REFUSALS_SENT_PER_PASS`] per pass, and each code and redeemer is answered at most once
//! while this process runs, so a poll that fails and opens the same redemptions again sends
//! nothing twice. Sending is best effort: a refusal that cannot be delivered leaves the
//! redeemer waiting until the approval window lapses.
//!
//! On the redeemer's device the mailbox pass keeps a refusal only for a code the waiting ledger
//! holds as waiting from the refusal's sender, and applies the kept ones after the pass.

use super::code_id_text;
use crate::collaboration::pass::{PassContext, deposit_to_address};
use crate::collaboration::waiting::{self, WaitingLedger};
use ganbaru_collaboration::{
    CodeId, CodeRefusal, CodeRefusalReason, ContactAddress, code_refusal_message, read_code_refusal,
};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SignedCard};
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Runtime};

/// Most refusals one pass sends; the rest wait for later passes.
pub(crate) const MAX_REFUSALS_SENT_PER_PASS: usize = 4;
/// Most refusals waiting to be sent; a redemption beyond it is not answered.
const MAX_QUEUED_REFUSALS: usize = 16;
/// Most answered codes and redeemers remembered, so none is answered twice.
const MAX_ANSWERED_REFUSALS: usize = 256;
/// Most refusals one pass keeps; the waiting ledger holds no more codes than this.
const MAX_RECEIVED_PER_PASS: usize = 64;

/// A waiting code a refusal may name: the code id and its inviter's person key, both as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpectedRefusal {
    pub(crate) code_id: String,
    pub(crate) inviter_key: String,
}

/// One kept refusal: the waiting code it names and why the inviter refused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReceivedRefusal {
    pub(crate) code: ExpectedRefusal,
    pub(crate) reason: CodeRefusalReason,
}

/// A refusal waiting to be sent: the refused code, why, and the card of the person who
/// redeemed it.
#[derive(Debug, Clone)]
pub(crate) struct QueuedRefusal {
    pub(crate) code_id: CodeId,
    pub(crate) reason: CodeRefusalReason,
    pub(crate) redeemer: SignedCard,
}

/// Where a refusal to send comes from, which decides who gives way when the queue is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefusalCause {
    /// The inviter revoked a code someone had redeemed: sent first, ahead of any other.
    Revoked,
    /// A redemption arrived for a code already revoked or expired: dropped when the queue is
    /// full.
    LateRedemption,
}

#[derive(Debug, Default)]
struct RefusalBook {
    /// The waiting codes this device expects a refusal for, read when the pass started.
    expected: Vec<ExpectedRefusal>,
    received: Vec<ReceivedRefusal>,
    queued: VecDeque<QueuedRefusal>,
    answered: VecDeque<(CodeId, PersonPublicKey)>,
}

impl RefusalBook {
    fn is_known(&self, code_id: &CodeId, redeemer: &PersonPublicKey) -> bool {
        self.answered
            .iter()
            .any(|(id, key)| id == code_id && key == redeemer)
            || self
                .queued
                .iter()
                .any(|kept| kept.code_id == *code_id && kept.redeemer.card.public_key == *redeemer)
    }

    fn remember_answered(&mut self, code_id: CodeId, redeemer: PersonPublicKey) {
        if self.answered.len() >= MAX_ANSWERED_REFUSALS {
            self.answered.pop_front();
        }
        self.answered.push_back((code_id, redeemer));
    }
}

/// The code refusals this device sends and receives. It lives as long as the mailbox pass
/// loop, so the sent ones are remembered across passes; the received ones are taken by each
/// pass.
#[derive(Debug, Default)]
pub(crate) struct CodeRefusals {
    book: Mutex<RefusalBook>,
}

impl CodeRefusals {
    fn book(&self) -> Option<MutexGuard<'_, RefusalBook>> {
        match self.book.lock() {
            Ok(book) => Some(book),
            Err(_) => {
                eprintln!("collaboration: the code refusal book is poisoned");
                None
            }
        }
    }

    /// Queues the refusal of code `code_id` for `redeemer` with `reason`, unless that code and redeemer was
    /// already answered or queued. A refusal for a revocation goes first and pushes out the
    /// last queued one when the queue is full; one for a late redemption is dropped instead.
    pub(crate) fn queue(
        &self,
        code_id: CodeId,
        redeemer: &SignedCard,
        cause: RefusalCause,
        reason: CodeRefusalReason,
    ) {
        let Some(mut book) = self.book() else {
            return;
        };
        if book.is_known(&code_id, &redeemer.card.public_key) {
            return;
        }
        let refusal = QueuedRefusal {
            code_id,
            reason,
            redeemer: redeemer.clone(),
        };
        match cause {
            RefusalCause::Revoked => {
                book.queued.push_front(refusal);
                if book.queued.len() > MAX_QUEUED_REFUSALS {
                    book.queued.pop_back();
                    eprintln!("collaboration: code refusal dropped: too many waiting");
                }
            }
            RefusalCause::LateRedemption if book.queued.len() >= MAX_QUEUED_REFUSALS => {
                eprintln!("collaboration: code refusal dropped: too many waiting");
            }
            RefusalCause::LateRedemption => book.queued.push_back(refusal),
        }
    }

    /// Takes the refusals this pass sends, at most [`MAX_REFUSALS_SENT_PER_PASS`], and records
    /// each as answered before it is sent, so a failed send is never repeated.
    pub(crate) fn take_to_send(&self) -> Vec<QueuedRefusal> {
        let Some(mut book) = self.book() else {
            return Vec::new();
        };
        let count = book.queued.len().min(MAX_REFUSALS_SENT_PER_PASS);
        let batch: Vec<QueuedRefusal> = book.queued.drain(..count).collect();
        for refusal in &batch {
            book.remember_answered(refusal.code_id, refusal.redeemer.card.public_key);
        }
        batch
    }

    /// How many refusals wait to be sent.
    #[cfg(test)]
    pub(crate) fn queued_len(&self) -> usize {
        self.book().map_or(0, |book| book.queued.len())
    }

    /// Starts a pass: the refusals it keeps must name one of the `expected` waiting codes and
    /// its inviter, and refusals a failed earlier pass left behind are dropped.
    pub(crate) fn expect(&self, expected: Vec<ExpectedRefusal>) {
        if let Some(mut book) = self.book() {
            book.expected = expected;
            book.received.clear();
        }
    }

    fn keep(&self, refusal: ReceivedRefusal) {
        let Some(mut book) = self.book() else {
            return;
        };
        if !book.expected.contains(&refusal.code) {
            eprintln!("collaboration: code refusal ignored: no such code waits from its sender");
            return;
        }
        if book.received.len() < MAX_RECEIVED_PER_PASS
            && !book.received.iter().any(|kept| kept.code == refusal.code)
        {
            book.received.push(refusal);
        }
    }

    /// The refusals kept so far, leaving none behind.
    pub(crate) fn take(&self) -> Vec<ReceivedRefusal> {
        self.book()
            .map(|mut book| std::mem::take(&mut book.received))
            .unwrap_or_default()
    }
}

/// The waiting codes in `ledger` a refusal may still mark refused, each with its inviter.
pub(crate) fn expected_refusals(ledger: &WaitingLedger) -> Vec<ExpectedRefusal> {
    ledger
        .awaiting_refusal()
        .map(|(code_id, inviter_key)| ExpectedRefusal {
            code_id: code_id.to_string(),
            inviter_key: inviter_key.to_string(),
        })
        .collect()
}

/// Sends the refusals this pass takes from the queue, signed by `context.key`. It runs after
/// the mailbox connection closed, so a slow or hostile redeemer relay never holds it.
pub(crate) async fn send_queued_refusals(context: &PassContext<'_>) {
    let now_ms = context.now.timestamp_millis();
    for refusal in context.code_refusals.take_to_send() {
        if let Err(error) = send_refusal(
            context.key,
            &refusal.redeemer,
            &refusal.code_id,
            refusal.reason,
            now_ms,
        )
        .await
        {
            eprintln!("collaboration: telling the redeemer the code was refused failed: {error}");
        }
    }
}

async fn send_refusal(
    key: &PersonKeyPair,
    redeemer: &SignedCard,
    id: &CodeId,
    reason: CodeRefusalReason,
    now_ms: i64,
) -> Result<(), String> {
    let address = ContactAddress::from_card(redeemer, &redeemer.card.public_key, None)
        .map_err(|error| error.to_string())?;
    let message = code_refusal_message(
        &CodeRefusal {
            code_id: *id,
            reason,
        },
        key.public_key(),
        now_ms,
    )
    .map_err(|error| error.to_string())?;
    deposit_to_address(key, &address, &message).await
}

/// Keeps the refusal an opened mailbox `message` carries for the waiting ledger, when it names
/// a code waiting from its sender. A malformed, expired, or unexpected one is logged and
/// dropped. Nothing changes until the pass applies it.
pub(crate) fn receive_code_refusal(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    match read_code_refusal(message, context.now.timestamp_millis()) {
        Ok(refusal) => context.code_refusals.keep(ReceivedRefusal {
            code: ExpectedRefusal {
                code_id: code_id_text(&refusal.code_id),
                inviter_key: message.sender.to_text(),
            },
            reason: refusal.reason,
        }),
        Err(error) => eprintln!("collaboration: code refusal refused: {error}"),
    }
    Ok(false)
}

/// Marks the waiting codes the `refusals` name revoked or expired. Returns whether any changed.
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
            changed |= ledger.mark_refused(
                &refusal.code.code_id,
                &refusal.code.inviter_key,
                refusal.reason,
            );
        }
        changed
    })
    .map_err(|error| format!("{error:?}"))
}
