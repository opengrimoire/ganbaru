//! Invitation codes, their redemption, and the inviter's approval.

use super::fixtures::{DAY, NOW, card, person};
use crate::code::{
    CODE_REFUSAL_BYTES, CODE_TEXT_PREFIX, CODE_VERSION, CodeBook, CodeRefusal, CodeRefusalReason,
    CodeState, InvitationCode, IssuedCode, MAX_CODE_BYTES, MAX_REDEMPTION_BYTES, Redemption,
};
use crate::error::CollaborationError;
use crate::limits::{MAX_INVITATION_LIFETIME_MS, MAX_OPEN_CODES};
use crate::message::{
    code_refusal_message, read_code_refusal, read_redemption, redemption_message,
};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::mailbox::{MAX_MAILBOX_BODY_BYTES, MailboxError, MailboxMessageKind};

struct Parties {
    inviter: PersonKeyPair,
    redeemer: PersonKeyPair,
    book: CodeBook,
    code: InvitationCode,
}

fn parties() -> Parties {
    let inviter = person();
    let mut book = CodeBook::new();
    let code = book
        .issue(&card(&inviter, false), &inviter, DAY, NOW)
        .unwrap();
    Parties {
        inviter,
        redeemer: person(),
        book,
        code,
    }
}

fn redemption(parties: &Parties, code: &InvitationCode) -> Redemption {
    Redemption::create(
        code,
        &card(&parties.redeemer, false),
        &parties.redeemer,
        NOW + 1,
    )
    .unwrap()
}

#[test]
/// Invariants 9 and 11: only the redeemer can deliver their redemption.
fn a_redemption_travels_in_a_mailbox_message_from_its_redeemer() {
    let parties = parties();
    let redemption = redemption(&parties, &parties.code);
    assert!(redemption.encode().len() <= MAX_MAILBOX_BODY_BYTES);
    let message = redemption_message(&redemption, NOW + 1).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::CodeRedemption);
    assert_eq!(message.sender, parties.redeemer.public_key());
    assert_eq!(read_redemption(&message, NOW + 1).unwrap(), redemption);

    let mut forwarded = message.clone();
    forwarded.sender = parties.inviter.public_key();
    assert_eq!(
        read_redemption(&forwarded, NOW + 1).err(),
        Some(CollaborationError::WrongSender)
    );
    let mut mislabeled = message;
    mislabeled.kind = MailboxMessageKind::Invitation;
    assert_eq!(
        read_redemption(&mislabeled, NOW + 1).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::Invitation
        )))
    );
}

#[test]
fn a_code_round_trips_and_carries_the_inviters_card() {
    let parties = parties();
    let bytes = parties.code.encode();
    assert!(bytes.len() <= MAX_CODE_BYTES);
    assert_eq!(InvitationCode::decode(&bytes).unwrap(), parties.code);
    let text = parties.code.to_text();
    assert!(text.starts_with(CODE_TEXT_PREFIX));
    let decoded = InvitationCode::from_text(&text).unwrap();
    assert_eq!(decoded.inviter(), parties.inviter.public_key());
    decoded.check_current(NOW).unwrap();
    assert_eq!(
        decoded.check_current(NOW + DAY).err(),
        Some(CollaborationError::Expired)
    );
    assert!(InvitationCode::from_text(&text.replacen(CODE_TEXT_PREFIX, "GANBI-", 1)).is_err());
}

#[test]
/// Invariant 9: a code admits nobody until the inviter approves.
fn a_redemption_waits_for_approval_and_yields_only_the_redeemers_card() {
    let mut parties = parties();
    let redemption = redemption(&parties, &parties.code);
    let bytes = redemption.encode();
    assert!(bytes.len() <= MAX_REDEMPTION_BYTES);
    let decoded = Redemption::decode(&bytes).unwrap();
    assert_eq!(decoded, redemption);

    let pending = parties.book.redeem(&decoded, NOW + 2).unwrap();
    assert_eq!(pending.code_id, parties.code.id);
    assert_eq!(
        pending.redeemer.card.public_key,
        parties.redeemer.public_key()
    );
    let record = parties.book.records().next().unwrap();
    assert!(matches!(record.state, CodeState::Redeemed { .. }));

    let approved = parties.book.approve(&parties.code.id, NOW + 3).unwrap();
    assert_eq!(approved.card.public_key, parties.redeemer.public_key());
    assert_eq!(
        parties.book.records().next().unwrap().state,
        CodeState::Approved {
            redeemer: parties.redeemer.public_key()
        }
    );
    assert_eq!(
        parties.book.approve(&parties.code.id, NOW + 4).err(),
        Some(CollaborationError::NotPending)
    );
}

