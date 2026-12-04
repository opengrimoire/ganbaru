//! Inbox admission, mailbox content, and poll page checks, without a relay.

use super::*;
use ganbaru_sync_contracts::mailbox::{
    ContactResponseOutcome, MAILBOX_CLOCK_TOLERANCE_MS, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
};

const NOW_MS: i64 = 1_800_000_000_000;

fn person(byte: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[byte; 32]).unwrap()
}

fn request(id: &str) -> MailboxContent {
    MailboxContent::ContactRequest(ContactRequestBody {
        recipient_card_nonce: [7; 16],
        request_id: id.to_string(),
        requester_card: vec![9; 200],
        signature: [3; 64],
    })
}

fn seal(
    content: &MailboxContent,
    sender: &PersonKeyPair,
    mailbox: &MailboxId,
    recipient: &EncryptionKeyPair,
    now_ms: i64,
) -> SealedMailboxMessage {
    content
        .message(sender, now_ms)
        .unwrap()
        .seal(sender, mailbox, &recipient.public_key())
        .unwrap()
}

fn nobody_known(_: &PersonPublicKey) -> bool {
    false
}

#[test]
fn the_inbox_admits_a_message_once_and_decodes_its_content() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sender = person(2);
    let content = request("request-1");
    let sealed = seal(&content, &sender, &mailbox, &recipient, NOW_MS);
    let mut inbox = MailboxInbox::new(mailbox);
    let message = inbox
        .admit(&sealed, &recipient, NOW_MS, nobody_known)
        .unwrap();
    assert_eq!(message.sender, sender.public_key());
    assert_eq!(MailboxContent::of(&message).unwrap(), content);
    assert_eq!(
        inbox.admit(&sealed, &recipient, NOW_MS + 1, nobody_known),
        Err(InboxRefusal::Replayed)
    );
    assert_eq!(inbox.tracked(), 1);
}

#[test]
fn the_inbox_refuses_another_mailbox_another_key_and_messages_outside_their_lifetime() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sender = person(2);
    let sealed = seal(&request("request-1"), &sender, &mailbox, &recipient, NOW_MS);

    let mut elsewhere = MailboxInbox::new(MailboxId::from_bytes([2; 16]));
    assert!(matches!(
        elsewhere.admit(&sealed, &recipient, NOW_MS, nobody_known),
        Err(InboxRefusal::Unreadable(_))
    ));
    let mut inbox = MailboxInbox::new(mailbox);
    let other = EncryptionKeyPair::generate().unwrap();
    assert!(matches!(
        inbox.admit(&sealed, &other, NOW_MS, nobody_known),
        Err(InboxRefusal::Unreadable(_))
    ));
    let late = NOW_MS + MAX_MAILBOX_MESSAGE_LIFETIME_MS;
    assert_eq!(
        inbox.admit(&sealed, &recipient, late, nobody_known),
        Err(InboxRefusal::Unreadable(MailboxError::Expired))
    );
    let early = NOW_MS - MAILBOX_CLOCK_TOLERANCE_MS - 1;
    assert_eq!(
        inbox.admit(&sealed, &recipient, early, nobody_known),
        Err(InboxRefusal::Unreadable(MailboxError::Expired))
    );
    assert_eq!(inbox.tracked(), 0);
}

#[test]
fn unknown_senders_are_capped_until_their_messages_lapse_and_known_ones_are_not() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let stranger = person(2);
    let friend = person(3);
    let friend_key = friend.public_key();
    let known = |sender: &PersonPublicKey| *sender == friend_key;
    let mut inbox = MailboxInbox::new(mailbox);
    for index in 0..MAX_UNKNOWN_SENDER_MESSAGES {
        let content = request(&format!("stranger-{index}"));
        let sealed = seal(&content, &stranger, &mailbox, &recipient, NOW_MS);
        inbox.admit(&sealed, &recipient, NOW_MS, known).unwrap();
    }
    let over = seal(
        &request("stranger-over"),
        &stranger,
        &mailbox,
        &recipient,
        NOW_MS,
    );
    assert_eq!(
        inbox.admit(&over, &recipient, NOW_MS, known),
        Err(InboxRefusal::SenderOverQuota)
    );
    for index in 0..=MAX_UNKNOWN_SENDER_MESSAGES {
        let content = request(&format!("friend-{index}"));
        let sealed = seal(&content, &friend, &mailbox, &recipient, NOW_MS);
        inbox.admit(&sealed, &recipient, NOW_MS, known).unwrap();
    }
    // Once the stranger's messages lapse, a new one is admitted and the lapsed ids are gone.
    let later = NOW_MS + MAX_MAILBOX_MESSAGE_LIFETIME_MS;
    let fresh = seal(
        &request("stranger-later"),
        &stranger,
        &mailbox,
        &recipient,
        later,
    );
    inbox.admit(&fresh, &recipient, later, known).unwrap();
    assert_eq!(inbox.tracked(), 1);
}

