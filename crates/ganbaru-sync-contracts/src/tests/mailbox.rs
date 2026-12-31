//! Mailbox messages: seal and open round trips, recipient and mailbox binding, the sender
//! signature, lifetimes, reserved kinds, framing bounds, and the contact body decoders.

use super::fixtures::XorShift;
use super::golden::assert_vector;
use super::mutation::mutate;
use crate::codec::CodecError;
use crate::crypto::{CryptoError, EncryptionKeyPair, SPACE_KEY_BYTES, TAG_BYTES};
use crate::ids::hex;
use crate::mailbox::{
    ContactRequestBody, ContactResponseBody, ContactResponseOutcome, MAILBOX_CLOCK_TOLERANCE_MS,
    MAILBOX_HEADER_BYTES, MAILBOX_MESSAGE_VERSION, MAILBOX_SEAL_VERSION, MAILBOX_SIGNATURE_DOMAIN,
    MAX_MAILBOX_BODY_BYTES, MAX_MAILBOX_MESSAGE_BYTES, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
    MailboxError, MailboxId, MailboxMessage, MailboxMessageKind, NewerMailboxMessage,
    OpenedMailboxMessage, RETIRED_MAILBOX_KINDS, SealedMailboxMessage, decode_plaintext_retiring,
    mailbox_message_info, mailbox_owner_key,
};
use crate::signing::domain_message;
use ganbaru_contacts::{MAX_CARD_BYTES, PersonKeyPair};
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{OpModeS, Serializable};
use zeroize::Zeroizing;

const NOW_MS: i64 = 1_800_000_000_000;

fn person(byte: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[byte; 32]).unwrap()
}

fn encryption(byte: u8) -> EncryptionKeyPair {
    EncryptionKeyPair::from_secret(Zeroizing::new([byte; SPACE_KEY_BYTES])).unwrap()
}

fn mailbox(byte: u8) -> MailboxId {
    MailboxId::from_bytes([byte; 16])
}

fn request_body() -> ContactRequestBody {
    ContactRequestBody {
        recipient_card_nonce: [7; 16],
        request_id: "request-1".to_string(),
        requester_card: vec![9; 200],
        signature: [3; 64],
    }
}

fn message(sender: &PersonKeyPair) -> MailboxMessage {
    MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.public_key(),
        NOW_MS,
        request_body().encode().unwrap(),
    )
    .unwrap()
}

fn sealed(sender: &PersonKeyPair) -> SealedMailboxMessage {
    message(sender)
        .seal(sender, &mailbox(1), &encryption(2).public_key())
        .unwrap()
}

/// Seals arbitrary plaintext to `recipient` with the mailbox info and header, bypassing the
/// signing step so tests can present hostile contents.
fn seal_raw(
    plaintext: &[u8],
    mailbox: &MailboxId,
    recipient: &EncryptionKeyPair,
) -> SealedMailboxMessage {
    let key_id = recipient.public_key().key_id();
    let mut header = Vec::with_capacity(MAILBOX_HEADER_BYTES);
    header.extend_from_slice(b"GBMX");
    header.push(MAILBOX_SEAL_VERSION);
    let (encapsulated, ciphertext) =
        hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
            &OpModeS::Base,
            &recipient.public_key().hpke_key().unwrap(),
            &mailbox_message_info(mailbox, &key_id),
            plaintext,
            &header,
        )
        .unwrap();
    let mut bytes = header;
    bytes.extend_from_slice(&encapsulated.to_bytes());
    bytes.extend_from_slice(&ciphertext);
    SealedMailboxMessage::decode(&bytes).unwrap()
}