#[test]
/// Invariant 9: a code is single use.
fn a_code_is_redeemed_at_most_once() {
    let mut parties = parties();
    let first = redemption(&parties, &parties.code);
    parties.book.redeem(&first, NOW + 2).unwrap();
    assert_eq!(
        parties.book.redeem(&first, NOW + 3).err(),
        Some(CollaborationError::Replayed)
    );
    let other = person();
    let second = Redemption::create(&parties.code, &card(&other, false), &other, NOW + 1).unwrap();
    assert_eq!(
        parties.book.redeem(&second, NOW + 3).err(),
        Some(CollaborationError::Replayed)
    );
    parties.book.decline(&parties.code.id).unwrap();
    assert_eq!(
        parties.book.redeem(&second, NOW + 4).err(),
        Some(CollaborationError::Replayed)
    );
    assert_eq!(
        parties.book.approve(&parties.code.id, NOW + 4).err(),
        Some(CollaborationError::NotPending)
    );
}

#[test]
/// Invariants 9 and 11: a guessed token neither redeems nor burns the code.
fn a_wrong_token_leaves_the_code_redeemable() {
    let mut parties = parties();
    let mut guessed = parties.code.clone();
    guessed.token[0] ^= 1;
    let wrong = redemption(&parties, &guessed);
    assert_eq!(
        parties.book.redeem(&wrong, NOW + 2).err(),
        Some(CollaborationError::WrongToken)
    );
    assert_eq!(
        parties.book.records().next().unwrap().state,
        CodeState::Issued
    );
    let right = redemption(&parties, &parties.code);
    parties.book.redeem(&right, NOW + 2).unwrap();
}

#[test]
/// Invariant 9.
fn a_redemption_must_name_the_codes_inviter() {
    let mut parties = parties();
    let mut redemption = redemption(&parties, &parties.code);
    redemption.inviter = person().public_key();
    assert_eq!(
        parties.book.redeem(&redemption, NOW + 2).err(),
        Some(CollaborationError::WrongInviter)
    );
}

#[test]
/// Invariant 9.
fn expired_revoked_and_unknown_codes_cannot_be_redeemed() {
    let mut parties = parties();
    let redemption = redemption(&parties, &parties.code);
    assert_eq!(
        parties
            .book
            .redeem(&redemption, parties.code.expires_at_ms)
            .err(),
        Some(CollaborationError::Expired)
    );
    parties.book.revoke(&parties.code.id).unwrap();
    assert_eq!(
        parties.book.redeem(&redemption, NOW + 2).err(),
        Some(CollaborationError::Revoked)
    );
    let mut empty = CodeBook::new();
    assert_eq!(
        empty.redeem(&redemption, NOW + 2).err(),
        Some(CollaborationError::Unknown)
    );
}

#[test]
fn revoking_a_redeemed_code_names_the_waiting_redeemer() {
    let mut parties = parties();
    let redemption = redemption(&parties, &parties.code);
    let unredeemed = parties
        .book
        .issue(&card(&parties.inviter, false), &parties.inviter, DAY, NOW)
        .unwrap();
    assert_eq!(parties.book.revoke(&unredeemed.id), Ok(None));
    parties.book.redeem(&redemption, NOW + 2).unwrap();
    let waiting = parties.book.revoke(&parties.code.id).unwrap().unwrap();
    assert_eq!(waiting.card.public_key, parties.redeemer.public_key());
    assert_eq!(
        parties.book.revoke(&parties.code.id),
        Err(CollaborationError::NotPending)
    );
}