#[test]
fn the_inbox_bounds_how_many_unknown_senders_it_tracks() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let mut inbox = MailboxInbox::new(mailbox);
    for index in 0..MAX_UNKNOWN_SENDERS {
        let mut seed = [0u8; 32];
        seed[..8].copy_from_slice(&u64::try_from(index).unwrap().to_be_bytes());
        let sender = PersonKeyPair::from_seed(&seed).unwrap();
        let sealed = seal(&request("request-1"), &sender, &mailbox, &recipient, NOW_MS);
        inbox
            .admit(&sealed, &recipient, NOW_MS, nobody_known)
            .unwrap();
    }
    let extra = PersonKeyPair::from_seed(&[0xee; 32]).unwrap();
    let sealed = seal(&request("request-1"), &extra, &mailbox, &recipient, NOW_MS);
    assert_eq!(
        inbox.admit(&sealed, &recipient, NOW_MS, nobody_known),
        Err(InboxRefusal::TooManyUnknownSenders)
    );
    // A known sender still gets through.
    let extra_key = extra.public_key();
    let sealed = seal(&request("request-2"), &extra, &mailbox, &recipient, NOW_MS);
    inbox
        .admit(&sealed, &recipient, NOW_MS, |sender| *sender == extra_key)
        .unwrap();
}

#[test]
fn content_refuses_reserved_kinds_and_malformed_bodies() {
    let sender = person(2);
    let mut message = request("request-1").message(&sender, NOW_MS).unwrap();
    message.body.push(0);
    assert!(matches!(
        MailboxContent::of(&message),
        Err(MailboxError::Codec(_))
    ));
    message.kind = MailboxMessageKind::Invitation;
    assert_eq!(
        MailboxContent::of(&message),
        Err(MailboxError::UnsupportedKind(
            MailboxMessageKind::Invitation
        ))
    );
    let response = MailboxContent::ContactResponse(ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Declined,
    });
    let message = response.message(&sender, NOW_MS).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::ContactResponse);
    assert_eq!(MailboxContent::of(&message).unwrap(), response);
}

fn entry(seq: u64, message: &[u8]) -> RelayMailboxEntry {
    RelayMailboxEntry {
        seq,
        message: encode_relay_bytes(message),
        stored_at_ms: seq * 1_000,
    }
}

#[test]
fn poll_pages_keep_undecodable_entries_and_refuse_disorder_and_overflow() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sealed = seal(
        &request("request-1"),
        &person(2),
        &mailbox,
        &recipient,
        NOW_MS,
    );
    let page = page_of(
        4,
        vec![entry(5, b"garbage"), entry(9, &sealed.encode())],
        false,
    )
    .unwrap();
    assert_eq!(page.last_seq(), Some(9));
    assert!(page.entries[0].sealed.is_err());
    assert_eq!(page.entries[1].sealed.as_ref().unwrap(), &sealed);
    assert_eq!(page.entries[1].stored_at_ms, 9_000);

    let oversized = entry(5, &vec![0; MAX_MAILBOX_MESSAGE_BYTES + 1]);
    assert!(
        page_of(4, vec![oversized], false).unwrap().entries[0]
            .sealed
            .is_err()
    );

    let error = page_of(4, vec![entry(4, b"x")], false).unwrap_err();
    assert_eq!(error.problem, RelayProblem::Refused);
    let error = page_of(4, vec![entry(6, b"x"), entry(6, b"y")], false).unwrap_err();
    assert_eq!(error.problem, RelayProblem::Refused);
    let error = page_of(4, Vec::new(), true).unwrap_err();
    assert_eq!(error.problem, RelayProblem::NoProgress);
    let too_many = (5..)
        .take(MAX_RELAY_MAILBOX_PAGE_MESSAGES + 1)
        .map(|seq| entry(seq, b"x"))
        .collect();
    let error = page_of(4, too_many, false).unwrap_err();
    assert_eq!(error.problem, RelayProblem::Refused);
    assert_eq!(page_of(4, Vec::new(), false).unwrap().last_seq(), None);
}

