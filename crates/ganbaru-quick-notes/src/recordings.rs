//! Note voice recordings: ordered rows that reference content-addressed audio files under
//! [`RECORDINGS_DIR`], and importing and reading those files. The managed asset sweep of
//! `ganbaru-sync-replica` removes files that nothing references any more.
//!
//! The webview records the audio and measures its length; this module recognizes the container
//! from the bytes, so a file's type never rests on what the caller claims.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ganbaru_sync::assets::{AssetRef, file_name};
pub use ganbaru_sync::domains::quick_notes::{
    MAX_RECORDING_BYTES, MAX_RECORDING_DURATION_MS, MAX_RECORDINGS, RECORDING_CONTENT_TYPES,
};
use ganbaru_sync::domains::quick_notes::{
    NoteRecording, RecordingError, decode_recordings, recordings_blob, validate_recordings,
};
use ganbaru_sync_contracts::Value;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool, Transaction};

use crate::files::{hex_digest, is_digest, read_capped, read_verified, write_content_file};

/// Vault-relative directory of note recording files.
pub const RECORDINGS_DIR: &str = "assets/quick-notes/recordings";

/// How far into a WebM file its EBML header names the document type.
const WEBM_HEADER_WINDOW: usize = 64;

/// A note's reference to a recording file, with its length for display.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteRecording {
    sha256: String,
    content_type: String,
    byte_size: u32,
    duration_ms: u32,
}

impl From<NoteRecording> for QuickNoteRecording {
    fn from(recording: NoteRecording) -> Self {
        Self {
            sha256: recording.sha256,
            content_type: recording.content_type,
            byte_size: recording.byte_size,
            duration_ms: recording.duration_ms,
        }
    }
}

impl From<&QuickNoteRecording> for NoteRecording {
    fn from(recording: &QuickNoteRecording) -> Self {
        Self {
            sha256: recording.sha256.clone(),
            content_type: recording.content_type.clone(),
            byte_size: recording.byte_size,
            duration_ms: recording.duration_ms,
        }
    }
}

/// A stored recording file: the reference a note saves once the webview adds the length it
/// measured.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteRecordingFile {
    sha256: String,
    content_type: String,
    byte_size: u32,
}

impl QuickNoteRecordingFile {
    /// Builds a file reference from its digest, content type, and size.
    pub fn new(sha256: String, content_type: String, byte_size: u32) -> Self {
        Self {
            sha256,
            content_type,
            byte_size,
        }
    }

    /// Lowercase hex SHA-256 of the file.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Media type of the file, such as `audio/webm`.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// File name with the extension of the content type, such as `{sha256}.webm`.
    pub fn file_name(&self) -> Result<String, QuickNoteRecordingError> {
        if !RECORDING_CONTENT_TYPES.contains(&self.content_type.as_str()) {
            return Err(QuickNoteRecordingError::Unsupported);
        }
        if !is_digest(&self.sha256) {
            return Err(QuickNoteRecordingError::Failed(
                "quick note recording digest is invalid".to_string(),
            ));
        }
        file_name(&self.sha256, &self.content_type)
            .map_err(|error| QuickNoteRecordingError::Failed(error.to_string()))
    }
}

/// Stable recording file outcomes, independent of diagnostic wording.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum QuickNoteRecordingError {
    /// The bytes are not a WebM, Ogg, or MP4 audio file.
    Unsupported,
    /// The file exceeds the recording size limit.
    TooLarge,
    /// The file is not on this device, or its bytes do not match its name.
    Unavailable,
    Failed(String),
}

impl From<String> for QuickNoteRecordingError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

/// The directory of recording files in a vault.
pub fn recordings_dir(vault_root: &Path) -> PathBuf {
    vault_root.join(RECORDINGS_DIR)
}

