//! Malformed remote input: every body a mailbox carries, its reader, and the pasteable text
//! forms refuse truncation, trailing bytes, and seeded mutation without panicking, and accept
//! only canonical bytes.

use super::checkpoint_grant::grant_for;
use super::child_enroll::{
    grant as child_grant, refusal as child_refusal, request as child_request,
};
use super::fixtures::{DAY, NOW, World, card, person};
use crate::acceptance::SignedAcceptance;
use crate::checkpoint_grant::{CheckpointGrant, checkpoint_grant_message, read_checkpoint_grant};
use crate::child_enroll::{
    ChildCheckpointGrant, ChildEnrollRefusal, ChildEnrollRequest, child_checkpoint_grant_message,
    child_enroll_refusal_message, child_enroll_request_message, read_child_checkpoint_grant,
    read_child_enroll_refusal, read_child_enroll_request,
};
use crate::code::{
    CODE_TEXT_PREFIX, CodeBook, CodeRefusal, CodeRefusalReason, InvitationCode, Redemption,
};
use crate::contact_mail::{read_contact_request, read_contact_response};
use crate::invitation::{INVITATION_TEXT_PREFIX, SignedInvitation};
use crate::message::{
    acceptance_message, code_refusal_message, invitation_message, read_acceptance,
    read_code_refusal, read_invitation, read_redemption, redemption_message,
};
use crate::store::RecordKind;
use crate::transfer::{
    TakingDevice, TransferAnswer, TransferOffer, read_transfer_answer, read_transfer_offer,
    transfer_answer_message, transfer_offer_message,
};
use ganbaru_contacts::request_signature_payload;
use ganbaru_sync_contracts::mailbox::{
    ContactRequestBody, ContactResponseBody, ContactResponseOutcome, MailboxMessage,
    MailboxMessageKind,
};
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};

/// Seeded mutations per body.
const MUTATIONS: usize = 1_000;

/// Re-encodes what a decoder accepted, or `None` when it refused the bytes.
type Reencode<'a> = &'a dyn Fn(&[u8]) -> Option<Vec<u8>>;

/// A reader of an opened mailbox message, `Ok` when it accepted the message.
type ReadMessage<'a> = &'a dyn Fn(&MailboxMessage, i64) -> bool;

/// A xorshift64 generator, so mutation runs repeat exactly.
struct XorShift(u64);