#[test]
fn a_message_sealed_to_a_card_opens_with_the_person_key_alone() {
    let sender = person(1);
    let recipient = person(2);
    let mailbox = MailboxId::from_bytes([4; 16]);
    let message = request("card").message(&sender, NOW_MS).unwrap();
    let card_key = recipient.encryption_key_pair().public_key();
    let sealed = seal_for_contact(&message, &sender, &mailbox, &card_key).unwrap();
    let mut inbox = MailboxInbox::new(mailbox);
    let opened = inbox
        .admit(
            &sealed,
            &person_inbox_key(&recipient).unwrap(),
            NOW_MS,
            nobody_known,
        )
        .unwrap();
    assert_eq!(opened, message);
    assert!(
        matches!(
            MailboxInbox::new(mailbox).admit(
                &sealed,
                &person_inbox_key(&sender).unwrap(),
                NOW_MS,
                nobody_known
            ),
            Err(InboxRefusal::Unreadable(_))
        ),
        "only the person the card names opens it"
    );
}

#[test]
fn the_owner_key_is_the_same_on_every_device_and_differs_per_mailbox() {
    let owner = person(1);
    let first = MailboxId::from_bytes([4; 16]);
    let second = MailboxId::from_bytes([5; 16]);
    let again = PersonKeyPair::from_seed(&[1; 32]).unwrap();
    assert_eq!(
        person_owner_key(&owner, &first).unwrap().public_key(),
        person_owner_key(&again, &first).unwrap().public_key()
    );
    assert_ne!(
        person_owner_key(&owner, &first).unwrap().public_key(),
        person_owner_key(&owner, &second).unwrap().public_key()
    );
    assert_ne!(
        person_owner_key(&owner, &first).unwrap().public_key(),
        person_owner_key(&person(2), &first).unwrap().public_key()
    );
}

fn remembered(ids: impl IntoIterator<Item = (u16, i64)>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (index, expires_at_ms) in ids {
        let mut id = [0u8; MAILBOX_MESSAGE_ID_BYTES];
        id[..2].copy_from_slice(&index.to_be_bytes());
        bytes.extend_from_slice(&id);
        bytes.extend_from_slice(&expires_at_ms.to_be_bytes());
    }
    bytes
}

#[test]
fn a_restored_inbox_refuses_messages_it_admitted_before_the_restart() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sender = person(2);
    let sealed = seal(&request("request-1"), &sender, &mailbox, &recipient, NOW_MS);
    let mut inbox = MailboxInbox::new(mailbox);
    inbox
        .admit(&sealed, &recipient, NOW_MS, nobody_known)
        .unwrap();
    let bytes = inbox.seen_bytes();
    assert_eq!(bytes.len(), INBOX_SEEN_RECORD_BYTES);

    let mut restored = MailboxInbox::restore(mailbox, &bytes, NOW_MS);
    assert_eq!(
        restored.admit(&sealed, &recipient, NOW_MS, nobody_known),
        Err(InboxRefusal::Replayed)
    );
    assert_eq!(restored.seen_bytes(), bytes);
    // Expired ids are dropped on restore.
    let lapsed = MailboxInbox::restore(mailbox, &bytes, NOW_MS + MAX_MAILBOX_MESSAGE_LIFETIME_MS);
    assert_eq!(lapsed.tracked(), 0);
}

#[test]
fn a_restore_of_bytes_of_another_shape_remembers_nothing() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let good = remembered([(1, NOW_MS + 1), (2, NOW_MS + 1)]);
    assert_eq!(MailboxInbox::restore(mailbox, &good, NOW_MS).tracked(), 2);
    let ragged = &good[..good.len() - 1];
    assert_eq!(MailboxInbox::restore(mailbox, ragged, NOW_MS).tracked(), 0);
    let over = remembered(
        (0..=u16::try_from(MAX_INBOX_SEEN_MESSAGES).unwrap()).map(|index| (index, NOW_MS + 1)),
    );
    assert!(over.len() > MAX_INBOX_SEEN_BYTES);
    assert_eq!(MailboxInbox::restore(mailbox, &over, NOW_MS).tracked(), 0);
}