/// The plaintext of `message` signed by `sender` for `recipient` in `mailbox`.
fn signed_plaintext(
    message: &MailboxMessage,
    sender: &PersonKeyPair,
    mailbox: &MailboxId,
    recipient: &EncryptionKeyPair,
) -> Vec<u8> {
    let mut signed = vec![MAILBOX_MESSAGE_VERSION, message.kind.code()];
    signed.extend_from_slice(&message.message_id);
    signed.extend_from_slice(&message.created_at_ms.to_be_bytes());
    signed.extend_from_slice(&message.expires_at_ms.to_be_bytes());
    signed.extend_from_slice(message.sender.as_bytes());
    signed.extend_from_slice(&(message.body.len() as u32).to_be_bytes());
    signed.extend_from_slice(&message.body);
    sign_plaintext(signed, sender, mailbox, recipient)
}

/// `signed` followed by `sender`'s mailbox signature over it for `recipient` in `mailbox`.
fn sign_plaintext(
    mut signed: Vec<u8>,
    sender: &PersonKeyPair,
    mailbox: &MailboxId,
    recipient: &EncryptionKeyPair,
) -> Vec<u8> {
    let mut payload = recipient.public_key().as_bytes().to_vec();
    payload.extend_from_slice(mailbox.as_bytes());
    payload.extend_from_slice(&signed);
    let signature = sender.sign(&domain_message(MAILBOX_SIGNATURE_DOMAIN, &payload));
    signed.extend_from_slice(&signature);
    signed
}

#[test]
fn a_sealed_message_opens_for_its_recipient_with_the_sender_and_body_intact() {
    let sender = person(1);
    let original = message(&sender);
    let sealed = original
        .seal(&sender, &mailbox(1), &encryption(2).public_key())
        .unwrap();
    let encoded = sealed.encode();
    assert!(encoded.len() <= MAX_MAILBOX_MESSAGE_BYTES);
    let decoded = SealedMailboxMessage::decode(&encoded).unwrap();
    assert_eq!(decoded, sealed);
    let opened = decoded.open(&mailbox(1), &encryption(2), NOW_MS).unwrap();
    assert_eq!(opened, original);
    assert_eq!(
        ContactRequestBody::decode(&opened.body).unwrap(),
        request_body()
    );
}

#[test]
fn the_clear_bytes_carry_neither_the_sender_key_the_recipient_key_nor_the_body() {
    let sender = person(1);
    let encoded = sealed(&sender).encode();
    let windows = |needle: &[u8]| encoded.windows(needle.len()).any(|window| window == needle);
    assert!(!windows(sender.public_key().as_bytes()));
    let recipient = encryption(2).public_key();
    assert!(!windows(recipient.key_id().as_bytes()));
    assert!(!windows(recipient.as_bytes()));
    assert!(!windows(b"request-1"));
    assert!(!windows(&[9; 32]));
}

#[test]
fn another_key_or_another_mailbox_cannot_open_a_message() {
    let sealed = sealed(&person(1));
    assert_eq!(
        sealed.open(&mailbox(1), &encryption(3), NOW_MS),
        Err(MailboxError::Crypto(CryptoError::Open))
    );
    assert_eq!(
        sealed.open(&mailbox(9), &encryption(2), NOW_MS),
        Err(MailboxError::Crypto(CryptoError::Open))
    );
}

#[test]
fn a_flipped_byte_anywhere_in_the_sealed_message_fails_to_open() {
    let encoded = sealed(&person(1)).encode();
    for index in [5, 20, MAILBOX_HEADER_BYTES + 3, encoded.len() - 1] {
        let mut altered = encoded.clone();
        altered[index] ^= 0x01;
        let opened = SealedMailboxMessage::decode(&altered)
            .map(|sealed| sealed.open(&mailbox(1), &encryption(2), NOW_MS));
        assert!(!matches!(opened, Ok(Ok(_))), "byte {index} was not covered");
    }
}

