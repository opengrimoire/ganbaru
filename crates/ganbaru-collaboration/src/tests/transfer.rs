//! The ownership transfer offer and answer bodies and their mailbox carriage.

use super::fixtures::{DAY, NOW, person};
use crate::error::CollaborationError;
use crate::limits::MAX_TRANSFER_OFFER_LIFETIME_MS;
use crate::transfer::{
    MAX_TRANSFER_ANSWER_BYTES, TRANSFER_OFFER_BYTES, TakingDevice, TransferAnswer, TransferOffer,
    TransferOfferId, read_transfer_answer, read_transfer_offer, transfer_answer_message,
    transfer_answer_offer, transfer_offer_message,
};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::bounds::MAX_DEVICE_ID_BYTES;
use ganbaru_sync_contracts::mailbox::{MailboxError, MailboxMessageKind};
use ganbaru_sync_contracts::{AdminKeyPair, CodecError, SpaceId};

struct Parties {
    owner: PersonKeyPair,
    candidate: PersonKeyPair,
    offer: TransferOffer,
}

fn parties() -> Parties {
    let owner = person();
    let candidate = person();
    let offer = TransferOffer::new(
        SpaceId::from_bytes([4; 16]),
        candidate.public_key(),
        DAY,
        NOW,
    )
    .unwrap();
    Parties {
        owner,
        candidate,
        offer,
    }
}

fn accepting(offer: &TransferOffer, device_id: &str) -> TransferAnswer {
    TransferAnswer {
        offer: offer.id,
        space: offer.space,
        accept: Some(TakingDevice {
            device_id: device_id.to_string(),
            admin_key: AdminKeyPair::from_seed(&[7; 32]).unwrap().public_key(),
            endpoints: vec!["192.168.1.20:43821".to_string()],
        }),
    }
}

#[test]
fn an_offer_round_trips_at_its_fixed_length_and_refuses_other_shapes() {
    let Parties { offer, .. } = parties();
    let bytes = offer.encode();
    assert_eq!(bytes.len(), TRANSFER_OFFER_BYTES);
    assert_eq!(TransferOffer::decode(&bytes).unwrap(), offer);
    assert_eq!(
        TransferOffer::decode(&bytes[..bytes.len() - 1]),
        Err(CodecError::Bounds("transfer offer").into())
    );
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        TransferOffer::decode(&padded),
        Err(CodecError::Bounds("transfer offer").into())
    );
    assert!(TransferOffer::decode(&[]).is_err());
    let mut versioned = bytes.clone();
    versioned[0] = 2;
    assert_eq!(
        TransferOffer::decode(&versioned),
        Err(CollaborationError::Version)
    );
    let mut small_order = bytes;
    small_order[33..65].fill(0);
    assert_eq!(
        TransferOffer::decode(&small_order),
        Err(CodecError::Malformed("transfer candidate").into())
    );
}

#[test]
fn an_offer_lifetime_is_bounded() {
    let candidate = person().public_key();
    let space = SpaceId::from_bytes([4; 16]);
    for lifetime in [0, -1, MAX_TRANSFER_OFFER_LIFETIME_MS + 1] {
        assert_eq!(
            TransferOffer::new(space, candidate, lifetime, NOW).err(),
            Some(CollaborationError::Lifetime)
        );
    }
    let mut stretched = TransferOffer::new(space, candidate, DAY, NOW).unwrap();
    stretched.expires_at_ms = NOW + MAX_TRANSFER_OFFER_LIFETIME_MS + 1;
    assert_eq!(
        stretched.check_current(NOW),
        Err(CollaborationError::Lifetime)
    );
}

#[test]
fn answers_round_trip_and_refuse_malformed_bodies() {
    let Parties { offer, .. } = parties();
    let declined = TransferAnswer {
        offer: offer.id,
        space: offer.space,
        accept: None,
    };
    assert_eq!(
        TransferAnswer::decode(&declined.encode().unwrap()).unwrap(),
        declined
    );
    let longest = accepting(&offer, &"d".repeat(MAX_DEVICE_ID_BYTES));
    let bytes = longest.encode().unwrap();
    assert!(bytes.len() <= MAX_TRANSFER_ANSWER_BYTES);
    assert_eq!(TransferAnswer::decode(&bytes).unwrap(), longest);

    let mut padded = bytes;
    padded.resize(MAX_TRANSFER_ANSWER_BYTES + 1, 0);
    assert_eq!(
        TransferAnswer::decode(&padded),
        Err(CodecError::Bounds("transfer answer").into())
    );
    let short = accepting(&offer, "me.desktop").encode().unwrap();
    let mut trailing = short.clone();
    trailing.push(0);
    assert!(TransferAnswer::decode(&trailing).is_err());
    assert!(TransferAnswer::decode(&short[..short.len() - 1]).is_err());
    let mut versioned = short.clone();
    versioned[0] = 9;
    assert_eq!(
        TransferAnswer::decode(&versioned),
        Err(CollaborationError::Version)
    );
    let mut decision = short.clone();
    decision[33] = 2;
    assert_eq!(
        TransferAnswer::decode(&decision),
        Err(CodecError::Malformed("transfer decision").into())
    );
    let mut empty_device = short[..34].to_vec();
    empty_device.push(0);
    empty_device.extend_from_slice(&[7; 32]);
    assert_eq!(
        TransferAnswer::decode(&empty_device),
        Err(CodecError::Bounds("transfer device id").into())
    );
    let mut not_utf8 = short;
    not_utf8[35] = 0xff;
    assert_eq!(
        TransferAnswer::decode(&not_utf8),
        Err(CodecError::Malformed("transfer device id").into())
    );
    assert!(
        accepting(&offer, &"d".repeat(MAX_DEVICE_ID_BYTES + 1))
            .encode()
            .is_err()
    );
}