#[test]
fn one_contact_cannot_fill_the_inbox_for_other_senders() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let noisy = person(3);
    let other = person(4);
    let keys = [noisy.public_key(), other.public_key()];
    let known = |sender: &PersonPublicKey| keys.contains(sender);
    let mut inbox = MailboxInbox::new(mailbox);
    for index in 0..MAX_KNOWN_SENDER_MESSAGES {
        let sealed = seal(
            &request(&format!("noisy-{index}")),
            &noisy,
            &mailbox,
            &recipient,
            NOW_MS,
        );
        inbox.admit(&sealed, &recipient, NOW_MS, known).unwrap();
    }
    let over = seal(&request("noisy-over"), &noisy, &mailbox, &recipient, NOW_MS);
    assert_eq!(
        inbox.admit(&over, &recipient, NOW_MS, known),
        Err(InboxRefusal::ContactOverQuota)
    );
    assert_eq!(inbox.tracked(), MAX_KNOWN_SENDER_MESSAGES);
    let sealed = seal(&request("other-1"), &other, &mailbox, &recipient, NOW_MS);
    inbox.admit(&sealed, &recipient, NOW_MS, known).unwrap();
    // The contact's share frees once its messages lapse.
    let later = NOW_MS + MAX_MAILBOX_MESSAGE_LIFETIME_MS;
    let fresh = seal(&request("noisy-later"), &noisy, &mailbox, &recipient, later);
    inbox.admit(&fresh, &recipient, later, known).unwrap();
}

/// An acceptance sealed from `sender` carrying `body` under a fresh message id.
fn acceptance(
    body: &[u8],
    sender: &PersonKeyPair,
    mailbox: &MailboxId,
    recipient: &EncryptionKeyPair,
) -> SealedMailboxMessage {
    MailboxMessage::new(
        MailboxMessageKind::Acceptance,
        sender.public_key(),
        NOW_MS,
        body.to_vec(),
    )
    .unwrap()
    .seal(sender, mailbox, &recipient.public_key())
    .unwrap()
}

#[test]
fn resent_acceptances_are_admitted_again_without_taking_the_senders_share() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let invitee = person(3);
    let invitee_key = invitee.public_key();
    let known = |sender: &PersonPublicKey| *sender == invitee_key;
    let mut inbox = MailboxInbox::new(mailbox);
    inbox
        .admit(
            &acceptance(b"\x01accepted", &invitee, &mailbox, &recipient),
            &recipient,
            NOW_MS,
            known,
        )
        .unwrap();
    for index in 1..MAX_KNOWN_SENDER_MESSAGES {
        let sealed = seal(
            &request(&format!("request-{index}")),
            &invitee,
            &mailbox,
            &recipient,
            NOW_MS,
        );
        inbox.admit(&sealed, &recipient, NOW_MS, known).unwrap();
    }
    for _ in 0..8 {
        let resent = acceptance(b"\x01accepted", &invitee, &mailbox, &recipient);
        let message = inbox.admit(&resent, &recipient, NOW_MS, known).unwrap();
        assert_eq!(message.body, b"\x01accepted");
    }
    assert_eq!(inbox.tracked(), MAX_KNOWN_SENDER_MESSAGES);
    // Another acceptance body still counts against the share.
    assert_eq!(
        inbox.admit(
            &acceptance(b"\x01another", &invitee, &mailbox, &recipient),
            &recipient,
            NOW_MS,
            known
        ),
        Err(InboxRefusal::ContactOverQuota)
    );
    // A sender the application does not know resends past its cap too.
    let stranger = person(4);
    for _ in 0..=MAX_UNKNOWN_SENDER_MESSAGES {
        let resent = acceptance(b"\x01accepted", &stranger, &mailbox, &recipient);
        inbox
            .admit(&resent, &recipient, NOW_MS, nobody_known)
            .unwrap();
    }
    assert_eq!(inbox.tracked(), MAX_KNOWN_SENDER_MESSAGES + 1);
    // The repeat lapses with the acceptance it repeats.
    let later = NOW_MS + MAX_MAILBOX_MESSAGE_LIFETIME_MS;
    let fresh = MailboxMessage::new(
        MailboxMessageKind::Acceptance,
        invitee_key,
        later,
        b"\x01accepted".to_vec(),
    )
    .unwrap()
    .seal(&invitee, &mailbox, &recipient.public_key())
    .unwrap();
    inbox.admit(&fresh, &recipient, later, known).unwrap();
    assert_eq!(inbox.tracked(), 1);
}