/// Whether `bytes` decode as a sealed message that is its own canonical encoding and opens.
fn decodes_canonically_and_opens(bytes: &[u8]) -> bool {
    let Ok(sealed) = SealedMailboxMessage::decode(bytes) else {
        return false;
    };
    assert_eq!(sealed.encode(), bytes, "accepted a non-canonical encoding");
    sealed.open(&mailbox(1), &encryption(2), NOW_MS).is_ok()
}

#[test]
fn every_prefix_and_seeded_mutation_of_a_sealed_message_fails_to_open() {
    let encoded = sealed(&person(1)).encode();
    assert!(decodes_canonically_and_opens(&encoded));
    for length in 0..encoded.len() {
        assert!(
            !decodes_canonically_and_opens(&encoded[..length]),
            "{length}"
        );
    }
    let mut random = XorShift::new(0x6d61_0001);
    for _ in 0..1_500 {
        let mutated = mutate(&encoded, &mut random);
        if mutated != encoded {
            assert!(!decodes_canonically_and_opens(&mutated), "{mutated:?}");
        }
    }
}

#[test]
fn appended_bytes_never_open() {
    let mut encoded = sealed(&person(1)).encode();
    encoded.push(0);
    let opened =
        SealedMailboxMessage::decode(&encoded)
            .unwrap()
            .open(&mailbox(1), &encryption(2), NOW_MS);
    assert_eq!(opened, Err(MailboxError::Crypto(CryptoError::Open)));
}

#[test]
fn framing_refuses_bad_magic_version_short_and_oversized_input() {
    let encoded = sealed(&person(1)).encode();
    let mut magic = encoded.clone();
    magic[0] = b'X';
    assert_eq!(
        SealedMailboxMessage::decode(&magic),
        Err(MailboxError::Codec(CodecError::Malformed(
            "mailbox message magic"
        )))
    );
    let mut version = encoded.clone();
    version[4] = 2;
    assert_eq!(
        SealedMailboxMessage::decode(&version),
        Err(MailboxError::Codec(CodecError::Malformed(
            "mailbox message version"
        )))
    );
    assert_eq!(
        SealedMailboxMessage::decode(&encoded[..MAILBOX_HEADER_BYTES + 32 + TAG_BYTES]),
        Err(MailboxError::Codec(CodecError::Truncated))
    );
    assert_eq!(
        SealedMailboxMessage::decode(&[]),
        Err(MailboxError::Codec(CodecError::Truncated))
    );
    let mut oversized = encoded;
    oversized.resize(MAX_MAILBOX_MESSAGE_BYTES + 1, 0);
    assert_eq!(
        SealedMailboxMessage::decode(&oversized),
        Err(MailboxError::Codec(CodecError::Bounds("mailbox message")))
    );
}

#[test]
fn a_body_past_the_bound_is_refused_and_the_largest_body_fits() {
    let sender = person(1);
    assert_eq!(
        MailboxMessage::new(
            MailboxMessageKind::ContactRequest,
            sender.public_key(),
            NOW_MS,
            vec![0; MAX_MAILBOX_BODY_BYTES + 1],
        ),
        Err(MailboxError::BodyTooLarge)
    );
    let largest = MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.public_key(),
        NOW_MS,
        vec![0; MAX_MAILBOX_BODY_BYTES],
    )
    .unwrap()
    .seal(&sender, &mailbox(1), &encryption(2).public_key())
    .unwrap();
    assert_eq!(largest.encode().len(), MAX_MAILBOX_MESSAGE_BYTES);
}

#[test]
fn sealing_under_a_key_other_than_the_named_sender_is_refused() {
    let named = message(&person(1));
    assert_eq!(
        named.seal(&person(4), &mailbox(1), &encryption(2).public_key()),
        Err(MailboxError::Signature)
    );
}