#[test]
fn only_a_holder_of_a_revoked_code_is_answered_with_a_refusal() {
    let mut parties = parties();
    let redemption = redemption(&parties, &parties.code);
    assert!(!parties.book.answers_revoked(&redemption));
    parties.book.revoke(&parties.code.id).unwrap();
    assert!(parties.book.answers_revoked(&redemption));

    let mut guessed = redemption.clone();
    guessed.token[0] ^= 1;
    assert!(!parties.book.answers_revoked(&guessed));
    let mut elsewhere = redemption.clone();
    elsewhere.inviter = person().public_key();
    assert!(!parties.book.answers_revoked(&elsewhere));
    let mut own = redemption.clone();
    own.redeemer_card = card(&parties.inviter, false);
    assert!(!parties.book.answers_revoked(&own));
    assert!(!CodeBook::new().answers_revoked(&redemption));

    let mut redeemed = CodeBook::new();
    let code = redeemed
        .issue(&card(&parties.inviter, false), &parties.inviter, DAY, NOW)
        .unwrap();
    let pending = Redemption::create(
        &code,
        &card(&parties.redeemer, false),
        &parties.redeemer,
        NOW + 1,
    )
    .unwrap();
    redeemed.redeem(&pending, NOW + 2).unwrap();
    assert!(!redeemed.answers_revoked(&pending));
    assert!(
        redeemed.held_code(&pending).is_some(),
        "a holder of a code that is not revoked still finds it"
    );
    assert!(parties.book.held_code(&guessed).is_none());
    assert!(parties.book.held_code(&own).is_none());
}

#[test]
fn a_code_refusal_travels_from_the_inviter_with_a_fixed_body() {
    let parties = parties();
    let refusal = CodeRefusal {
        code_id: parties.code.id,
        reason: CodeRefusalReason::Revoked,
    };
    let bytes = refusal.encode();
    assert_eq!(bytes.len(), CODE_REFUSAL_BYTES);
    assert_eq!(CodeRefusal::decode(&bytes), Ok(refusal));
    let expired = CodeRefusal {
        reason: CodeRefusalReason::Expired,
        ..refusal
    };
    assert_eq!(CodeRefusal::decode(&expired.encode()), Ok(expired));

    let message = code_refusal_message(&refusal, parties.inviter.public_key(), NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::CodeRefusal);
    assert_eq!(message.sender, parties.inviter.public_key());
    assert_eq!(read_code_refusal(&message, NOW + 1), Ok(refusal));
    assert_eq!(
        read_code_refusal(&message, message.expires_at_ms).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
    let mut mislabeled = message.clone();
    mislabeled.kind = MailboxMessageKind::CodeRedemption;
    assert_eq!(
        read_code_refusal(&mislabeled, NOW + 1).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::CodeRedemption
        )))
    );

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(CodeRefusal::decode(&trailing).is_err());
    assert!(CodeRefusal::decode(&bytes[..bytes.len() - 1]).is_err());
    assert!(CodeRefusal::decode(&[]).is_err());
    let mut version = bytes.clone();
    version[0] = CODE_VERSION + 1;
    assert_eq!(
        CodeRefusal::decode(&version),
        Err(CollaborationError::Version)
    );
    for reason in [0, 3, u8::MAX] {
        let mut unknown = bytes.clone();
        unknown[CODE_REFUSAL_BYTES - 1] = reason;
        assert!(CodeRefusal::decode(&unknown).is_err());
    }
}

#[test]
/// Invariant 9.
fn an_unanswered_redemption_lapses() {
    let mut parties = parties();
    let redemption = redemption(&parties, &parties.code);
    parties.book.redeem(&redemption, NOW + 2).unwrap();
    assert_eq!(
        parties
            .book
            .approve(&parties.code.id, NOW + 2 + MAX_INVITATION_LIFETIME_MS)
            .err(),
        Some(CollaborationError::Expired)
    );
}

