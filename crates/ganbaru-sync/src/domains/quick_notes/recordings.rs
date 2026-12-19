//! Voice recording lists of Quick notes: references to content-addressed audio files in the
//! vault, with the canonical codec that carries them in the recordings group.

use std::fmt;

use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::{Field, Value};

use super::{SHA256_BYTES, digest_bytes, digest_hex};
use crate::adapter::AdapterError;

/// Voice recordings attached to one note.
pub const MAX_RECORDINGS: usize = 10;
/// Bytes in one recording file.
pub const MAX_RECORDING_BYTES: u32 = 24 * 1024 * 1024;
/// Length of one recording in milliseconds: thirty minutes.
pub const MAX_RECORDING_DURATION_MS: u32 = 30 * 60 * 1000;
/// Content types a recording may have, indexed by their codec byte. They are the containers
/// webview media recorders produce.
pub const RECORDING_CONTENT_TYPES: [&str; 3] = ["audio/webm", "audio/ogg", "audio/mp4"];
/// Characters of the longest content type in [`RECORDING_CONTENT_TYPES`].
pub const MAX_RECORDING_CONTENT_TYPE_CHARS: usize = {
    let mut longest = 0;
    let mut index = 0;
    while index < RECORDING_CONTENT_TYPES.len() {
        if RECORDING_CONTENT_TYPES[index].len() > longest {
            longest = RECORDING_CONTENT_TYPES[index].len();
        }
        index += 1;
    }
    longest
};

/// A reference from a note to a content-addressed audio file in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRecording {
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
    /// One of [`RECORDING_CONTENT_TYPES`].
    pub content_type: String,
    /// File length in bytes.
    pub byte_size: u32,
    /// Length of the audio in milliseconds.
    pub duration_ms: u32,
}

/// Why a recording list cannot belong to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingError {
    /// More than [`MAX_RECORDINGS`] recordings were given.
    TooManyRecordings,
    /// The same file appears twice.
    Duplicate,
    /// The digest is not 64 lowercase hex characters.
    Digest,
    /// The content type is not one of [`RECORDING_CONTENT_TYPES`].
    ContentType,
    /// The byte size is zero or exceeds [`MAX_RECORDING_BYTES`].
    Size,
    /// The duration is zero or exceeds [`MAX_RECORDING_DURATION_MS`].
    Duration,
}

impl fmt::Display for RecordingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyRecordings => write!(
                formatter,
                "a quick note cannot contain more than {MAX_RECORDINGS} recordings"
            ),
            Self::Duplicate => formatter.write_str("a quick note cannot contain a recording twice"),
            Self::Digest => formatter.write_str("quick note recording digest is invalid"),
            Self::ContentType => formatter.write_str("quick note recording type is unsupported"),
            Self::Size => write!(
                formatter,
                "quick note recordings must be between 1 and {MAX_RECORDING_BYTES} bytes"
            ),
            Self::Duration => write!(
                formatter,
                "quick note recordings must last between 1 and {MAX_RECORDING_DURATION_MS} milliseconds"
            ),
        }
    }
}

impl std::error::Error for RecordingError {}

fn content_type_code(content_type: &str) -> Option<u8> {
    RECORDING_CONTENT_TYPES
        .iter()
        .position(|candidate| *candidate == content_type)
        .and_then(|index| u8::try_from(index).ok())
}

/// Checks one recording reference against the codec bounds.
pub fn validate_recording(recording: &NoteRecording) -> Result<(), RecordingError> {
    if digest_bytes(&recording.sha256).is_none() {
        return Err(RecordingError::Digest);
    }
    if content_type_code(&recording.content_type).is_none() {
        return Err(RecordingError::ContentType);
    }
    if recording.byte_size == 0 || recording.byte_size > MAX_RECORDING_BYTES {
        return Err(RecordingError::Size);
    }
    if recording.duration_ms == 0 || recording.duration_ms > MAX_RECORDING_DURATION_MS {
        return Err(RecordingError::Duration);
    }
    Ok(())
}

