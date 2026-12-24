//! Quick notes adapter: the canonical text run, image list, and recording list codecs, the plain
//! text projection, lifecycle priorities, and image and recording asset references. The app
//! normalizes and projects bodies with these functions, so local writes and merged values agree
//! byte for byte.

use std::fmt;

use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::{Field, GroupId, TableId, Value};

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::assets::AssetRef;
use crate::manifest::vault::quick_notes::{
    ADAPTER, IMAGES_CLASS, IMAGES_OWNED, NOTES_TABLE, RECORDINGS_CLASS, RECORDINGS_OWNED,
    RUNS_OWNED, note_group,
};

mod recordings;

pub use recordings::{
    MAX_RECORDING_BYTES, MAX_RECORDING_CONTENT_TYPE_CHARS, MAX_RECORDING_DURATION_MS,
    MAX_RECORDINGS, NoteRecording, RECORDING_CONTENT_TYPES, RecordingError, decode_recordings,
    encode_recordings, recordings_blob, validate_recording, validate_recordings,
};

/// Text runs in one body.
pub const MAX_RUNS: usize = 4_096;
/// Characters in one body.
pub const MAX_BODY_CHARS: usize = 65_536;
/// Characters of body text in a recovery preview.
pub const PREVIEW_CHARS: usize = 240;

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const UNDERLINE: u8 = 4;
/// The heading level sits in the two bits after the inline styles.
const HEADING_SHIFT: u8 = 3;
/// Largest heading level: 1 is the large heading and 2 the small one.
pub const MAX_HEADING: u8 = 2;
const STYLE_BITS: u8 = BOLD | ITALIC | UNDERLINE | (0b11 << HEADING_SHIFT);
/// Largest UTF-8 length of one run: every character of a full body in four bytes.
const MAX_RUN_BYTES: usize = MAX_BODY_CHARS * 4;

/// One styled run of note body text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    /// Run text, never empty in a canonical list.
    pub content: String,
    /// Bold style.
    pub bold: bool,
    /// Italic style.
    pub italic: bool,
    /// Underline style.
    pub underline: bool,
    /// Heading level of the run's lines: 0 for normal text, up to [`MAX_HEADING`]. A line is one
    /// heading throughout, its ending line break included, so every run of a line carries the
    /// level of the line's first character.
    pub heading: u8,
}

impl TextRun {
    fn style(&self) -> u8 {
        (u8::from(self.bold) * BOLD)
            | (u8::from(self.italic) * ITALIC)
            | (u8::from(self.underline) * UNDERLINE)
            | (self.heading << HEADING_SHIFT)
    }

    fn from_style(content: String, style: u8) -> Self {
        Self {
            content,
            bold: style & BOLD != 0,
            italic: style & ITALIC != 0,
            underline: style & UNDERLINE != 0,
            heading: style >> HEADING_SHIFT,
        }
    }
}

/// Why a run list cannot become a note body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunError {
    /// More than [`MAX_RUNS`] runs were given.
    TooManyRuns,
    /// The text exceeds [`MAX_BODY_CHARS`].
    TooLong,
    /// The text contains a NUL character.
    Nul,
    /// A run names a heading level above [`MAX_HEADING`].
    Heading,
}

impl fmt::Display for RunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyRuns => write!(
                formatter,
                "quick note body cannot contain more than {MAX_RUNS} text runs"
            ),
            Self::TooLong => write!(
                formatter,
                "quick note body cannot exceed {MAX_BODY_CHARS} characters"
            ),
            Self::Nul => formatter.write_str("quick note body cannot contain NUL characters"),
            Self::Heading => write!(
                formatter,
                "quick note heading must be between 0 and {MAX_HEADING}"
            ),
        }
    }
}

impl std::error::Error for RunError {}