#[test]
fn a_saturated_inbox_refuses_even_known_senders_until_ids_lapse() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let friend = person(3);
    let friend_key = friend.public_key();
    let known = |sender: &PersonPublicKey| *sender == friend_key;
    let expires = NOW_MS + 60_000;
    let full = remembered(
        (0..u16::try_from(MAX_INBOX_SEEN_MESSAGES).unwrap()).map(|index| (index, expires)),
    );
    let mut inbox = MailboxInbox::restore(mailbox, &full, NOW_MS);
    assert_eq!(inbox.tracked(), MAX_INBOX_SEEN_MESSAGES);
    let sealed = seal(&request("request-1"), &friend, &mailbox, &recipient, NOW_MS);
    assert_eq!(
        inbox.admit(&sealed, &recipient, NOW_MS, known),
        Err(InboxRefusal::Saturated)
    );
    // The same message is admitted once the remembered ids lapse.
    inbox.admit(&sealed, &recipient, expires, known).unwrap();
    assert_eq!(inbox.tracked(), 1);
}

#[test]
fn a_relay_storage_time_never_runs_past_the_owners_clock() {
    let polled = |stored_at_ms: u64| PolledMessage {
        seq: 1,
        stored_at_ms,
        sealed: Err("unread".to_string()),
    };
    assert_eq!(polled(5_000).received_at_ms(9_000), 5_000);
    assert_eq!(polled(9_000).received_at_ms(9_000), 9_000);
    assert_eq!(polled(12_000).received_at_ms(9_000), 9_000);
    assert_eq!(polled(u64::MAX).received_at_ms(9_000), 9_000);
}

#[test]
fn a_message_newer_than_this_build_is_admitted_for_keeping_only_with_room() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sender = person(2);
    let reserved = MailboxMessage::new(
        MailboxMessageKind::EnrollmentRequest,
        sender.public_key(),
        NOW_MS,
        vec![1, 2, 3],
    )
    .unwrap();
    let newer_body = MailboxMessage::new(
        MailboxMessageKind::Invitation,
        sender.public_key(),
        NOW_MS,
        vec![u8::MAX, 0],
    )
    .unwrap();
    for message in [reserved, newer_body] {
        let sealed = message
            .seal(&sender, &mailbox, &recipient.public_key())
            .unwrap();
        let mut inbox = MailboxInbox::new(mailbox);
        assert_eq!(
            inbox.admit_or_defer(&sealed, &recipient, NOW_MS, nobody_known, false),
            Err(InboxRefusal::Saturated)
        );
        assert_eq!(
            inbox.admit(&sealed, &recipient, NOW_MS, nobody_known),
            Err(InboxRefusal::Saturated)
        );
        assert_eq!(inbox.tracked(), 0);
        assert_eq!(
            inbox.admit_or_defer(&sealed, &recipient, NOW_MS, nobody_known, true),
            Ok(Admitted::Newer(NewerMailboxMessage {
                message_id: message.message_id,
                created_at_ms: message.created_at_ms,
                expires_at_ms: message.expires_at_ms,
                sender: sender.public_key(),
            }))
        );
        assert_eq!(
            inbox.admit_or_defer(&sealed, &recipient, NOW_MS, nobody_known, true),
            Err(InboxRefusal::Replayed)
        );
        assert_eq!(inbox.tracked(), 1);
    }
}

#[test]
fn newer_messages_take_the_sender_share_like_readable_ones() {
    let mailbox = MailboxId::from_bytes([1; 16]);
    let recipient = EncryptionKeyPair::generate().unwrap();
    let sender = person(2);
    let mut inbox = MailboxInbox::new(mailbox);
    for _ in 0..MAX_UNKNOWN_SENDER_MESSAGES {
        let sealed = MailboxMessage::new(
            MailboxMessageKind::ApprovalNotice,
            sender.public_key(),
            NOW_MS,
            vec![1],
        )
        .unwrap()
        .seal(&sender, &mailbox, &recipient.public_key())
        .unwrap();
        assert!(matches!(
            inbox.admit_or_defer(&sealed, &recipient, NOW_MS, nobody_known, true),
            Ok(Admitted::Newer(_))
        ));
    }
    let over = seal(&request("request-1"), &sender, &mailbox, &recipient, NOW_MS);
    assert_eq!(
        inbox.admit_or_defer(&over, &recipient, NOW_MS, nobody_known, true),
        Err(InboxRefusal::SenderOverQuota)
    );
}
