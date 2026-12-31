//! Transcripts of voice recordings: the recognized words of an audio file with the time of each
//! one. They are device-local and derived from the audio, so they never sync, and a missing one is
//! recognized again.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::files::is_digest;
use crate::recordings::MAX_RECORDING_DURATION_MS;

/// Most words one transcript holds, far above what a person says in the longest recording.
const MAX_WORDS: usize = 60_000;
/// Most characters of one word.
const MAX_WORD_CHARS: usize = 200;
/// SQLite modifier of the oldest transcript kept for a recording that no note references, so Undo
/// brings a removed recording back with its words.
const UNREFERENCED_GRACE: &str = "-1 day";

/// A recognized word with its punctuation, and when it was said.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteTranscriptWord {
    text: String,
    /// Whether the word follows the one before it without a space.
    join: bool,
    /// Seconds from the start of the audio.
    start: f64,
    end: f64,
}

fn validate(sha256: &str, words: &[QuickNoteTranscriptWord]) -> Result<(), String> {
    if !is_digest(sha256) {
        return Err("quick note recording digest is invalid".to_string());
    }
    if words.len() > MAX_WORDS {
        return Err("quick note transcript has too many words".to_string());
    }
    // A recognizer can place the last word slightly after the measured length.
    let latest = f64::from(MAX_RECORDING_DURATION_MS) / 1000.0 * 2.0;
    for word in words {
        if word.text.chars().count() > MAX_WORD_CHARS {
            return Err("quick note transcript word is too long".to_string());
        }
        if !(0.0..=latest).contains(&word.start) || !(0.0..=latest).contains(&word.end) {
            return Err("quick note transcript word time is out of range".to_string());
        }
    }
    Ok(())
}

/// Reads the words of a recording, or `None` when this device has not recognized it. A recording
/// without speech has no words.
pub async fn load_transcript_from_pool(
    pool: &SqlitePool,
    sha256: &str,
) -> Result<Option<Vec<QuickNoteTranscriptWord>>, String> {
    let words: Option<String> =
        sqlx::query_scalar("SELECT words FROM quick_note_recording_transcripts WHERE sha256 = ?")
            .bind(sha256)
            .fetch_optional(pool)
            .await
            .map_err(|error| format!("load quick note transcript: {error}"))?;
    words
        .map(|words| {
            serde_json::from_str(&words)
                .map_err(|error| format!("decode quick note transcript: {error}"))
        })
        .transpose()
}

/// Keeps the words of a recording, in place of earlier ones.
pub async fn save_transcript_from_pool(
    pool: &SqlitePool,
    sha256: &str,
    words: &[QuickNoteTranscriptWord],
) -> Result<(), String> {
    validate(sha256, words)?;
    let words = serde_json::to_string(words)
        .map_err(|error| format!("encode quick note transcript: {error}"))?;
    sqlx::query(
        "INSERT INTO quick_note_recording_transcripts (sha256, words) VALUES (?, ?)
         ON CONFLICT(sha256) DO UPDATE SET words = excluded.words, created_at = excluded.created_at",
    )
    .bind(sha256)
    .bind(words)
    .execute(pool)
    .await
    .map_err(|error| format!("save quick note transcript: {error}"))?;
    delete_unreferenced(pool).await
}

/// Deletes the transcripts of recordings that no note references any more.
pub(crate) async fn delete_unreferenced(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM quick_note_recording_transcripts
         WHERE created_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)
           AND NOT EXISTS (
             SELECT 1 FROM quick_note_recordings AS recording
             WHERE recording.sha256 = quick_note_recording_transcripts.sha256
           )",
    )
    .bind(UNREFERENCED_GRACE)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|error| format!("delete unreferenced quick note transcripts: {error}"))
}