#[test]
fn an_offer_travels_from_the_owner_to_its_candidate_only() {
    let Parties {
        owner,
        candidate,
        offer,
    } = parties();
    let message = transfer_offer_message(&offer, owner.public_key(), NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::TransferOffer);
    assert_eq!(
        read_transfer_offer(&message, &candidate.public_key(), NOW).unwrap(),
        offer
    );
    assert_eq!(
        read_transfer_offer(&message, &person().public_key(), NOW).err(),
        Some(CollaborationError::WrongInvitee)
    );
    let mut to_self = message.clone();
    to_self.sender = candidate.public_key();
    assert_eq!(
        read_transfer_offer(&to_self, &candidate.public_key(), NOW).err(),
        Some(CollaborationError::NamesOwner)
    );
    let mut mislabeled = message;
    mislabeled.kind = MailboxMessageKind::Invitation;
    assert_eq!(
        read_transfer_offer(&mislabeled, &candidate.public_key(), NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::Invitation
        )))
    );
}

#[test]
fn an_expired_offer_is_refused_and_cannot_be_answered() {
    let Parties {
        owner,
        candidate,
        offer,
    } = parties();
    let later = offer.expires_at_ms;
    let message = transfer_offer_message(&offer, owner.public_key(), NOW).unwrap();
    assert!(read_transfer_offer(&message, &candidate.public_key(), later).is_err());
    let mut lapsed = offer.clone();
    lapsed.offered_at_ms = NOW - 2 * DAY;
    lapsed.expires_at_ms = NOW - DAY;
    assert_eq!(lapsed.check_current(NOW), Err(CollaborationError::Expired));
    let answer = transfer_answer_message(&accepting(&lapsed, "me.desktop"), &lapsed, NOW).unwrap();
    assert_eq!(
        read_transfer_answer(&answer, &lapsed, NOW).err(),
        Some(CollaborationError::Expired)
    );
    let mut early = offer;
    early.offered_at_ms = NOW + 30 * DAY;
    early.expires_at_ms = early.offered_at_ms + DAY;
    assert_eq!(
        early.check_current(NOW),
        Err(CollaborationError::NotYetValid)
    );
}

#[test]
fn an_answer_counts_only_from_the_candidate_for_its_offer() {
    let Parties { offer, .. } = parties();
    let answer = accepting(&offer, "me.desktop");
    let message = transfer_answer_message(&answer, &offer, NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::TransferAnswer);
    assert_eq!(message.sender, offer.candidate);
    assert_eq!(transfer_answer_offer(&message).unwrap(), offer.id);
    assert_eq!(read_transfer_answer(&message, &offer, NOW).unwrap(), answer);

    let mut forged = message.clone();
    forged.sender = person().public_key();
    assert_eq!(
        read_transfer_answer(&forged, &offer, NOW).err(),
        Some(CollaborationError::WrongSender)
    );
    let mut other = answer.clone();
    other.offer = TransferOfferId::from_bytes([8; 16]);
    assert_eq!(
        transfer_answer_message(&other, &offer, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
    let mut smuggled = message.clone();
    smuggled.body = other.encode().unwrap();
    assert_eq!(
        read_transfer_answer(&smuggled, &offer, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
    let mut mislabeled = message;
    mislabeled.kind = MailboxMessageKind::TransferOffer;
    assert!(transfer_answer_offer(&mislabeled).is_err());
}

#[test]
fn an_answer_carries_a_bounded_list_of_dialable_endpoints() {
    let Parties { offer, .. } = parties();
    let with = |endpoints: Vec<String>| {
        let mut answer = accepting(&offer, "me.desktop");
        if let Some(taking) = answer.accept.as_mut() {
            taking.endpoints = endpoints;
        }
        answer
    };
    let four: Vec<String> = (1..=4)
        .map(|host| format!("192.168.1.{host}:43821"))
        .collect();
    let most = with(four.clone());
    assert_eq!(
        TransferAnswer::decode(&most.encode().unwrap()).unwrap(),
        most
    );
    let none = with(Vec::new());
    assert_eq!(
        TransferAnswer::decode(&none.encode().unwrap()).unwrap(),
        none
    );

    let mut five = four;
    five.push("192.168.1.5:43821".to_string());
    assert_eq!(with(five).encode(), Err(CollaborationError::Endpoint));
    assert_eq!(
        with(vec!["not an endpoint".to_string()]).encode(),
        Err(CollaborationError::Endpoint)
    );

    let mut counted = none.encode().unwrap();
    let count = counted.len() - 1;
    counted[count] = 5;
    assert_eq!(
        TransferAnswer::decode(&counted),
        Err(CodecError::Bounds("endpoints").into())
    );
    let mut malformed = none.encode().unwrap();
    let count = malformed.len() - 1;
    malformed[count] = 1;
    malformed.push(3);
    malformed.extend_from_slice(b"bad");
    assert_eq!(
        TransferAnswer::decode(&malformed),
        Err(CollaborationError::Endpoint)
    );
}