#[test]
fn a_message_resealed_to_a_third_party_fails_its_signature() {
    let sender = person(1);
    let original = message(&sender);
    // The first recipient opens the message and reseals the exact plaintext to someone else.
    let plaintext = signed_plaintext(&original, &sender, &mailbox(1), &encryption(2));
    let forwarded = seal_raw(&plaintext, &mailbox(5), &encryption(3));
    assert_eq!(
        forwarded.open(&mailbox(5), &encryption(3), NOW_MS),
        Err(MailboxError::Signature)
    );
    let honest = seal_raw(&plaintext, &mailbox(1), &encryption(2));
    assert_eq!(
        honest.open(&mailbox(1), &encryption(2), NOW_MS).unwrap(),
        original
    );
}

#[test]
fn hostile_plaintext_is_refused_without_panicking() {
    let sender = person(1);
    let recipient = encryption(2);
    let good = signed_plaintext(&message(&sender), &sender, &mailbox(1), &recipient);
    let open = |plaintext: &[u8]| {
        seal_raw(plaintext, &mailbox(1), &recipient).open(&mailbox(1), &recipient, NOW_MS)
    };
    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(
        open(&trailing),
        Err(MailboxError::Codec(CodecError::Trailing))
    );
    // A changed kind or version breaks the signature, so it never passes for a newer message.
    let mut kind = good.clone();
    kind[1] = 0;
    assert_eq!(open(&kind), Err(MailboxError::Signature));
    let mut version = good.clone();
    version[0] = 9;
    assert_eq!(open(&version), Err(MailboxError::Signature));
    let mut zero = good.clone();
    zero[0] = 0;
    assert_eq!(
        open(&zero),
        Err(MailboxError::Codec(CodecError::Malformed(
            "mailbox plaintext version"
        )))
    );
    let mut length = good.clone();
    let length_at = 1 + 1 + 16 + 8 + 8 + 32;
    length[length_at..length_at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        open(&length),
        Err(MailboxError::Codec(CodecError::Bounds(
            "mailbox message body"
        )))
    );
    let mut small_order = good.clone();
    small_order[34..66].copy_from_slice(&[0; 32]);
    assert_eq!(
        open(&small_order),
        Err(MailboxError::Codec(CodecError::Malformed(
            "mailbox sender key"
        )))
    );
    let mut signature = good.clone();
    let last = signature.len() - 1;
    signature[last] ^= 1;
    assert_eq!(open(&signature), Err(MailboxError::Signature));
    assert_eq!(
        open(&good[..good.len() - 1]),
        Err(MailboxError::Codec(CodecError::Truncated))
    );
}

#[test]
fn messages_outside_their_lifetime_are_refused() {
    let sealed = sealed(&person(1));
    let lifetime = MAX_MAILBOX_MESSAGE_LIFETIME_MS - MAILBOX_CLOCK_TOLERANCE_MS;
    assert!(
        sealed
            .open(&mailbox(1), &encryption(2), NOW_MS + lifetime - 1)
            .is_ok()
    );
    assert_eq!(
        sealed.open(&mailbox(1), &encryption(2), NOW_MS + lifetime),
        Err(MailboxError::Expired)
    );
    assert_eq!(
        sealed.open(
            &mailbox(1),
            &encryption(2),
            NOW_MS - MAILBOX_CLOCK_TOLERANCE_MS - 1
        ),
        Err(MailboxError::Expired)
    );
    let sender = person(1);
    let mut endless = message(&sender);
    endless.expires_at_ms = endless.created_at_ms + MAX_MAILBOX_MESSAGE_LIFETIME_MS + 1;
    let endless = endless
        .seal(&sender, &mailbox(1), &encryption(2).public_key())
        .unwrap();
    assert_eq!(
        endless.open(&mailbox(1), &encryption(2), NOW_MS),
        Err(MailboxError::Expired)
    );

    // Extreme times must neither overflow nor wrap into a lifetime that passes.
    for (created, expires) in [
        (i64::MIN, i64::MAX),
        (i64::MIN, NOW_MS + 1),
        (NOW_MS, i64::MAX),
        (i64::MAX, i64::MIN),
        (NOW_MS, NOW_MS),
        (NOW_MS + 1, NOW_MS + 2 - MAX_MAILBOX_MESSAGE_LIFETIME_MS),
    ] {
        let mut extreme = message(&sender);
        extreme.created_at_ms = created;
        extreme.expires_at_ms = expires;
        assert!(!extreme.is_current(NOW_MS), "{created}..{expires}");
        let extreme = extreme
            .seal(&sender, &mailbox(1), &encryption(2).public_key())
            .unwrap();
        assert_eq!(
            extreme.open(&mailbox(1), &encryption(2), NOW_MS),
            Err(MailboxError::Expired)
        );
    }
}