/// Checks a whole recording list: count, every reference, and distinct files.
pub fn validate_recordings(recordings: &[NoteRecording]) -> Result<(), RecordingError> {
    if recordings.len() > MAX_RECORDINGS {
        return Err(RecordingError::TooManyRecordings);
    }
    for (index, recording) in recordings.iter().enumerate() {
        validate_recording(recording)?;
        if recordings[..index]
            .iter()
            .any(|previous| previous.sha256 == recording.sha256)
        {
            return Err(RecordingError::Duplicate);
        }
    }
    Ok(())
}

/// Encodes a recording list: a u32 count, then per recording the 32 digest bytes, a content
/// type byte, and u32 byte size and duration. Fails on a reference the codec cannot carry.
pub fn encode_recordings(recordings: &[NoteRecording]) -> Result<Vec<u8>, RecordingError> {
    let count = u32::try_from(recordings.len()).map_err(|_| RecordingError::TooManyRecordings)?;
    let mut writer = Writer::with_capacity(4 + recordings.len() * (SHA256_BYTES + 9));
    writer.u32(count);
    for recording in recordings {
        writer.raw(&digest_bytes(&recording.sha256).ok_or(RecordingError::Digest)?);
        writer.u8(content_type_code(&recording.content_type).ok_or(RecordingError::ContentType)?);
        writer.u32(recording.byte_size);
        writer.u32(recording.duration_ms);
    }
    Ok(writer.into_bytes())
}

/// Decodes a canonical recording list, refusing any list [`validate_recordings`] refuses.
pub fn decode_recordings(bytes: &[u8]) -> Result<Vec<NoteRecording>, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note recordings");
    let mut reader = Reader::new(bytes);
    let count = reader.u32().map_err(|_| INVALID)? as usize;
    if count > MAX_RECORDINGS {
        return Err(INVALID);
    }
    let mut recordings = Vec::with_capacity(count);
    for _ in 0..count {
        let digest = reader.array::<SHA256_BYTES>().map_err(|_| INVALID)?;
        let content_type = RECORDING_CONTENT_TYPES
            .get(usize::from(reader.u8().map_err(|_| INVALID)?))
            .ok_or(INVALID)?;
        recordings.push(NoteRecording {
            sha256: digest_hex(&digest),
            content_type: (*content_type).to_owned(),
            byte_size: reader.u32().map_err(|_| INVALID)?,
            duration_ms: reader.u32().map_err(|_| INVALID)?,
        });
    }
    reader.finish().map_err(|_| INVALID)?;
    validate_recordings(&recordings).map_err(|_| INVALID)?;
    Ok(recordings)
}

/// The single blob field of a recording list value.
pub fn recordings_blob(value: &Value) -> Result<&[u8], AdapterError> {
    match value.fields() {
        [Field::Blob(bytes)] => Ok(bytes),
        _ => Err(AdapterError("quick note recordings")),
    }
}

pub(super) fn recording_from_fields(fields: Vec<Field>) -> Result<NoteRecording, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note recording");
    let measure = |field: &Field| match field {
        Field::Integer(value) => u32::try_from(*value).map_err(|_| INVALID),
        _ => Err(INVALID),
    };
    let mut fields = fields.into_iter();
    match (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) {
        (
            Some(Field::Text(sha256)),
            Some(Field::Text(content_type)),
            Some(byte_size),
            Some(duration_ms),
            None,
        ) => Ok(NoteRecording {
            sha256,
            content_type,
            byte_size: measure(&byte_size)?,
            duration_ms: measure(&duration_ms)?,
        }),
        _ => Err(INVALID),
    }
}

pub(super) fn recording_fields(recording: NoteRecording) -> Vec<Field> {
    vec![
        Field::Text(recording.sha256),
        Field::Text(recording.content_type),
        Field::Integer(i64::from(recording.byte_size)),
        Field::Integer(i64::from(recording.duration_ms)),
    ]
}

