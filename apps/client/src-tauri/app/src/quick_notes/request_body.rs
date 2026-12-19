//! File bytes carried by an import request: the raw request body on desktop, or base64 text on
//! Android, whose IPC cannot carry raw request bodies.

use base64::{Engine as _, engine::general_purpose};
use tauri::ipc::InvokeBody;

/// Why an import request carries no usable bytes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum BodyError {
    /// The JSON body has no `base64` text.
    Missing,
    /// The base64 text decodes to more than the limit allows.
    TooLarge,
    /// The base64 text does not decode.
    Malformed,
}

/// Base64 text of `max_bytes` bytes, with padding.
pub(super) const fn base64_chars(max_bytes: u32) -> usize {
    (max_bytes as usize).div_ceil(3) * 4
}

/// The bytes of an import request, refusing base64 text longer than `max_bytes` could need
/// before decoding it.
pub(super) fn request_bytes(body: &InvokeBody, max_bytes: u32) -> Result<Vec<u8>, BodyError> {
    match body {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        InvokeBody::Json(value) => {
            let encoded = value
                .get("base64")
                .and_then(|value| value.as_str())
                .ok_or(BodyError::Missing)?;
            if encoded.len() > base64_chars(max_bytes) {
                return Err(BodyError::TooLarge);
            }
            general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| BodyError::Malformed)
        }
    }
}
