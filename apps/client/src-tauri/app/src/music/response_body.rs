//! Size-capped reading of the answers of online music services.

use reqwest::Response;

/// Reads a response body chunk by chunk, abandoning it as soon as it exceeds `limit` bytes.
pub(super) async fn read_bounded_body(mut response: Response, limit: usize) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}