/// Canonical form of a run list: empty runs dropped, every piece of a line given the heading of
/// the line's first character, and adjacent runs of equal style merged.
pub fn normalize_runs(runs: &[TextRun]) -> Result<Vec<TextRun>, RunError> {
    if runs.len() > MAX_RUNS {
        return Err(RunError::TooManyRuns);
    }
    let mut output: Vec<TextRun> = Vec::new();
    let mut chars = 0;
    // The heading of the line under way, or none at the start of a line.
    let mut line_heading: Option<u8> = None;
    for run in runs.iter().filter(|run| !run.content.is_empty()) {
        if run.content.contains('\0') {
            return Err(RunError::Nul);
        }
        if run.heading > MAX_HEADING {
            return Err(RunError::Heading);
        }
        chars += run.content.chars().count();
        if chars > MAX_BODY_CHARS {
            return Err(RunError::TooLong);
        }
        for piece in run.content.split_inclusive('\n') {
            let heading = *line_heading.get_or_insert(run.heading);
            if piece.ends_with('\n') {
                line_heading = None;
            }
            let settled = TextRun {
                content: piece.to_owned(),
                heading,
                ..*run
            };
            match output.last_mut() {
                Some(previous) if previous.style() == settled.style() => {
                    previous.content.push_str(piece);
                }
                _ => output.push(settled),
            }
        }
    }
    if output.len() > MAX_RUNS {
        return Err(RunError::TooManyRuns);
    }
    Ok(output)
}

/// Plain text of a body: its runs concatenated.
pub fn plain_text(runs: &[TextRun]) -> String {
    runs.iter().map(|run| run.content.as_str()).collect()
}

/// Encodes a run list: a u32 count, then per run a style byte and u32-length UTF-8 text.
pub fn encode_runs(runs: &[TextRun]) -> Vec<u8> {
    let mut writer =
        Writer::with_capacity(4 + runs.iter().map(|run| 5 + run.content.len()).sum::<usize>());
    writer.u32(runs.len() as u32);
    for run in runs {
        writer.u8(run.style());
        writer.bytes_u32(run.content.as_bytes());
    }
    writer.into_bytes()
}

/// Decodes a canonical run list, refusing any other encoding.
pub fn decode_runs(bytes: &[u8]) -> Result<Vec<TextRun>, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note body");
    let mut reader = Reader::new(bytes);
    let count = reader.u32().map_err(|_| INVALID)? as usize;
    if count > MAX_RUNS {
        return Err(INVALID);
    }
    let mut runs: Vec<TextRun> = Vec::with_capacity(count.min(reader.remaining() / 6));
    let mut chars = 0;
    for _ in 0..count {
        let style = reader.u8().map_err(|_| INVALID)?;
        if style & !STYLE_BITS != 0 {
            return Err(INVALID);
        }
        let text = reader
            .bytes_u32(MAX_RUN_BYTES, "run")
            .map_err(|_| INVALID)?;
        let text = std::str::from_utf8(text).map_err(|_| INVALID)?;
        if text.is_empty() || text.contains('\0') {
            return Err(INVALID);
        }
        chars += text.chars().count();
        if chars > MAX_BODY_CHARS {
            return Err(INVALID);
        }
        let run = TextRun::from_style(text.to_owned(), style);
        if run.heading > MAX_HEADING {
            return Err(INVALID);
        }
        if let Some(previous) = runs.last() {
            // Equal neighbours merge, and a run that continues a line keeps the line's heading.
            let continues_line = !previous.content.ends_with('\n');
            if previous.style() == style || (continues_line && previous.heading != run.heading) {
                return Err(INVALID);
            }
        }
        runs.push(run);
    }
    reader.finish().map_err(|_| INVALID)?;
    Ok(runs)
}

/// Images attached to one note.
pub const MAX_IMAGES: usize = 24;
/// Bytes in one image file.
pub const MAX_IMAGE_BYTES: u32 = 25 * 1024 * 1024;
/// Displayed width or height of one image.
pub const MAX_IMAGE_DIMENSION: u32 = 16_384;
/// Displayed pixels of one image.
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;
/// Content types an image may have, indexed by their codec byte.
pub const IMAGE_CONTENT_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const SHA256_BYTES: usize = 32;
/// Characters of the lowercase hex SHA-256 naming an image file.
pub const SHA256_HEX_CHARS: usize = crate::assets::SHA256_HEX_CHARS;
/// Background designs a note may show behind its content, by the name it stores.
pub const BACKGROUND_DESIGNS: [&str; 14] = [
    "clouds",
    "leaves",
    "stars",
    "mountains",
    "beach",
    "city",
    "food",
    "groceries",
    "study",
    "science",
    "mind",
    "art",
    "music",
    "confetti",
];
/// Characters a stored background design name may have, with room for designs added later.
pub const MAX_BACKGROUND_CHARS: usize = 32;
/// Characters in one checklist item.
pub const MAX_ITEM_CHARS: usize = 2_000;
/// Checklist items one note may hold.
pub const MAX_ITEMS: usize = 500;
/// Reminders one note may hold.
pub const MAX_REMINDERS: usize = 32;
/// The latest reminder time in Unix milliseconds, the last millisecond of the year 9999 UTC.
pub const MAX_REMINDER_MS: i64 = 253_402_300_799_999;
/// Characters of the longest content type in [`IMAGE_CONTENT_TYPES`].
pub const MAX_CONTENT_TYPE_CHARS: usize = {
    let mut longest = 0;
    let mut index = 0;
    while index < IMAGE_CONTENT_TYPES.len() {
        if IMAGE_CONTENT_TYPES[index].len() > longest {
            longest = IMAGE_CONTENT_TYPES[index].len();
        }
        index += 1;
    }
    longest
};

