//! Shared encoding helpers: text forms, optional fields, keys, and lifetimes.

use crate::error::CollaborationError;
use crate::limits::{CLOCK_TOLERANCE_MS, MAX_INVITATION_LIFETIME_MS};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonPublicKey, random_bytes};
use ganbaru_sync_contracts::CodecError;
use ganbaru_sync_contracts::codec::{Reader, Writer};

const ABSENT: u8 = 0;
const PRESENT: u8 = 1;

/// The pasteable text form: `prefix` followed by unpadded base64url.
pub(crate) fn encode_text(prefix: &str, bytes: &[u8]) -> String {
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Decodes a text form, refusing a wrong prefix and any text longer than `max_bytes` decodes to.
pub(crate) fn decode_text(
    prefix: &str,
    text: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, CollaborationError> {
    let encoded = text
        .trim()
        .strip_prefix(prefix)
        .ok_or(CollaborationError::Text)?;
    if encoded.len() > max_bytes.div_ceil(3) * 4 {
        return Err(CodecError::Bounds("text form").into());
    }
    URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| CollaborationError::Text)
}

/// Reads a person key, refusing one that can never verify a signature.
pub(crate) fn read_person_key(
    reader: &mut Reader<'_>,
) -> Result<PersonPublicKey, CollaborationError> {
    PersonPublicKey::from_slice(&reader.array::<PUBLIC_KEY_BYTES>()?)
        .map_err(|_| CodecError::Malformed("person key").into())
}

/// Appends an optional instant.
pub(crate) fn write_optional_ms(writer: &mut Writer, value: Option<i64>) {
    match value {
        Some(value) => {
            writer.u8(PRESENT);
            writer.i64(value);
        }
        None => writer.u8(ABSENT),
    }
}

/// Reads an optional instant.
pub(crate) fn read_optional_ms(reader: &mut Reader<'_>) -> Result<Option<i64>, CodecError> {
    match reader.u8()? {
        ABSENT => Ok(None),
        PRESENT => Ok(Some(reader.i64()?)),
        _ => Err(CodecError::Malformed("optional field")),
    }
}

/// Reads a presence tag.
pub(crate) fn read_presence(reader: &mut Reader<'_>) -> Result<bool, CodecError> {
    match reader.u8()? {
        ABSENT => Ok(false),
        PRESENT => Ok(true),
        _ => Err(CodecError::Malformed("optional field")),
    }
}

/// Appends a presence tag.
pub(crate) fn write_presence(writer: &mut Writer, present: bool) {
    writer.u8(if present { PRESENT } else { ABSENT });
}

/// Refuses a lifetime that does not start before it ends, starts before the epoch, or lasts
/// longer than [`MAX_INVITATION_LIFETIME_MS`].
pub(crate) fn check_lifetime(
    created_at_ms: i64,
    expires_at_ms: i64,
) -> Result<(), CollaborationError> {
    if created_at_ms <= 0
        || expires_at_ms <= created_at_ms
        || expires_at_ms - created_at_ms > MAX_INVITATION_LIFETIME_MS
    {
        return Err(CollaborationError::Lifetime);
    }
    Ok(())
}

/// Refuses an item created further ahead than the clock tolerance or expired at `now_ms`.
pub(crate) fn check_current(
    created_at_ms: i64,
    expires_at_ms: i64,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    if created_at_ms > now_ms.saturating_add(CLOCK_TOLERANCE_MS) {
        return Err(CollaborationError::NotYetValid);
    }
    if now_ms >= expires_at_ms {
        return Err(CollaborationError::Expired);
    }
    Ok(())
}

/// A fresh random array.
pub(crate) fn random_array<const N: usize>() -> Result<[u8; N], CollaborationError> {
    let mut bytes = [0u8; N];
    random_bytes(&mut bytes).map_err(|_| CollaborationError::Random)?;
    Ok(bytes)
}