impl XorShift {
    /// The next value.
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value below `bound`, which must not be zero.
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// One seeded mutation of `bytes`: a bit flip, a truncation, an inserted byte, or an
/// overwritten range. `bytes` must not be empty.
fn mutate(bytes: &[u8], random: &mut XorShift) -> Vec<u8> {
    let mut mutated = bytes.to_vec();
    let index = random.below(bytes.len());
    match random.below(4) {
        0 => mutated[index] ^= 1 << random.below(8),
        1 => mutated.truncate(index),
        2 => mutated.insert(index, random.next() as u8),
        _ => {
            let end = (index + 1 + random.below(8)).min(mutated.len());
            let fill = random.next() as u8;
            mutated[index..end].fill(fill);
        }
    }
    mutated
}

/// Asserts that `reencode` accepts `bytes` unchanged, refuses every proper prefix and any
/// trailing bytes, and accepts a seeded mutation only when it re-encodes to the same bytes.
fn assert_body_refused(name: &str, bytes: &[u8], seed: u64, reencode: Reencode<'_>) {
    assert_eq!(reencode(bytes).as_deref(), Some(bytes), "{name} baseline");
    for length in 0..bytes.len() {
        assert_eq!(
            reencode(&bytes[..length]),
            None,
            "{name} truncated to {length}"
        );
    }
    for tail in [&[0u8][..], &[0xff; 9][..]] {
        let padded = [bytes, tail].concat();
        assert_eq!(reencode(&padded), None, "{name} with trailing bytes");
    }
    let mut random = XorShift(seed);
    for round in 0..MUTATIONS {
        let mutated = mutate(bytes, &mut random);
        if let Some(reencoded) = reencode(&mutated) {
            assert_eq!(
                reencoded, mutated,
                "{name} mutation {round} is not canonical"
            );
        }
    }
}

/// Asserts that `read` accepts `message` at [`NOW`], refuses it at the extreme clocks, and
/// never panics on a mutated body, accepting one only when `reencode` finds it canonical.
fn assert_reader_refused(
    name: &str,
    message: &MailboxMessage,
    seed: u64,
    read: ReadMessage<'_>,
    reencode: Reencode<'_>,
) {
    assert!(read(message, NOW), "{name} baseline");
    for now_ms in [i64::MIN, -1, 0, i64::MAX] {
        assert!(!read(message, now_ms), "{name} at {now_ms}");
    }
    let mut random = XorShift(seed);
    for round in 0..MUTATIONS / 4 {
        let mut mutated = message.clone();
        mutated.body = mutate(&message.body, &mut random);
        if read(&mutated, NOW) {
            assert_eq!(
                reencode(&mutated.body).as_ref(),
                Some(&mutated.body),
                "{name} mutation {round} read but is not canonical"
            );
        }
    }
    let mut empty = message.clone();
    empty.body.clear();
    assert!(!read(&empty, NOW), "{name} empty body");
}

/// A contact request body from a fresh requester, with its requester.
fn contact_request() -> (ContactRequestBody, ganbaru_contacts::PersonKeyPair) {
    let requester = person();
    let nonce = [7u8; 16];
    let body = ContactRequestBody {
        recipient_card_nonce: nonce,
        request_id: "request-1".to_string(),
        requester_card: card(&requester, false).bytes,
        signature: requester.sign(&request_signature_payload(&nonce, "request-1")),
    };
    (body, requester)
}

#[test]
fn invitations_acceptances_and_their_readers_refuse_malformed_bodies() {
    let mut world = World::new();
    let issued = world.issue();
    let invitation = issued.invitation.encode();
    let reencode = |bytes: &[u8]| SignedInvitation::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("invitation", &invitation, 0x1a, &reencode);
    let message = invitation_message(&issued.invitation, NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_invitation(message, now).is_ok();
    assert_reader_refused("read_invitation", &message, 0x1b, &read, &reencode);

    let acceptance = world.accept(&issued);
    let reencode = |bytes: &[u8]| SignedAcceptance::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("acceptance", &acceptance.encode(), 0x2a, &reencode);
    let message = acceptance_message(&acceptance, NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_acceptance(message, now).is_ok();
    assert_reader_refused("read_acceptance", &message, 0x2b, &read, &reencode);

    let grant = grant_for(&world, &issued.invitation.invitation);
    let reencode = |bytes: &[u8]| CheckpointGrant::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("checkpoint grant", &grant.encode(), 0x3a, &reencode);
    let message = checkpoint_grant_message(&grant, &issued.invitation.invitation, NOW).unwrap();
    let device = world.guest_device.key.public_key();
    let read = |message: &MailboxMessage, now| {
        read_checkpoint_grant(message, &issued.invitation.invitation, &device, now).is_ok()
    };
    assert_reader_refused("read_checkpoint_grant", &message, 0x3b, &read, &reencode);
}

#[test]
fn child_enrollment_bodies_and_their_readers_refuse_malformed_bodies() {
    let world = World::new();
    let request = child_request(&world);
    let reencode = |bytes: &[u8]| ChildEnrollRequest::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("child enroll request", &request.encode(), 0x4a, &reencode);
    let message = child_enroll_request_message(&request, NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_child_enroll_request(message, now).is_ok();
    assert_reader_refused(
        "read_child_enroll_request",
        &message,
        0x4b,
        &read,
        &reencode,
    );

    let grant = child_grant(&world);
    let reencode = |bytes: &[u8]| ChildCheckpointGrant::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("child checkpoint grant", &grant.encode(), 0x5a, &reencode);
    let message = child_checkpoint_grant_message(&grant, world.owner.public_key(), NOW).unwrap();
    let device = world.guest_device.key.public_key();
    let read =
        |message: &MailboxMessage, now| read_child_checkpoint_grant(message, &device, now).is_ok();
    assert_reader_refused(
        "read_child_checkpoint_grant",
        &message,
        0x5b,
        &read,
        &reencode,
    );

    let refusal = child_refusal(&world);
    let reencode = |bytes: &[u8]| ChildEnrollRefusal::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("child enroll refusal", &refusal.encode(), 0x5c, &reencode);
    let message = child_enroll_refusal_message(&refusal, world.owner.public_key(), NOW).unwrap();
    let read =
        |message: &MailboxMessage, now| read_child_enroll_refusal(message, &device, now).is_ok();
    assert_reader_refused(
        "read_child_enroll_refusal",
        &message,
        0x5d,
        &read,
        &reencode,
    );
}

#[test]
fn transfer_bodies_and_their_readers_refuse_malformed_bodies() {
    let owner = person();
    let candidate = person();
    let offer = TransferOffer::new(
        SpaceId::from_bytes([4; 16]),
        candidate.public_key(),
        DAY,
        NOW,
    )
    .unwrap();
    let reencode = |bytes: &[u8]| TransferOffer::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("transfer offer", &offer.encode(), 0x6a, &reencode);
    let message = transfer_offer_message(&offer, owner.public_key(), NOW).unwrap();
    let own = candidate.public_key();
    let read = |message: &MailboxMessage, now| read_transfer_offer(message, &own, now).is_ok();
    assert_reader_refused("read_transfer_offer", &message, 0x6b, &read, &reencode);

    let reencode = |bytes: &[u8]| {
        TransferAnswer::decode(bytes)
            .ok()
            .map(|v| v.encode().unwrap())
    };
    let declined = TransferAnswer {
        offer: offer.id,
        space: offer.space,
        accept: None,
    };
    assert_body_refused(
        "declined answer",
        &declined.encode().unwrap(),
        0x7a,
        &reencode,
    );
    let accepted = TransferAnswer {
        accept: Some(TakingDevice {
            device_id: "candidate-desktop".to_string(),
            admin_key: AdminKeyPair::from_seed(&[7; 32]).unwrap().public_key(),
            endpoints: vec!["192.168.1.20:43821".to_string(), "10.0.0.2:443".to_string()],
        }),
        ..declined
    };
    assert_body_refused(
        "accepted answer",
        &accepted.encode().unwrap(),
        0x7b,
        &reencode,
    );
    let message = transfer_answer_message(&accepted, &offer, NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_transfer_answer(message, &offer, now).is_ok();
    assert_reader_refused("read_transfer_answer", &message, 0x7c, &read, &reencode);
}

#[test]
fn codes_redemptions_and_their_text_forms_refuse_malformed_input() {
    let inviter = person();
    let redeemer = person();
    let mut book = CodeBook::new();
    let code = book
        .issue(&card(&inviter, false), &inviter, DAY, NOW)
        .unwrap();
    let reencode = |bytes: &[u8]| InvitationCode::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("invitation code", &code.encode(), 0x8a, &reencode);
    let redemption = Redemption::create(&code, &card(&redeemer, false), &redeemer, NOW).unwrap();
    let reencode = |bytes: &[u8]| Redemption::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("redemption", &redemption.encode(), 0x8b, &reencode);
    let message = redemption_message(&redemption, NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_redemption(message, now).is_ok();
    assert_reader_refused("read_redemption", &message, 0x8c, &read, &reencode);
    let refusal = CodeRefusal {
        code_id: code.id,
        reason: CodeRefusalReason::Expired,
    };
    let reencode = |bytes: &[u8]| CodeRefusal::decode(bytes).ok().map(|v| v.encode());
    assert_body_refused("code refusal", &refusal.encode(), 0x8d, &reencode);
    let message = code_refusal_message(&refusal, inviter.public_key(), NOW).unwrap();
    let read = |message: &MailboxMessage, now| read_code_refusal(message, now).is_ok();
    assert_reader_refused("read_code_refusal", &message, 0x8e, &read, &reencode);

    let text = code.to_text();
    assert_eq!(
        InvitationCode::from_text(&format!("  {text}\n")).unwrap(),
        code
    );
    let encoded = text.strip_prefix(CODE_TEXT_PREFIX).unwrap();
    for hostile in [
        String::new(),
        CODE_TEXT_PREFIX.to_string(),
        encoded.to_string(),
        text.to_lowercase(),
        format!("{text}="),
        format!("{text}A"),
        format!("{text}*"),
        text[..text.len() - 1].to_string(),
        format!("{CODE_TEXT_PREFIX}{}", encoded.replace('-', "+")),
        format!("{CODE_TEXT_PREFIX}{}", "A".repeat(1 << 20)),
        format!("{INVITATION_TEXT_PREFIX}{encoded}"),
    ] {
        if hostile != text {
            assert!(
                InvitationCode::from_text(&hostile).is_err(),
                "{hostile:.80}"
            );
        }
    }
    let mut world = World::new();
    let issued = world.issue();
    let text = issued.invitation.to_text();
    assert_eq!(
        SignedInvitation::from_text(&text).unwrap(),
        issued.invitation
    );
    let encoded = text.strip_prefix(INVITATION_TEXT_PREFIX).unwrap();
    for hostile in [
        String::new(),
        INVITATION_TEXT_PREFIX.to_string(),
        format!("{text}="),
        text[..text.len() - 1].to_string(),
        format!("{INVITATION_TEXT_PREFIX}{}", "A".repeat(1 << 20)),
        format!("{CODE_TEXT_PREFIX}{encoded}"),
    ] {
        assert!(
            SignedInvitation::from_text(&hostile).is_err(),
            "{hostile:.80}"
        );
    }
    for hostile in ["", "Issued", "issued ", "issued:", "\u{0}"] {
        assert_eq!(RecordKind::parse(hostile), None, "{hostile:?}");
    }
}

#[test]
fn contact_bodies_and_their_readers_refuse_malformed_bodies() {
    let recipient = person();
    let (request, requester) = contact_request();
    let reencode = |bytes: &[u8]| {
        ContactRequestBody::decode(bytes)
            .ok()
            .map(|v| v.encode().unwrap())
    };
    let bytes = request.encode().unwrap();
    assert_body_refused("contact request", &bytes, 0x9a, &reencode);
    let message = MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        requester.public_key(),
        NOW,
        bytes,
    )
    .unwrap();
    let own = recipient.public_key();
    let nonce = request.recipient_card_nonce;
    let read = |message: &MailboxMessage, now| {
        read_contact_request(message, &own, Some(&nonce), now).is_ok()
    };
    assert_reader_refused("read_contact_request", &message, 0x9b, &read, &reencode);

    let reencode = |bytes: &[u8]| {
        ContactResponseBody::decode(bytes)
            .ok()
            .map(|v| v.encode().unwrap())
    };
    let declined = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Declined,
    };
    assert_body_refused(
        "declined response",
        &declined.encode().unwrap(),
        0xaa,
        &reencode,
    );
    let accepted = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Accepted {
            recipient_card: card(&recipient, true).bytes,
        },
    };
    let bytes = accepted.encode().unwrap();
    assert_body_refused("accepted response", &bytes, 0xab, &reencode);
    let message = MailboxMessage::new(
        MailboxMessageKind::ContactResponse,
        recipient.public_key(),
        NOW,
        bytes,
    )
    .unwrap();
    let key = recipient.public_key();
    let read = |message: &MailboxMessage, now| read_contact_response(message, &key, now).is_ok();
    assert_reader_refused("read_contact_response", &message, 0xac, &read, &reencode);
}