/// A reference from a note to a content-addressed image file in the vault.
///
/// The file is named by the lowercase hex SHA-256 of its bytes. Width and height are the
/// displayed dimensions, after orientation metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteImage {
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
    /// One of [`IMAGE_CONTENT_TYPES`].
    pub content_type: String,
    /// File length in bytes.
    pub byte_size: u32,
    /// Displayed width in pixels.
    pub width: u32,
    /// Displayed height in pixels.
    pub height: u32,
}

/// Why an image list cannot belong to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// More than [`MAX_IMAGES`] images were given.
    TooManyImages,
    /// The same file appears twice.
    Duplicate,
    /// The digest is not 64 lowercase hex characters.
    Digest,
    /// The content type is not one of [`IMAGE_CONTENT_TYPES`].
    ContentType,
    /// The byte size is zero or exceeds [`MAX_IMAGE_BYTES`].
    Size,
    /// A dimension is zero, or the geometry exceeds [`MAX_IMAGE_DIMENSION`] or
    /// [`MAX_IMAGE_PIXELS`].
    Dimensions,
}

impl fmt::Display for ImageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyImages => write!(
                formatter,
                "a quick note cannot contain more than {MAX_IMAGES} images"
            ),
            Self::Duplicate => formatter.write_str("a quick note cannot contain an image twice"),
            Self::Digest => formatter.write_str("quick note image digest is invalid"),
            Self::ContentType => formatter.write_str("quick note image type is unsupported"),
            Self::Size => write!(
                formatter,
                "quick note images must be between 1 and {MAX_IMAGE_BYTES} bytes"
            ),
            Self::Dimensions => formatter.write_str("quick note image dimensions are too large"),
        }
    }
}

impl std::error::Error for ImageError {}

fn content_type_code(content_type: &str) -> Option<u8> {
    IMAGE_CONTENT_TYPES
        .iter()
        .position(|candidate| *candidate == content_type)
        .and_then(|index| u8::try_from(index).ok())
}

fn digest_bytes(sha256: &str) -> Option<[u8; SHA256_BYTES]> {
    let text = sha256.as_bytes();
    if text.len() != SHA256_BYTES * 2 {
        return None;
    }
    let nibble = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let mut digest = [0; SHA256_BYTES];
    for (index, [high, low]) in text.as_chunks::<2>().0.iter().enumerate() {
        digest[index] = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(digest)
}

fn digest_hex(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    digest
        .iter()
        .flat_map(|byte| [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 0x0f)]])
        .map(char::from)
        .collect()
}

/// Checks one image reference against the codec bounds.
pub fn validate_image(image: &NoteImage) -> Result<(), ImageError> {
    if digest_bytes(&image.sha256).is_none() {
        return Err(ImageError::Digest);
    }
    if content_type_code(&image.content_type).is_none() {
        return Err(ImageError::ContentType);
    }
    if image.byte_size == 0 || image.byte_size > MAX_IMAGE_BYTES {
        return Err(ImageError::Size);
    }
    if image.width == 0
        || image.height == 0
        || image.width > MAX_IMAGE_DIMENSION
        || image.height > MAX_IMAGE_DIMENSION
        || u64::from(image.width) * u64::from(image.height) > MAX_IMAGE_PIXELS
    {
        return Err(ImageError::Dimensions);
    }
    Ok(())
}

