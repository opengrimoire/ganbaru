//! Signed contact cards in the member directory. Each member publishes their current card in their
//! own `collaboration_space_members` row, so anyone they share a space with can send them a contact
//! request without exchanging a card first.
//!
//! The sync write rule keeps a row to its own person, yet a member could still copy someone
//! else's card into their row, so a reader uses a card only when its signature verifies and its
//! key is the row's person. A card is republished only when it says something new: a signing
//! time alone never seals an operation, and a device that does not poll the person mailbox keeps
//! the card another device published while its nonce and profile still hold.

use ganbaru_collaboration::{MemberStatus, members_of_space};
use ganbaru_contacts::{ContactCard, PersonPublicKey, SignedCard, decode_card_text};
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;

/// The card a member row holds, when it verifies and belongs to `person`.
pub(crate) fn verified_member_card(text: &str, person: &PersonPublicKey) -> Option<SignedCard> {
    if text.is_empty() {
        return None;
    }
    let signed = decode_card_text(text).ok()?;
    (signed.card.public_key == *person).then_some(signed)
}

/// The card text this person's member row should hold: `stored` while it still says what a fresh
/// card would, otherwise the fresh card. Without a fresh card, which needs the person key, the
/// stored text stays.
pub(crate) fn published_card_text(
    stored: &str,
    own: &PersonPublicKey,
    fresh: Option<&SignedCard>,
) -> String {
    let Some(fresh) = fresh else {
        return stored.to_string();
    };
    if let Some(current) = verified_member_card(stored, own)
        && (same_apart_from_signing_time(&current.card, &fresh.card)
            || (fresh.card.mailbox.is_none() && same_identity(&current.card, &fresh.card)))
    {
        return stored.to_string();
    }
    fresh.text()
}

fn same_apart_from_signing_time(current: &ContactCard, fresh: &ContactCard) -> bool {
    current
        == &ContactCard {
            issued_at_ms: current.issued_at_ms,
            ..fresh.clone()
        }
}

/// Whether both cards carry the nonce a request must echo and the profile a reader shows.
fn same_identity(current: &ContactCard, fresh: &ContactCard) -> bool {
    current.nonce == fresh.nonce
        && current.display_name == fresh.display_name
        && current.full_name == fresh.full_name
        && current.color == fresh.color
        && current.encryption_key == fresh.encryption_key
}

/// The newest verified card `person` publishes in an active shared space where they are an active
/// member, or `None` when no such space holds one.
pub(crate) async fn member_card_of(
    pool: &SqlitePool,
    person: &PersonPublicKey,
    now_ms: i64,
) -> Result<Option<SignedCard>, String> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT members.space_id, members.card
         FROM collaboration_space_members AS members
         JOIN sync_spaces AS spaces ON lower(hex(spaces.space_id)) = members.space_id
         WHERE members.person_id = ? AND members.card <> ''
             AND spaces.kind = 'shared' AND spaces.state = 'active'",
    )
    .bind(person.contact_id())
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the member cards: {error}"))?;
    let mut newest: Option<SignedCard> = None;
    for (space_hex, text) in rows {
        let Some(card) = verified_member_card(&text, person) else {
            continue;
        };
        if newest
            .as_ref()
            .is_some_and(|newest| newest.card.issued_at_ms >= card.card.issued_at_ms)
        {
            continue;
        }
        let Some(space) = SpaceId::from_hex(&space_hex) else {
            continue;
        };
        let members = members_of_space(pool, &space, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        if members
            .iter()
            .any(|member| member.person == *person && member.status == MemberStatus::Active)
        {
            newest = Some(card);
        }
    }
    Ok(newest)
}