#[test]
fn reserved_kinds_open_as_newer_until_their_formats_exist() {
    let sender = person(1);
    for kind in [
        MailboxMessageKind::EnrollmentRequest,
        MailboxMessageKind::ApprovalNotice,
    ] {
        assert_eq!(MailboxMessageKind::from_code(kind.code()), Some(kind));
        let original =
            MailboxMessage::new(kind, sender.public_key(), NOW_MS, vec![1, 2, 3]).unwrap();
        let sealed = original
            .seal(&sender, &mailbox(1), &encryption(2).public_key())
            .unwrap();
        assert_eq!(
            sealed.open(&mailbox(1), &encryption(2), NOW_MS),
            Err(MailboxError::Newer)
        );
        assert_eq!(
            sealed.open_any(&mailbox(1), &encryption(2), NOW_MS),
            Ok(OpenedMailboxMessage::Newer(newer_of(&original)))
        );
    }
    assert_eq!(MailboxMessageKind::from_code(0), None);
    assert_eq!(MailboxMessageKind::from_code(15), None);
}

/// The fixed prefix a newer-message result carries for `message`.
fn newer_of(message: &MailboxMessage) -> NewerMailboxMessage {
    NewerMailboxMessage {
        message_id: message.message_id,
        created_at_ms: message.created_at_ms,
        expires_at_ms: message.expires_at_ms,
        sender: message.sender,
    }
}

#[test]
fn an_authentic_message_of_an_unknown_kind_opens_as_newer() {
    let sender = person(1);
    let recipient = encryption(2);
    let original = message(&sender);
    let mut signed = signed_plaintext(&original, &sender, &mailbox(1), &recipient);
    signed.truncate(signed.len() - 64);
    signed[1] = 200;
    let plaintext = sign_plaintext(signed, &sender, &mailbox(1), &recipient);
    let sealed = seal_raw(&plaintext, &mailbox(1), &recipient);
    assert_eq!(
        sealed.open_any(&mailbox(1), &recipient, NOW_MS),
        Ok(OpenedMailboxMessage::Newer(newer_of(&original)))
    );
    assert_eq!(
        sealed.open(&mailbox(1), &recipient, NOW_MS),
        Err(MailboxError::Newer)
    );
}

#[test]
fn the_signed_plaintext_matches_its_golden_vector_and_opens() {
    let sender = person(1);
    let recipient = encryption(2);
    let original = MailboxMessage {
        message_id: [5; 16],
        ..message(&sender)
    };
    let plaintext = signed_plaintext(&original, &sender, &mailbox(1), &recipient);
    assert_vector("mailbox-plaintext", &hex(&plaintext));
    assert_eq!(
        decode_plaintext_retiring(&plaintext, &mailbox(1), &recipient.public_key(), &[]),
        Ok(OpenedMailboxMessage::Readable(original))
    );
}