/// Checks a whole image list: count, every reference, and distinct files.
pub fn validate_images(images: &[NoteImage]) -> Result<(), ImageError> {
    if images.len() > MAX_IMAGES {
        return Err(ImageError::TooManyImages);
    }
    for (index, image) in images.iter().enumerate() {
        validate_image(image)?;
        if images[..index]
            .iter()
            .any(|previous| previous.sha256 == image.sha256)
        {
            return Err(ImageError::Duplicate);
        }
    }
    Ok(())
}

/// Encodes an image list: a u32 count, then per image the 32 digest bytes, a content type
/// byte, and u32 byte size, width, and height. Fails on a reference the codec cannot carry.
pub fn encode_images(images: &[NoteImage]) -> Result<Vec<u8>, ImageError> {
    let count = u32::try_from(images.len()).map_err(|_| ImageError::TooManyImages)?;
    let mut writer = Writer::with_capacity(4 + images.len() * (SHA256_BYTES + 13));
    writer.u32(count);
    for image in images {
        writer.raw(&digest_bytes(&image.sha256).ok_or(ImageError::Digest)?);
        writer.u8(content_type_code(&image.content_type).ok_or(ImageError::ContentType)?);
        writer.u32(image.byte_size);
        writer.u32(image.width);
        writer.u32(image.height);
    }
    Ok(writer.into_bytes())
}

/// Decodes a canonical image list, refusing any list [`validate_images`] refuses.
pub fn decode_images(bytes: &[u8]) -> Result<Vec<NoteImage>, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note images");
    let mut reader = Reader::new(bytes);
    let count = reader.u32().map_err(|_| INVALID)? as usize;
    if count > MAX_IMAGES {
        return Err(INVALID);
    }
    let mut images = Vec::with_capacity(count);
    for _ in 0..count {
        let digest = reader.array::<SHA256_BYTES>().map_err(|_| INVALID)?;
        let content_type = IMAGE_CONTENT_TYPES
            .get(usize::from(reader.u8().map_err(|_| INVALID)?))
            .ok_or(INVALID)?;
        images.push(NoteImage {
            sha256: digest_hex(&digest),
            content_type: (*content_type).to_owned(),
            byte_size: reader.u32().map_err(|_| INVALID)?,
            width: reader.u32().map_err(|_| INVALID)?,
            height: reader.u32().map_err(|_| INVALID)?,
        });
    }
    reader.finish().map_err(|_| INVALID)?;
    validate_images(&images).map_err(|_| INVALID)?;
    Ok(images)
}

/// The Quick notes adapter.
#[derive(Debug, Clone, Copy, Default)]
pub struct QuickNotesAdapter;

fn body_blob(value: &Value) -> Result<&[u8], AdapterError> {
    match value.fields() {
        [Field::Blob(bytes)] => Ok(bytes),
        _ => Err(AdapterError("quick note body")),
    }
}

fn run_from_fields(fields: Vec<Field>) -> Result<TextRun, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note text run");
    let flag = |field: &Field| match field {
        Field::Integer(0) => Ok(false),
        Field::Integer(1) => Ok(true),
        _ => Err(INVALID),
    };
    match fields.as_slice() {
        [
            Field::Text(_),
            bold,
            italic,
            underline,
            Field::Integer(heading),
        ] => {
            let (bold, italic, underline) = (flag(bold)?, flag(italic)?, flag(underline)?);
            let heading = u8::try_from(*heading)
                .ok()
                .filter(|heading| *heading <= MAX_HEADING)
                .ok_or(INVALID)?;
            let Some(Field::Text(content)) = fields.into_iter().next() else {
                return Err(INVALID);
            };
            Ok(TextRun {
                content,
                bold,
                italic,
                underline,
                heading,
            })
        }
        _ => Err(INVALID),
    }
}

/// The single blob field of an image list value.
pub fn images_blob(value: &Value) -> Result<&[u8], AdapterError> {
    match value.fields() {
        [Field::Blob(bytes)] => Ok(bytes),
        _ => Err(AdapterError("quick note images")),
    }
}