/// The path of a recording file in a vault, after checking the name it derives.
pub fn recording_path(
    vault_root: &Path,
    file: &QuickNoteRecordingFile,
) -> Result<PathBuf, QuickNoteRecordingError> {
    Ok(recordings_dir(vault_root).join(file.file_name()?))
}

/// Checks a recording list a note is saved with.
pub(crate) fn validate_note_recordings(recordings: &[QuickNoteRecording]) -> Result<(), String> {
    let recordings = recordings
        .iter()
        .map(NoteRecording::from)
        .collect::<Vec<_>>();
    validate_recordings(&recordings).map_err(|error: RecordingError| error.to_string())
}

/// Recordings of a recordings group value.
pub(crate) fn recordings_from_value(value: &Value) -> Result<Vec<QuickNoteRecording>, String> {
    let bytes = recordings_blob(value).map_err(|error| error.to_string())?;
    Ok(decode_recordings(bytes)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(QuickNoteRecording::from)
        .collect())
}

/// Replaces the recording rows of a note.
pub(crate) async fn replace_recordings(
    tx: &mut Transaction<'_, Sqlite>,
    note_id: &str,
    recordings: &[QuickNoteRecording],
) -> Result<(), String> {
    sqlx::query("DELETE FROM quick_note_recordings WHERE note_id = ?")
        .bind(note_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("clear quick note recordings: {error}"))?;
    for (sort_order, recording) in recordings.iter().enumerate() {
        sqlx::query(
            "INSERT INTO quick_note_recordings (
                note_id, sort_order, sha256, content_type, byte_size, duration_ms
             ) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(note_id)
        .bind(sort_order as i64)
        .bind(&recording.sha256)
        .bind(&recording.content_type)
        .bind(i64::from(recording.byte_size))
        .bind(i64::from(recording.duration_ms))
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("insert quick note recording: {error}"))?;
    }
    Ok(())
}

#[derive(Debug, FromRow)]
struct QuickNoteRecordingRow {
    note_id: String,
    sha256: String,
    content_type: String,
    byte_size: i64,
    duration_ms: i64,
}

fn stored_u32(value: i64, label: &str) -> Result<u32, String> {
    u32::try_from(value).map_err(|_| format!("stored quick note recording {label} is invalid"))
}

fn recording_from_row(row: QuickNoteRecordingRow) -> Result<(String, QuickNoteRecording), String> {
    Ok((
        row.note_id,
        QuickNoteRecording {
            sha256: row.sha256,
            content_type: row.content_type,
            byte_size: stored_u32(row.byte_size, "size")?,
            duration_ms: stored_u32(row.duration_ms, "duration")?,
        },
    ))
}

/// Recording rows of the given notes, in note order.
pub(crate) async fn load_recordings(
    pool: &SqlitePool,
    note_ids: &[String],
) -> Result<HashMap<String, Vec<QuickNoteRecording>>, String> {
    let mut by_note: HashMap<String, Vec<QuickNoteRecording>> = HashMap::new();
    if note_ids.is_empty() {
        return Ok(by_note);
    }
    let mut query = QueryBuilder::<Sqlite>::new(
        "SELECT note_id, sha256, content_type, byte_size, duration_ms
         FROM quick_note_recordings WHERE note_id IN (",
    );
    {
        let mut separated = query.separated(", ");
        for id in note_ids {
            separated.push_bind(id);
        }
    }
    query.push(") ORDER BY note_id, sort_order");
    let rows = query
        .build_query_as::<QuickNoteRecordingRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| format!("load quick note recordings: {error}"))?;
    for row in rows {
        let (note_id, recording) = recording_from_row(row)?;
        by_note.entry(note_id).or_default().push(recording);
    }
    Ok(by_note)
}

