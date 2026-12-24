//! The parts of a turn prompt that providers without a field of their own for instructions and
//! mentions receive as text.

use crate::models::*;
use base64::{Engine, engine::general_purpose};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

const MAX_PROMPT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_ATTACHMENT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// SHA-256 of normalized developer instructions, naming what a live session already received.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstructionsDigest([u8; 32]);

impl InstructionsDigest {
    fn of(normalized: &str) -> Self {
        Self(Sha256::digest(normalized.as_bytes()).into())
    }

    /// Digest of `instructions` as [`append_instructions`] would send them, or `None` when they
    /// normalize to nothing.
    pub(crate) fn of_instructions(instructions: &str) -> Option<Self> {
        normalized_instructions(instructions).map(|normalized| Self::of(&normalized))
    }
}

/// Developer instructions with line endings unified and outer whitespace removed, or `None`
/// when nothing is left.
fn normalized_instructions(instructions: &str) -> Option<String> {
    let normalized = instructions.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// The text a person wrote for one turn.
pub(crate) fn checked_prompt(request: &SendTurnRequest, provider_name: &str) -> ChatResult<String> {
    if request.prompt.len() > MAX_PROMPT_BYTES || request.prompt.contains('\0') {
        return Err(ChatError::validation(
            "prompt",
            format!("{provider_name} prompt exceeds the supported limit"),
        ));
    }
    Ok(request.prompt.clone())
}

/// Appends each mentioned path to `text` as an `@path` line.
pub(crate) fn append_mentions(text: &mut String, mentions: &[WorkspaceMentionReference]) {
    if mentions.is_empty() {
        return;
    }
    text.push_str("\n\nReferenced workspace paths:\n");
    text.push_str(
        &mentions
            .iter()
            .map(|mention| format!("@{}", mention.relative_path))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// Appends the developer instructions of `request` to `text`, unless `delivered` names the same
/// normalized text. Returns the digest of what it appended.
pub(crate) fn append_instructions(
    text: &mut String,
    request: &SendTurnRequest,
    delivered: Option<InstructionsDigest>,
    provider_name: &str,
) -> ChatResult<Option<InstructionsDigest>> {
    let Some(instructions) = request.developer_instructions.as_deref() else {
        return Ok(None);
    };
    if instructions.len() > MAX_TEXT_ATTACHMENT_BYTES || instructions.contains('\0') {
        return Err(ChatError::validation(
            "developerInstructions",
            format!("{provider_name} developer instructions exceed the supported limit"),
        ));
    }
    let Some(normalized) = normalized_instructions(instructions) else {
        return Ok(None);
    };
    let digest = InstructionsDigest::of(&normalized);
    if delivered == Some(digest) {
        return Ok(None);
    }
    text.push_str("\n\nAdditional Ganbaru instructions:\n");
    text.push_str(&normalized);
    Ok(Some(digest))
}

/// The text of a `text_snippet` attachment.
pub(crate) fn attached_text<'a>(
    attachment: &'a PromptAttachmentReference,
    provider_name: &str,
) -> ChatResult<&'a str> {
    let text = attachment.text_content.as_deref().ok_or_else(|| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} text context is unavailable"),
        )
    })?;
    if text.len() > MAX_TEXT_ATTACHMENT_BYTES || text.contains('\0') {
        return Err(ChatError::validation(
            "attachments",
            format!("{provider_name} text context exceeds the supported limit"),
        ));
    }
    Ok(text)
}

/// An image attachment as `{type, data, mimeType}` with Base64 data.
pub(crate) async fn image_content(
    attachment: &PromptAttachmentReference,
    provider_name: &str,
) -> ChatResult<Value> {
    let path = attachment.local_path.as_deref().ok_or_else(|| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is unavailable"),
        )
    })?;
    let path = Path::new(path);
    let metadata = tokio::fs::metadata(path).await.map_err(|_| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is unavailable"),
        )
    })?;
    if !path.is_absolute() || !metadata.is_file() || metadata.len() > MAX_IMAGE_BYTES {
        return Err(ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is invalid or oversized"),
        ));
    }
    let mime = attachment
        .mime_type
        .as_deref()
        .filter(|value| {
            matches!(
                *value,
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        })
        .ok_or_else(|| {
            ChatError::validation(
                "attachments",
                format!("{provider_name} image type is unsupported"),
            )
        })?;
    let bytes = tokio::fs::read(path).await.map_err(|_| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment could not be read"),
        )
    })?;
    Ok(json!({
        "type": "image",
        "data": general_purpose::STANDARD.encode(bytes),
        "mimeType": mime,
    }))
}