#[test]
fn retired_kind_numbers_are_never_assigned_and_their_messages_are_dropped() {
    for code in RETIRED_MAILBOX_KINDS {
        assert_eq!(MailboxMessageKind::from_code(*code), None, "{code}");
    }
    let sender = person(1);
    let recipient = encryption(2);
    let original = message(&sender);
    let mut signed = signed_plaintext(&original, &sender, &mailbox(1), &recipient);
    signed.truncate(signed.len() - 64);
    signed[1] = 200;
    let plaintext = sign_plaintext(signed, &sender, &mailbox(1), &recipient);
    let decode = |retired: &[u8]| {
        decode_plaintext_retiring(&plaintext, &mailbox(1), &recipient.public_key(), retired)
    };
    assert_eq!(
        decode(&[]),
        Ok(OpenedMailboxMessage::Newer(newer_of(&original)))
    );
    assert_eq!(
        decode(&[200]),
        Err(MailboxError::Codec(CodecError::Malformed(
            "retired mailbox message kind"
        )))
    );
}

#[test]
fn an_authentic_message_of_a_newer_version_opens_as_newer_whatever_follows_its_prefix() {
    let sender = person(1);
    let recipient = encryption(2);
    let original = message(&sender);
    let prefix = 1 + 1 + 16 + 8 + 8 + 32;
    let current = signed_plaintext(&original, &sender, &mailbox(1), &recipient);
    for tail in [vec![0; 4], vec![0xff; 9], vec![7; 600]] {
        let mut signed = current[..prefix].to_vec();
        signed[0] = MAILBOX_MESSAGE_VERSION + 1;
        signed[1] = 250;
        signed.extend_from_slice(&tail);
        let plaintext = sign_plaintext(signed, &sender, &mailbox(1), &recipient);
        let sealed = seal_raw(&plaintext, &mailbox(1), &recipient);
        assert_eq!(
            sealed.open_any(&mailbox(1), &recipient, NOW_MS),
            Ok(OpenedMailboxMessage::Newer(newer_of(&original)))
        );
        assert_eq!(
            sealed.open_any(&mailbox(1), &recipient, original.expires_at_ms),
            Err(MailboxError::Expired)
        );
        let mut forged = plaintext.clone();
        let last = forged.len() - 1;
        forged[last] ^= 1;
        assert_eq!(
            seal_raw(&forged, &mailbox(1), &recipient).open_any(&mailbox(1), &recipient, NOW_MS),
            Err(MailboxError::Signature)
        );
        let foreign = seal_raw(&plaintext, &mailbox(5), &encryption(3));
        assert_eq!(
            foreign.open_any(&mailbox(5), &encryption(3), NOW_MS),
            Err(MailboxError::Signature)
        );
    }
}

#[test]
fn collaboration_kinds_open_with_their_bodies_intact() {
    let sender = person(1);
    for (kind, code) in [
        (MailboxMessageKind::Invitation, 3),
        (MailboxMessageKind::Acceptance, 4),
        (MailboxMessageKind::CodeRedemption, 7),
        (MailboxMessageKind::CheckpointGrant, 8),
        (MailboxMessageKind::TransferOffer, 9),
        (MailboxMessageKind::TransferAnswer, 10),
        (MailboxMessageKind::ChildEnrollRequest, 11),
        (MailboxMessageKind::ChildCheckpointGrant, 12),
        (MailboxMessageKind::CodeRefusal, 13),
        (MailboxMessageKind::ChildEnrollRefusal, 14),
    ] {
        assert_eq!(kind.code(), code);
        assert_eq!(MailboxMessageKind::from_code(code), Some(kind));
        let message =
            MailboxMessage::new(kind, sender.public_key(), NOW_MS, vec![1, 2, 3]).unwrap();
        let sealed = message
            .seal(&sender, &mailbox(1), &encryption(2).public_key())
            .unwrap();
        assert_eq!(
            sealed.open(&mailbox(1), &encryption(2), NOW_MS),
            Ok(message)
        );
    }
}

