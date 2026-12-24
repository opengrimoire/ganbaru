//! Person identity, signed contact cards, contact request signatures, and trust scopes.
//!
//! The crate is Tauri-free so the card format has one owner and its tests run without
//! platform integration. Platform code stores keys, delivers requests, and persists rows.

mod card;
mod display_text;
mod encryption;
mod identity;
mod relay;
mod request;
mod trust;

#[cfg(test)]
mod tests;

pub use card::{
    CARD_MAGIC, CARD_TEXT_PREFIX, CARD_VERSION, CardError, CardMailbox, ContactCard,
    MAILBOX_ID_BYTES, MAX_CARD_BYTES, MAX_DISPLAY_NAME_BYTES, MAX_ENDPOINT_HINT_BYTES,
    MAX_FULL_NAME_BYTES, MAX_RELAY_ADDRESS_BYTES, RELAY_PIN_BYTES, SignedCard, decode_card,
    decode_card_text, encode_card_text, sign_card, verification_code,
};
pub use display_text::{DisplayTextError, is_disallowed_display_character, validate_display_text};
pub use encryption::{
    ENCRYPTION_KEY_BYTES, ENCRYPTION_KEY_INFO, EncryptionKeyError, PersonEncryptionKey,
    PersonEncryptionKeyPair,
};
pub use identity::{
    PUBLIC_KEY_BYTES, PUBLIC_KEY_TEXT_LENGTH, PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES,
    SignatureError, is_contact_id, is_small_order_public_key, is_valid_public_key_text,
    nonces_match, random_bytes, verify,
};
pub use relay::{RelayAddress, RelayHost};
pub use request::{
    CARD_NONCE_BYTES, CLOCK_TOLERANCE_DAYS, REQUEST_SIGNATURE_DOMAIN, REQUEST_TTL_DAYS,
    STATUS_SIGNATURE_DOMAIN, STORED_TIME_FORMAT, decode_nonce, encode_nonce, is_stored_timestamp,
    is_valid_request_window, request_signature_payload, status_signature_payload,
};
pub use trust::TrustKind;