/// Recording lists that reach the codec bounds: no recordings, and every content type at the
/// largest count, size, and duration.
pub(super) fn recording_samples() -> Vec<Vec<Vec<Field>>> {
    let full = (0..MAX_RECORDINGS)
        .map(|index| {
            let seed = u8::try_from(index).unwrap_or(u8::MAX);
            NoteRecording {
                sha256: digest_hex(&[seed; SHA256_BYTES]),
                content_type: RECORDING_CONTENT_TYPES[index % RECORDING_CONTENT_TYPES.len()]
                    .to_owned(),
                byte_size: if index == 0 { MAX_RECORDING_BYTES } else { 1 },
                duration_ms: if index == 1 {
                    MAX_RECORDING_DURATION_MS
                } else {
                    1
                },
            }
        })
        .map(recording_fields)
        .collect();
    vec![Vec::new(), full]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(seed: u8, content_type: &str) -> NoteRecording {
        NoteRecording {
            sha256: digest_hex(&[seed; SHA256_BYTES]),
            content_type: content_type.to_owned(),
            byte_size: 48_000,
            duration_ms: 5_000,
        }
    }

    #[test]
    fn recording_lists_round_trip_in_order() {
        let recordings = vec![recording(9, "audio/mp4"), recording(2, "audio/webm")];
        let bytes = encode_recordings(&recordings).unwrap();
        assert_eq!(decode_recordings(&bytes).unwrap(), recordings);
        let rows = recordings
            .iter()
            .cloned()
            .map(recording_fields)
            .collect::<Vec<_>>();
        let parsed = rows
            .into_iter()
            .map(recording_from_fields)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(parsed, recordings);
    }

    #[test]
    fn empty_recording_list_is_four_zero_bytes() {
        assert_eq!(encode_recordings(&[]).unwrap(), [0, 0, 0, 0]);
        assert_eq!(decode_recordings(&[0, 0, 0, 0]).unwrap(), Vec::new());
    }

    #[test]
    fn validation_refuses_bounds_duplicates_and_unknown_types() {
        let mut silent = recording(1, "audio/ogg");
        silent.duration_ms = 0;
        assert_eq!(validate_recording(&silent), Err(RecordingError::Duration));
        let mut long = recording(1, "audio/ogg");
        long.duration_ms = MAX_RECORDING_DURATION_MS + 1;
        assert_eq!(validate_recording(&long), Err(RecordingError::Duration));
        let mut empty = recording(1, "audio/ogg");
        empty.byte_size = 0;
        assert_eq!(validate_recording(&empty), Err(RecordingError::Size));
        let mut large = recording(1, "audio/ogg");
        large.byte_size = MAX_RECORDING_BYTES + 1;
        assert_eq!(validate_recording(&large), Err(RecordingError::Size));
        assert_eq!(
            validate_recording(&recording(1, "audio/mpeg")),
            Err(RecordingError::ContentType)
        );
        let mut uppercase = recording(0xab, "audio/webm");
        uppercase.sha256 = uppercase.sha256.to_ascii_uppercase();
        assert_eq!(encode_recordings(&[uppercase]), Err(RecordingError::Digest));
        let duplicate =
            encode_recordings(&[recording(1, "audio/webm"), recording(1, "audio/ogg")]).unwrap();
        assert!(decode_recordings(&duplicate).is_err());
        let many = (0..=MAX_RECORDINGS as u8)
            .map(|seed| recording(seed, "audio/webm"))
            .collect::<Vec<_>>();
        assert_eq!(
            validate_recordings(&many),
            Err(RecordingError::TooManyRecordings)
        );
        assert!(decode_recordings(&encode_recordings(&many).unwrap()).is_err());
    }

    #[test]
    fn decoding_refuses_unknown_type_codes_and_trailing_bytes() {
        let mut bytes = encode_recordings(&[recording(1, "audio/webm")]).unwrap();
        bytes[4 + SHA256_BYTES] = RECORDING_CONTENT_TYPES.len() as u8;
        assert!(decode_recordings(&bytes).is_err());
        let mut trailing = encode_recordings(&[recording(1, "audio/webm")]).unwrap();
        trailing.push(0);
        assert!(decode_recordings(&trailing).is_err());
    }

    #[test]
    fn rows_with_wrong_shapes_are_refused() {
        let mut rows = recording_fields(recording(1, "audio/webm"));
        rows[3] = Field::Integer(-1);
        assert!(recording_from_fields(rows).is_err());
        let mut extra = recording_fields(recording(1, "audio/webm"));
        extra.push(Field::Integer(1));
        assert!(recording_from_fields(extra).is_err());
    }
}