#[test]
/// Invariant 11: the open code cap cannot be held forever.
fn ignored_redemptions_stop_counting_as_open_once_they_lapse() {
    let parties = parties();
    let own = card(&parties.inviter, false);
    let mut book = CodeBook::new();
    for _ in 0..MAX_OPEN_CODES {
        let code = book.issue(&own, &parties.inviter, DAY, NOW).unwrap();
        book.redeem(&redemption(&parties, &code), NOW + 1).unwrap();
    }
    let later = NOW + 1 + MAX_INVITATION_LIFETIME_MS;
    assert_eq!(
        book.issue(&own, &parties.inviter, DAY, later - 1).err(),
        Some(CollaborationError::Limit)
    );
    book.issue(&own, &parties.inviter, DAY, later).unwrap();
}

#[test]
/// Invariant 9.
fn the_inviter_cannot_redeem_their_own_code() {
    let parties = parties();
    assert_eq!(
        Redemption::create(
            &parties.code,
            &card(&parties.inviter, false),
            &parties.inviter,
            NOW
        )
        .err(),
        Some(CollaborationError::NamesOwner)
    );
    assert_eq!(
        Redemption::create(
            &parties.code,
            &card(&person(), false),
            &parties.redeemer,
            NOW
        )
        .err(),
        Some(CollaborationError::CardMismatch)
    );
}

#[test]
/// Invariant 11.
fn codes_are_issued_with_the_own_card_a_bounded_lifetime_and_a_limit() {
    let inviter = person();
    let own = card(&inviter, false);
    let mut book = CodeBook::new();
    assert_eq!(
        book.issue(&card(&person(), false), &inviter, DAY, NOW)
            .err(),
        Some(CollaborationError::CardMismatch)
    );
    for lifetime_ms in [0, MAX_INVITATION_LIFETIME_MS + 1] {
        assert_eq!(
            book.issue(&own, &inviter, lifetime_ms, NOW).err(),
            Some(CollaborationError::Lifetime)
        );
    }
    for _ in 0..MAX_OPEN_CODES {
        book.issue(&own, &inviter, DAY, NOW).unwrap();
    }
    assert_eq!(
        book.issue(&own, &inviter, DAY, NOW).err(),
        Some(CollaborationError::Limit)
    );
    book.issue(&own, &inviter, DAY, NOW + DAY).unwrap();

    let records: Vec<IssuedCode> = book.records().cloned().collect();
    let restored = CodeBook::from_records(records.clone()).unwrap();
    assert_eq!(restored, book);
    let mut repeated = records;
    repeated.push(repeated[0].clone());
    assert_eq!(
        CodeBook::from_records(repeated).err(),
        Some(CollaborationError::Duplicate)
    );
}

#[test]
/// Invariant 11.
fn tampered_or_malformed_codes_and_redemptions_are_refused() {
    let parties = parties();
    let mut code = parties.code.clone();
    code.token[0] ^= 1;
    assert_eq!(
        InvitationCode::decode(&code.encode()).err(),
        Some(CollaborationError::Signature)
    );
    let mut code = parties.code.clone();
    code.expires_at_ms += DAY;
    assert_eq!(
        InvitationCode::decode(&code.encode()).err(),
        Some(CollaborationError::Signature)
    );
    let bytes = parties.code.encode();
    for length in 0..bytes.len() {
        assert!(InvitationCode::decode(&bytes[..length]).is_err());
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(InvitationCode::decode(&trailing).is_err());
    assert!(InvitationCode::decode(&vec![0u8; MAX_CODE_BYTES + 1]).is_err());

    let mut redemption = redemption(&parties, &parties.code);
    redemption.created_at_ms += 1;
    assert_eq!(
        Redemption::decode(&redemption.encode()).err(),
        Some(CollaborationError::Signature)
    );
    let bytes = self::redemption(&parties, &parties.code).encode();
    for length in 0..bytes.len() {
        assert!(Redemption::decode(&bytes[..length]).is_err());
    }
    let mut trailing = bytes;
    trailing.push(0);
    assert!(Redemption::decode(&trailing).is_err());
    assert!(Redemption::decode(&vec![0u8; MAX_REDEMPTION_BYTES + 1]).is_err());
}
