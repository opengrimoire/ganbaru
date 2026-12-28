//! The signed local contact card, its LAN hint, and QR rendering.

use super::{CardView, LocalCardView};
use crate::people::ContactsError;
use crate::people::identity::LocalIdentity;
use crate::people::profile::read_profile;
use crate::sync::lan::pairing::PairingManager;
use crate::sync::lan::protocol::{decode_qr_bytes_luma, qr_matrix_for_bytes, unix_time_ms};
use ganbaru_contacts::{
    CARD_MAGIC, CardMailbox, ContactCard, MAX_ENDPOINT_HINT_BYTES, SignedCard, decode_card,
    sign_card,
};
use tauri::{AppHandle, Manager, Runtime};

/// Where other people can deliver requests for this vault.
pub(crate) struct DeliveryHint {
    pub endpoint: String,
    pub coordinator_fingerprint: Option<[u8; 32]>,
}

impl DeliveryHint {
    fn unreachable() -> Self {
        Self {
            endpoint: String::new(),
            coordinator_fingerprint: None,
        }
    }
}

/// Resolves the endpoint other people can use: the coordinator pin on enrolled devices, the
/// running coordinator's port on the preferred local address on desktop, or nothing when
/// requests cannot be received right now.
pub(crate) fn resolve_delivery_hint<R: Runtime>(app: &AppHandle<R>) -> DeliveryHint {
    let manager = app.state::<PairingManager>();
    if let Ok(Some(pin)) = manager.coordinator_pin() {
        return bounded_hint(
            pin.current_endpoint().to_string(),
            &pin.certificate_fingerprint,
        );
    }
    #[cfg(desktop)]
    {
        use crate::sync::lan::pairing::certificate_fingerprint;
        let lifecycle = app.state::<crate::sync::lan::CoordinatorLifecycle>();
        if let Ok(Some(endpoint)) = lifecycle.reportable_endpoint()
            && let Ok(certificate) = manager.certificate()
        {
            let fingerprint = certificate_fingerprint(certificate.as_ref());
            return bounded_hint(endpoint.to_string(), &fingerprint);
        }
    }
    DeliveryHint::unreachable()
}

fn bounded_hint(endpoint: String, fingerprint_hex: &str) -> DeliveryHint {
    let Some(fingerprint) =
        ganbaru_sync_network::protocol::decode_certificate_fingerprint(fingerprint_hex)
    else {
        return DeliveryHint::unreachable();
    };
    if endpoint.is_empty() || endpoint.len() > MAX_ENDPOINT_HINT_BYTES {
        return DeliveryHint::unreachable();
    }
    DeliveryHint {
        endpoint,
        coordinator_fingerprint: Some(fingerprint),
    }
}

/// The relay mailbox this device polls, as the card publishes it. A card without one still
/// works over the LAN, so a mailbox row that cannot be read is logged and left out.
async fn published_mailbox<R: Runtime>(app: &AppHandle<R>) -> Option<CardMailbox> {
    let pool = match super::contacts_pool(app).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("contacts: open the vault for the card mailbox: {error}");
            return None;
        }
    };
    match crate::collaboration::mailbox::load(&pool).await {
        Ok(mailbox) => mailbox.map(|mailbox| mailbox.card_mailbox()),
        Err(error) => {
            eprintln!("contacts: read the card mailbox: {error}");
            None
        }
    }
}

/// Signs the current card for this identity with the profile and hint as they are right now.
pub(crate) async fn sign_local_card<R: Runtime>(
    app: &AppHandle<R>,
    identity: &LocalIdentity,
) -> Result<SignedCard, ContactsError> {
    let nonce = identity.readable_nonce()?;
    let profile = read_profile(app).await?;
    let key = identity.signing_key()?;
    let hint = resolve_delivery_hint(app);
    let mailbox = published_mailbox(app).await;
    let card = ContactCard {
        public_key: identity.public_key,
        display_name: profile.display_name,
        color: profile.color,
        full_name: profile.full_name,
        nonce,
        endpoint_hint: hint.endpoint,
        coordinator_fingerprint: hint.coordinator_fingerprint,
        encryption_key: key.encryption_key_pair().public_key(),
        mailbox,
        issued_at_ms: unix_time_ms(),
    };
    sign_card(&card, key)
        .map_err(|error| ContactsError::Failed(format!("sign contact card: {error}")))
}