fn image_from_fields(fields: Vec<Field>) -> Result<NoteImage, AdapterError> {
    const INVALID: AdapterError = AdapterError("quick note image");
    let dimension = |field: &Field| match field {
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
        fields.next(),
    ) {
        (
            Some(Field::Text(sha256)),
            Some(Field::Text(content_type)),
            Some(byte_size),
            Some(width),
            Some(height),
            None,
        ) => Ok(NoteImage {
            sha256,
            content_type,
            byte_size: dimension(&byte_size)?,
            width: dimension(&width)?,
            height: dimension(&height)?,
        }),
        _ => Err(INVALID),
    }
}

fn is_body(table: TableId, group: GroupId) -> bool {
    table == NOTES_TABLE && group == note_group::BODY
}

fn image_fields(image: NoteImage) -> Vec<Field> {
    vec![
        Field::Text(image.sha256),
        Field::Text(image.content_type),
        Field::Integer(i64::from(image.byte_size)),
        Field::Integer(i64::from(image.width)),
        Field::Integer(i64::from(image.height)),
    ]
}

fn run_fields(run: TextRun) -> Vec<Field> {
    vec![
        Field::Text(run.content),
        Field::Integer(i64::from(run.bold)),
        Field::Integer(i64::from(run.italic)),
        Field::Integer(i64::from(run.underline)),
        Field::Integer(i64::from(run.heading)),
    ]
}

/// Image lists that reach the codec bounds: no images, and every content type at the largest
/// count, size, and dimensions.
fn image_samples() -> Vec<Vec<Vec<Field>>> {
    let full = (0..MAX_IMAGES)
        .map(|index| {
            let seed = u8::try_from(index).unwrap_or(u8::MAX);
            NoteImage {
                sha256: digest_hex(&[seed; SHA256_BYTES]),
                content_type: IMAGE_CONTENT_TYPES[index % IMAGE_CONTENT_TYPES.len()].to_owned(),
                byte_size: if index == 0 { MAX_IMAGE_BYTES } else { 1 },
                width: if index == 1 { MAX_IMAGE_DIMENSION } else { 1 },
                height: if index == 2 { MAX_IMAGE_DIMENSION } else { 1 },
            }
        })
        .map(image_fields)
        .collect();
    vec![Vec::new(), full]
}

/// Run lists that reach the codec bounds: an empty body, every style on lines of its own, and a
/// body of the largest length in multibyte characters.
fn run_samples() -> Vec<Vec<Vec<Field>>> {
    let styles = (0..=STYLE_BITS)
        .filter(|style| style >> HEADING_SHIFT <= MAX_HEADING)
        .map(|style| TextRun::from_style(format!("run {style} \u{e9}\u{1f600}\n"), style))
        .map(run_fields)
        .collect();
    let longest = vec![run_fields(TextRun::from_style(
        "\u{1f600}".repeat(MAX_BODY_CHARS),
        BOLD,
    ))];
    vec![Vec::new(), styles, longest]
}

