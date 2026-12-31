//! Attachment limits that the composer checks before it sends anything.
//!
//! The values live in `apps/client/src/lib/chat/composer/attachment-limits.json`, which the
//! frontend's `composer/paste.ts` reads too.

/// The largest text attachment, in UTF-8 bytes.
pub const MAX_TEXT_SNIPPET_BYTES: usize = 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::MAX_TEXT_SNIPPET_BYTES;

    #[test]
    fn the_limits_match_the_table_of_the_composer() {
        let table: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/client/src/lib/chat/composer/attachment-limits.json"
        ))
        .unwrap();
        assert_eq!(
            table,
            serde_json::json!({ "maxTextSnippetBytes": MAX_TEXT_SNIPPET_BYTES })
        );
    }
}