pub(crate) async fn local_card_view<R: Runtime>(
    app: &AppHandle<R>,
    identity: &LocalIdentity,
) -> Result<LocalCardView, ContactsError> {
    if identity.key.is_none() {
        return Ok(LocalCardView {
            identity: identity.view(),
            card: None,
        });
    }
    let signed = sign_local_card(app, identity).await?;
    let qr = qr_matrix_for_bytes(&signed.bytes)?;
    Ok(LocalCardView {
        identity: identity.view(),
        card: Some(CardView {
            text: signed.text(),
            qr,
            verification_code: signed.verification_code(),
            display_name: signed.card.display_name,
            color: signed.card.color,
            endpoint_hint: signed.card.endpoint_hint,
            has_mailbox: signed.card.mailbox.is_some(),
        }),
    })
}

/// Finds a contact card QR code in a grayscale frame and returns its text form.
pub(crate) fn decode_card_qr(
    width: usize,
    height: usize,
    luma: &[u8],
) -> Result<String, ContactsError> {
    let payload = decode_qr_bytes_luma(width, height, luma, CARD_MAGIC)
        .map_err(ContactsError::InvalidCard)?;
    let signed =
        decode_card(&payload).map_err(|error| ContactsError::InvalidCard(error.to_string()))?;
    Ok(signed.text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_contacts::{CARD_NONCE_BYTES, MAX_DISPLAY_NAME_BYTES, PersonKeyPair};

    /// A grayscale frame of `bytes` as a QR code, eight pixels per module with a quiet zone.
    fn qr_frame(bytes: &[u8]) -> (usize, Vec<u8>) {
        let matrix = qr_matrix_for_bytes(bytes).unwrap();
        let (scale, quiet) = (8, 4);
        let side = (matrix.width + quiet * 2) * scale;
        let mut image = vec![255_u8; side * side];
        for (index, _) in matrix.modules.iter().enumerate().filter(|(_, dark)| **dark) {
            let (x, y) = (index % matrix.width, index / matrix.width);
            for dy in 0..scale {
                for dx in 0..scale {
                    image[((y + quiet) * scale + dy) * side + (x + quiet) * scale + dx] = 0;
                }
            }
        }
        (side, image)
    }

    #[test]
    fn the_largest_card_survives_a_qr_round_trip() {
        let (_, key) = PersonKeyPair::generate().unwrap();
        let largest = ContactCard {
            public_key: key.public_key(),
            display_name: "n".repeat(MAX_DISPLAY_NAME_BYTES),
            color: 7,
            full_name: "f".repeat(ganbaru_contacts::MAX_FULL_NAME_BYTES),
            nonce: [1u8; CARD_NONCE_BYTES],
            endpoint_hint: "h".repeat(MAX_ENDPOINT_HINT_BYTES),
            coordinator_fingerprint: Some([2u8; 32]),
            encryption_key: key.encryption_key_pair().public_key(),
            mailbox: Some(ganbaru_contacts::CardMailbox {
                relay_address: ganbaru_contacts::RelayAddress::parse(&format!(
                    "{}:65535",
                    "r".repeat(ganbaru_contacts::MAX_RELAY_ADDRESS_BYTES - 6)
                ))
                .unwrap(),
                relay_pin: [3u8; ganbaru_contacts::RELAY_PIN_BYTES],
                mailbox_id: [4u8; ganbaru_contacts::MAILBOX_ID_BYTES],
            }),
            issued_at_ms: 1_700_000_000_000,
        };
        let signed = sign_card(&largest, &key).unwrap();

        let (side, frame) = qr_frame(&signed.bytes);

        assert_eq!(decode_card_qr(side, side, &frame).unwrap(), signed.text());
    }
}