/// Recording rows of one note inside a transaction.
pub(crate) async fn load_note_recordings(
    tx: &mut Transaction<'_, Sqlite>,
    note_id: &str,
) -> Result<Vec<QuickNoteRecording>, String> {
    sqlx::query_as::<_, QuickNoteRecordingRow>(
        "SELECT note_id, sha256, content_type, byte_size, duration_ms
         FROM quick_note_recordings WHERE note_id = ? ORDER BY sort_order",
    )
    .bind(note_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("load quick note recordings: {error}"))?
    .into_iter()
    .map(|row| recording_from_row(row).map(|(_, recording)| recording))
    .collect()
}

/// The audio container of `bytes`, from its signature: an EBML header whose document type is
/// WebM, an Ogg page, or an MP4 file type box.
pub fn sniff_recording_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let header = &bytes[..bytes.len().min(WEBM_HEADER_WINDOW)];
        return header
            .windows(4)
            .any(|window| window == b"webm")
            .then_some("audio/webm");
    }
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return Some("audio/mp4");
    }
    None
}

fn too_large(length: usize) -> bool {
    u32::try_from(length).map_or(true, |length| length > MAX_RECORDING_BYTES)
}

/// Describes recording bytes as a stored file after checking their type and size.
pub fn describe_recording(bytes: &[u8]) -> Result<QuickNoteRecordingFile, QuickNoteRecordingError> {
    if bytes.is_empty() {
        return Err(QuickNoteRecordingError::Unsupported);
    }
    if too_large(bytes.len()) {
        return Err(QuickNoteRecordingError::TooLarge);
    }
    let content_type = sniff_recording_type(bytes).ok_or(QuickNoteRecordingError::Unsupported)?;
    Ok(QuickNoteRecordingFile::new(
        hex_digest(bytes),
        content_type.to_string(),
        bytes.len() as u32,
    ))
}

/// Stores recording bytes in the vault and returns the file a note references.
///
/// An identical file that already exists is kept and its modification time refreshed, so
/// cleanup treats it as new for the grace period.
pub fn import_recording(
    vault_root: &Path,
    bytes: &[u8],
) -> Result<QuickNoteRecordingFile, QuickNoteRecordingError> {
    let file = describe_recording(bytes)?;
    write_content_file(
        &recordings_dir(vault_root),
        &file.file_name()?,
        bytes,
        "recording",
    )?;
    Ok(file)
}

/// Reads a recording file of the vault and checks that its bytes match its name.
pub fn read_recording(
    vault_root: &Path,
    file: &QuickNoteRecordingFile,
) -> Result<Vec<u8>, QuickNoteRecordingError> {
    let path = recording_path(vault_root, file)?;
    read_verified(&path, &file.sha256, MAX_RECORDING_BYTES, "recording")?
        .ok_or(QuickNoteRecordingError::Unavailable)
}