#[test]
fn the_owner_key_is_stable_per_mailbox_and_unrelated_across_mailboxes_and_people() {
    let secret = [5; 32];
    let first = mailbox_owner_key(&secret, &mailbox(1))
        .unwrap()
        .public_key();
    assert_eq!(
        mailbox_owner_key(&secret, &mailbox(1))
            .unwrap()
            .public_key(),
        first
    );
    assert_ne!(
        mailbox_owner_key(&secret, &mailbox(2))
            .unwrap()
            .public_key(),
        first
    );
    assert_ne!(
        mailbox_owner_key(&[6; 32], &mailbox(1))
            .unwrap()
            .public_key(),
        first
    );
    assert_eq!(MailboxId::from_hex(&mailbox(1).to_hex()), Some(mailbox(1)));
    assert_ne!(
        MailboxId::generate().unwrap(),
        MailboxId::generate().unwrap()
    );
}

#[test]
fn contact_request_bodies_refuse_bad_ids_oversized_cards_and_trailing_bytes() {
    let encoded = request_body().encode().unwrap();
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        ContactRequestBody::decode(&trailing),
        Err(MailboxError::Codec(CodecError::Trailing))
    );
    assert_eq!(
        ContactRequestBody::decode(&encoded[..encoded.len() - 1]),
        Err(MailboxError::Codec(CodecError::Truncated))
    );
    for request_id in ["", "bad id", "bad/id"] {
        let body = ContactRequestBody {
            request_id: request_id.to_string(),
            ..request_body()
        };
        assert!(body.encode().is_err(), "{request_id:?} encoded");
        let mut hostile = encoded.clone();
        let length = usize::from(hostile[16]);
        hostile.splice(17..17 + length, request_id.bytes());
        hostile[16] = request_id.len() as u8;
        assert!(
            ContactRequestBody::decode(&hostile).is_err(),
            "{request_id:?} decoded"
        );
    }
    let oversized = ContactRequestBody {
        requester_card: vec![0; MAX_CARD_BYTES + 1],
        ..request_body()
    };
    assert_eq!(
        oversized.encode(),
        Err(MailboxError::Codec(CodecError::Bounds("requester card")))
    );
    let mut hostile = encoded;
    let card_length_at = 16 + 1 + "request-1".len();
    hostile[card_length_at..card_length_at + 4]
        .copy_from_slice(&((MAX_CARD_BYTES + 1) as u32).to_be_bytes());
    assert_eq!(
        ContactRequestBody::decode(&hostile),
        Err(MailboxError::Codec(CodecError::Bounds("requester card")))
    );
}

#[test]
fn contact_response_bodies_round_trip_and_refuse_inconsistent_outcomes() {
    let accepted = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Accepted {
            recipient_card: vec![4; 100],
        },
    };
    let declined = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Declined,
    };
    for body in [&accepted, &declined] {
        assert_eq!(
            &ContactResponseBody::decode(&body.encode().unwrap()).unwrap(),
            body
        );
    }
    let empty_card = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome: ContactResponseOutcome::Accepted {
            recipient_card: Vec::new(),
        },
    };
    assert!(empty_card.encode().is_err());
    let mut declined_with_card = declined.encode().unwrap();
    declined_with_card.extend_from_slice(&[0, 0, 0, 1, 4]);
    assert_eq!(
        ContactResponseBody::decode(&declined_with_card),
        Err(MailboxError::Codec(CodecError::Trailing))
    );
    let mut accepted_without_card = declined.encode().unwrap();
    let last = accepted_without_card.len() - 1;
    accepted_without_card[last] = 1;
    accepted_without_card.extend_from_slice(&[0, 0, 0, 0]);
    assert_eq!(
        ContactResponseBody::decode(&accepted_without_card),
        Err(MailboxError::Codec(CodecError::Malformed("recipient card")))
    );
    let mut unknown = declined.encode().unwrap();
    let last = unknown.len() - 1;
    unknown[last] = 3;
    assert_eq!(
        ContactResponseBody::decode(&unknown),
        Err(MailboxError::Codec(CodecError::Malformed(
            "contact response outcome"
        )))
    );
}