impl DomainAdapter for QuickNotesAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn encode_owned(
        &self,
        table: TableId,
        owned: &str,
        rows: Vec<Vec<Field>>,
    ) -> Result<Vec<u8>, AdapterError> {
        match (table, owned) {
            (NOTES_TABLE, IMAGES_OWNED) => {
                let images = rows
                    .into_iter()
                    .map(image_from_fields)
                    .collect::<Result<Vec<_>, _>>()?;
                validate_images(&images).map_err(|_| AdapterError("quick note images"))?;
                encode_images(&images).map_err(|_| AdapterError("quick note images"))
            }
            (NOTES_TABLE, RECORDINGS_OWNED) => {
                let recordings = rows
                    .into_iter()
                    .map(recordings::recording_from_fields)
                    .collect::<Result<Vec<_>, _>>()?;
                validate_recordings(&recordings)
                    .map_err(|_| AdapterError("quick note recordings"))?;
                encode_recordings(&recordings).map_err(|_| AdapterError("quick note recordings"))
            }
            (NOTES_TABLE, RUNS_OWNED) => {
                let runs = rows
                    .into_iter()
                    .map(run_from_fields)
                    .collect::<Result<Vec<_>, _>>()?;
                let bytes = encode_runs(&runs);
                // A list that is not canonical would change on the way through.
                decode_runs(&bytes)?;
                Ok(bytes)
            }
            _ => Err(AdapterError("owned table")),
        }
    }

    fn decode_owned(
        &self,
        table: TableId,
        owned: &str,
        bytes: &[u8],
    ) -> Result<Vec<Vec<Field>>, AdapterError> {
        match (table, owned) {
            (NOTES_TABLE, IMAGES_OWNED) => Ok(decode_images(bytes)?
                .into_iter()
                .map(image_fields)
                .collect()),
            (NOTES_TABLE, RECORDINGS_OWNED) => Ok(decode_recordings(bytes)?
                .into_iter()
                .map(recordings::recording_fields)
                .collect()),
            (NOTES_TABLE, RUNS_OWNED) => {
                Ok(decode_runs(bytes)?.into_iter().map(run_fields).collect())
            }
            _ => Err(AdapterError("owned table")),
        }
    }

    fn asset_groups(&self, table: TableId) -> &'static [GroupId] {
        if table == NOTES_TABLE {
            &[note_group::IMAGES, note_group::RECORDINGS]
        } else {
            &[]
        }
    }

    fn asset_refs(
        &self,
        table: TableId,
        group: GroupId,
        value: &Value,
    ) -> Result<Vec<AssetRef>, AdapterError> {
        if table != NOTES_TABLE {
            return Ok(Vec::new());
        }
        if group == note_group::RECORDINGS {
            return decode_recordings(recordings_blob(value)?)?
                .into_iter()
                .map(|recording| {
                    AssetRef::new(
                        &RECORDINGS_CLASS,
                        recording.sha256,
                        recording.content_type,
                        recording.byte_size,
                    )
                    .map_err(|_| AdapterError("quick note recording reference"))
                })
                .collect();
        }
        if group != note_group::IMAGES {
            return Ok(Vec::new());
        }
        decode_images(images_blob(value)?)?
            .into_iter()
            .map(|image| {
                AssetRef::new(
                    &IMAGES_CLASS,
                    image.sha256,
                    image.content_type,
                    image.byte_size,
                )
                .map_err(|_| AdapterError("quick note image reference"))
            })
            .collect()
    }

    fn owned_samples(&self, table: TableId, owned: &str) -> Vec<Vec<Vec<Field>>> {
        match (table, owned) {
            (NOTES_TABLE, IMAGES_OWNED) => image_samples(),
            (NOTES_TABLE, RECORDINGS_OWNED) => recordings::recording_samples(),
            (NOTES_TABLE, RUNS_OWNED) => run_samples(),
            _ => Vec::new(),
        }
    }

    fn derived(
        &self,
        table: TableId,
        group: GroupId,
        value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        if !is_body(table, group) {
            return Ok(Vec::new());
        }
        let runs = decode_runs(body_blob(value)?)?;
        Ok(vec![("body_plain_text", Field::Text(plain_text(&runs)))])
    }

    fn priority(&self, table: TableId, group: GroupId, value: &Value) -> u8 {
        if table != NOTES_TABLE || group != note_group::LIFECYCLE {
            return 0;
        }
        match value.fields() {
            [_, _, Field::Text(_)] => 2,
            [_, Field::Integer(1), _] => 1,
            _ => 0,
        }
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        if table != NOTES_TABLE {
            return Ok(());
        }
        if group == note_group::BODY {
            decode_runs(body_blob(value)?)?;
        } else if group == note_group::IMAGES {
            decode_images(images_blob(value)?)?;
        } else if group == note_group::RECORDINGS {
            decode_recordings(recordings_blob(value)?)?;
        } else if group == note_group::LIFECYCLE {
            if let [Field::Integer(1), archived, trashed_at] = value.fields() {
                if *archived != Field::Integer(0) || *trashed_at != Field::Null {
                    return Err(AdapterError("quick note lifecycle"));
                }
            }
        }
        Ok(())
    }

    fn presentation(&self, table: TableId, values: &[(GroupId, Value)]) -> Presentation {
        let mut presentation = Presentation::default();
        if table != NOTES_TABLE {
            return presentation;
        }
        for (group, value) in values {
            if *group == note_group::TITLE {
                if let [Field::Text(title)] = value.fields() {
                    presentation.title = title.clone();
                }
            } else if *group == note_group::BODY {
                if let Ok(runs) = body_blob(value).and_then(decode_runs) {
                    presentation.preview = plain_text(&runs).chars().take(PREVIEW_CHARS).collect();
                }
            }
        }
        presentation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(seed: u8, content_type: &str) -> NoteImage {
        NoteImage {
            sha256: digest_hex(&[seed; SHA256_BYTES]),
            content_type: content_type.to_owned(),
            byte_size: 1_024,
            width: 4_000,
            height: 3_000,
        }
    }

    fn owned(images: &[NoteImage]) -> Vec<Vec<Field>> {
        images
            .iter()
            .map(|image| {
                vec![
                    Field::Text(image.sha256.clone()),
                    Field::Text(image.content_type.clone()),
                    Field::Integer(i64::from(image.byte_size)),
                    Field::Integer(i64::from(image.width)),
                    Field::Integer(i64::from(image.height)),
                ]
            })
            .collect()
    }

    fn styled(content: &str, bold: bool, heading: u8) -> TextRun {
        TextRun {
            content: content.to_owned(),
            bold,
            italic: false,
            underline: false,
            heading,
        }
    }

    #[test]
    fn normalizing_gives_each_line_the_heading_of_its_first_character() {
        let runs = normalize_runs(&[
            styled("Ti", false, 1),
            styled("tle\nbo", false, 0),
            styled("dy", true, 2),
        ])
        .unwrap();
        assert_eq!(
            runs,
            vec![
                styled("Title\n", false, 1),
                styled("bo", false, 0),
                styled("dy", true, 0),
            ]
        );
        assert_eq!(
            normalize_runs(&[styled("x", false, MAX_HEADING + 1)]),
            Err(RunError::Heading)
        );
    }

    #[test]
    fn headings_round_trip_and_bodies_from_before_headings_decode_as_normal_text() {
        let runs = vec![styled("Big\n", false, 1), styled("small", true, 2)];
        assert_eq!(decode_runs(&encode_runs(&runs)).unwrap(), runs);
        let rows = runs.iter().cloned().map(run_fields).collect::<Vec<_>>();
        let bytes = QuickNotesAdapter
            .encode_owned(NOTES_TABLE, RUNS_OWNED, rows.clone())
            .unwrap();
        assert_eq!(
            QuickNotesAdapter
                .decode_owned(NOTES_TABLE, RUNS_OWNED, &bytes)
                .unwrap(),
            rows
        );

        // A body encoded before headings carried style bytes in the low three bits only.
        let mut older = Writer::with_capacity(16);
        older.u32(2);
        older.u8(BOLD);
        older.bytes_u32(b"a\n");
        older.u8(0);
        older.bytes_u32(b"b");
        assert_eq!(
            decode_runs(&older.into_bytes()).unwrap(),
            vec![styled("a\n", true, 0), styled("b", false, 0)]
        );
    }

    #[test]
    fn decoding_refuses_unknown_headings_and_a_heading_change_inside_a_line() {
        let encode = |pieces: &[(u8, &[u8])]| {
            let mut writer = Writer::with_capacity(32);
            writer.u32(pieces.len() as u32);
            for (style, text) in pieces {
                writer.u8(*style);
                writer.bytes_u32(text);
            }
            writer.into_bytes()
        };
        assert!(decode_runs(&encode(&[(3 << HEADING_SHIFT, b"x")])).is_err());
        assert!(decode_runs(&encode(&[(1 << HEADING_SHIFT, b"a"), (0, b"b")])).is_err());
        assert!(decode_runs(&encode(&[(1 << HEADING_SHIFT, b"a\n"), (0, b"b")])).is_ok());
    }

    #[test]
    fn image_lists_round_trip_through_owned_rows_in_order() {
        let images = vec![image(0xab, "image/gif"), image(0x01, "image/png")];
        let bytes = QuickNotesAdapter
            .encode_owned(NOTES_TABLE, IMAGES_OWNED, owned(&images))
            .unwrap();
        let value = Value::new(vec![Field::Blob(bytes.clone())]).unwrap();
        assert_eq!(
            QuickNotesAdapter.validate(NOTES_TABLE, note_group::IMAGES, &value),
            Ok(())
        );
        assert_eq!(
            QuickNotesAdapter
                .decode_owned(NOTES_TABLE, IMAGES_OWNED, &bytes)
                .unwrap(),
            owned(&images)
        );
        assert_eq!(decode_images(&bytes).unwrap(), images);
        assert_eq!(
            QuickNotesAdapter
                .derived(NOTES_TABLE, note_group::IMAGES, &value)
                .unwrap(),
            Vec::new()
        );
    }

    #[test]
    fn empty_image_list_is_canonical() {
        let bytes = QuickNotesAdapter
            .encode_owned(NOTES_TABLE, IMAGES_OWNED, Vec::new())
            .unwrap();
        assert_eq!(bytes, [0, 0, 0, 0]);
        let value = Value::new(vec![Field::Blob(bytes)]).unwrap();
        assert_eq!(
            QuickNotesAdapter.validate(NOTES_TABLE, note_group::IMAGES, &value),
            Ok(())
        );
    }

    #[test]
    fn encoding_refuses_references_it_cannot_carry_unchanged() {
        let mut uppercase = image(0xab, "image/png");
        uppercase.sha256 = uppercase.sha256.to_ascii_uppercase();
        assert_eq!(encode_images(&[uppercase]), Err(ImageError::Digest));
        assert_eq!(
            encode_images(&[image(1, "image/bmp")]),
            Err(ImageError::ContentType)
        );
        let mut rows = owned(&[image(1, "image/png")]);
        rows[0][2] = Field::Integer(-1);
        assert!(
            QuickNotesAdapter
                .encode_owned(NOTES_TABLE, IMAGES_OWNED, rows)
                .is_err()
        );
        let duplicate = owned(&[image(1, "image/png"), image(1, "image/png")]);
        assert!(
            QuickNotesAdapter
                .encode_owned(NOTES_TABLE, IMAGES_OWNED, duplicate)
                .is_err()
        );
        let adjacent = vec![
            run_fields(TextRun::from_style("a".to_owned(), BOLD)),
            run_fields(TextRun::from_style("b".to_owned(), BOLD)),
        ];
        assert!(
            QuickNotesAdapter
                .encode_owned(NOTES_TABLE, RUNS_OWNED, adjacent)
                .is_err()
        );
    }

    #[test]
    fn owned_samples_round_trip_byte_exactly() {
        for owned in [RUNS_OWNED, IMAGES_OWNED, RECORDINGS_OWNED] {
            let samples = QuickNotesAdapter.owned_samples(NOTES_TABLE, owned);
            assert!(samples.len() >= 2);
            for rows in samples {
                let bytes = QuickNotesAdapter
                    .encode_owned(NOTES_TABLE, owned, rows.clone())
                    .unwrap();
                let decoded = QuickNotesAdapter
                    .decode_owned(NOTES_TABLE, owned, &bytes)
                    .unwrap();
                assert_eq!(decoded, rows);
            }
        }
    }

    #[test]
    fn validation_refuses_duplicates_bounds_and_overlong_lists() {
        let duplicate = encode_images(&[image(1, "image/png"), image(1, "image/jpeg")]).unwrap();
        assert!(decode_images(&duplicate).is_err());

        let mut empty_file = image(1, "image/png");
        empty_file.byte_size = 0;
        assert_eq!(validate_image(&empty_file), Err(ImageError::Size));
        let mut huge = image(1, "image/png");
        huge.width = MAX_IMAGE_DIMENSION;
        huge.height = MAX_IMAGE_DIMENSION;
        assert_eq!(validate_image(&huge), Err(ImageError::Dimensions));
        assert!(decode_images(&encode_images(&[huge]).unwrap()).is_err());

        let many = (0..=MAX_IMAGES as u8)
            .map(|seed| image(seed, "image/webp"))
            .collect::<Vec<_>>();
        assert_eq!(validate_images(&many), Err(ImageError::TooManyImages));
        assert!(decode_images(&encode_images(&many).unwrap()).is_err());
    }

    #[test]
    fn decoding_refuses_unknown_types_and_trailing_bytes() {
        let mut bytes = encode_images(&[image(1, "image/png")]).unwrap();
        bytes[4 + SHA256_BYTES] = IMAGE_CONTENT_TYPES.len() as u8;
        assert!(decode_images(&bytes).is_err());
        let mut trailing = encode_images(&[image(1, "image/png")]).unwrap();
        trailing.push(0);
        assert!(decode_images(&trailing).is_err());
    }
}