/// Checks a Quick note recording that sync received, given the file that holds its bytes after
/// their size and digest matched the reference: the bytes must be a supported audio container
/// within the size limit, of the content type the reference names. Sync registers it as the
/// check of [`ganbaru_sync::manifest::vault::quick_notes::RECORDINGS_CLASS`].
pub fn check_synced_recording(asset: &AssetRef, path: &Path) -> Result<(), String> {
    let bytes = read_capped(path, MAX_RECORDING_BYTES)
        .map_err(|error| format!("read synced quick note recording: {error}"))?
        .ok_or_else(|| "the recording exceeds the recording size limit".to_string())?;
    let described = describe_recording(&bytes)
        .map_err(|error| format!("the bytes are not a supported recording: {error:?}"))?;
    if described.content_type != asset.content_type() {
        return Err(format!(
            "the bytes are {} but the reference names {}",
            described.content_type,
            asset.content_type()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a WebM file: the EBML magic and a header naming the `webm` document type.
    fn webm_bytes() -> Vec<u8> {
        let mut bytes = vec![0x1a, 0x45, 0xdf, 0xa3, 0x9f, 0x42, 0x86, 0x81, 0x01];
        bytes.extend_from_slice(&[0x42, 0x82, 0x84]);
        bytes.extend_from_slice(b"webm");
        bytes.extend_from_slice(&[0x42, 0x87, 0x81, 0x04, 0x18, 0x53, 0x80, 0x67]);
        bytes
    }

    /// A vault folder of its own under the system temporary directory.
    struct TestVault(PathBuf);

    impl TestVault {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    fn test_vault() -> TestVault {
        let mut nonce = [0_u8; 8];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce).unwrap();
        let path = std::env::temp_dir().join(format!(
            "ganbaru-quick-note-recordings-{}",
            hex_digest(&nonce)
        ));
        std::fs::create_dir_all(&path).unwrap();
        TestVault(path)
    }

    #[test]
    fn containers_are_recognized_from_their_signatures() {
        assert_eq!(sniff_recording_type(&webm_bytes()), Some("audio/webm"));
        assert_eq!(
            sniff_recording_type(b"OggS\0\x02rest of the page"),
            Some("audio/ogg")
        );
        assert_eq!(
            sniff_recording_type(b"\0\0\0\x20ftypM4A \0\0\0\0"),
            Some("audio/mp4")
        );
    }

    #[test]
    fn other_bytes_are_not_recordings() {
        let mut matroska = vec![0x1a, 0x45, 0xdf, 0xa3, 0x42, 0x82, 0x88];
        matroska.extend_from_slice(b"matroska");
        assert_eq!(sniff_recording_type(&matroska), None);
        assert_eq!(sniff_recording_type(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(sniff_recording_type(b"ftyp"), None);
        assert_eq!(sniff_recording_type(&[]), None);
        assert_eq!(
            describe_recording(&[]),
            Err(QuickNoteRecordingError::Unsupported)
        );
        assert_eq!(
            describe_recording(b"plain text"),
            Err(QuickNoteRecordingError::Unsupported)
        );
    }

    #[test]
    fn oversized_bytes_are_refused_before_sniffing() {
        let mut bytes = webm_bytes();
        bytes.resize(MAX_RECORDING_BYTES as usize + 1, 0);
        assert_eq!(
            describe_recording(&bytes),
            Err(QuickNoteRecordingError::TooLarge)
        );
    }

    #[test]
    fn imports_are_content_addressed_and_read_back_verified() {
        let vault = test_vault();
        let bytes = webm_bytes();
        let file = import_recording(vault.path(), &bytes).unwrap();
        assert_eq!(file.content_type(), "audio/webm");
        assert_eq!(file.sha256(), hex_digest(&bytes));
        assert_eq!(file.byte_size, bytes.len() as u32);
        let path = recording_path(vault.path(), &file).unwrap();
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{}.webm", file.sha256())
        );
        assert_eq!(read_recording(vault.path(), &file).unwrap(), bytes);

        // A second import of the same bytes keeps the one file.
        assert_eq!(import_recording(vault.path(), &bytes).unwrap(), file);

        std::fs::write(&path, b"OggS tampered").unwrap();
        assert_eq!(
            read_recording(vault.path(), &file),
            Err(QuickNoteRecordingError::Unavailable)
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            read_recording(vault.path(), &file),
            Err(QuickNoteRecordingError::Unavailable)
        );
        std::fs::remove_dir_all(vault.path()).unwrap();
    }

    #[test]
    fn file_names_refuse_unknown_types_and_malformed_digests() {
        let digest = "ab".repeat(32);
        assert_eq!(
            QuickNoteRecordingFile::new(digest.clone(), "audio/mpeg".into(), 1).file_name(),
            Err(QuickNoteRecordingError::Unsupported)
        );
        assert!(matches!(
            QuickNoteRecordingFile::new("../x".into(), "audio/ogg".into(), 1).file_name(),
            Err(QuickNoteRecordingError::Failed(_))
        ));
        assert_eq!(
            QuickNoteRecordingFile::new(digest.clone(), "audio/mp4".into(), 1)
                .file_name()
                .unwrap(),
            format!("{digest}.m4a")
        );
    }
}
