use rodio::{Decoder, Source};
use sha2::{Digest, Sha256};
use std::fs::{self, File, ReadDir};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::artwork::{ArtworkFolderCache, extract_embedded_artwork, find_track_artwork};
use crate::validation::bounded_item_description;

use super::super::MusicMediaKind;
use super::metadata::{LocalTags, read_container_duration_ms, read_tags};

pub(super) const DISCOVERY_BATCH_SIZE: usize = 128;
pub(super) const RECONCILE_BATCH_SIZE: i64 = 256;
const FINGERPRINT_SAMPLE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum DiscoveredEntryKind {
    Directory,
    Media,
    Skipped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct DiscoveredEntry {
    pub relative_path: String,
    pub kind: DiscoveredEntryKind,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LocalMediaEvidence {
    pub relative_path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<i64>,
    pub duration_ms: Option<i64>,
    pub media_kind: MusicMediaKind,
    pub original_artwork_identity: Option<String>,
    pub file_size_bytes: i64,
    pub modified_at_ms: Option<i64>,
    pub lightweight_fingerprint: String,
    pub metadata_issue: Option<String>,
}

pub(super) fn open_directory(root: &Path, relative_path: &str) -> Result<ReadDir, String> {
    let directory = join_relative(root, relative_path)?;
    fs::read_dir(&directory)
        .map_err(|error| format!("cannot read '{}': {error}", display_relative(relative_path)))
}

pub(super) fn next_discovery_batch(
    root: &Path,
    reader: &mut ReadDir,
) -> Result<Vec<DiscoveredEntry>, String> {
    let mut entries = Vec::with_capacity(DISCOVERY_BATCH_SIZE);
    while entries.len() < DISCOVERY_BATCH_SIZE {
        let Some(entry) = reader.next() else {
            break;
        };
        let entry = entry.map_err(|error| format!("cannot read a folder entry: {error}"))?;
        let path = entry.path();
        let relative_path = normalized_relative_path(root, &path)?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect '{relative_path}': {error}"))?;
        let kind = if file_type.is_symlink() {
            DiscoveredEntryKind::Skipped
        } else if file_type.is_dir() {
            DiscoveredEntryKind::Directory
        } else if file_type.is_file() && crate::media::is_supported_media_path(&path) {
            DiscoveredEntryKind::Media
        } else {
            DiscoveredEntryKind::Skipped
        };
        entries.push(DiscoveredEntry {
            relative_path,
            kind,
        });
    }
    entries.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(entries)
}

/// Size and modification time of one discovered media file, read without opening it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct MediaStat {
    pub file_size_bytes: i64,
    pub modified_at_ms: Option<i64>,
}

/// Reads the size and modification time of a media file. Returns `None` when the file cannot
/// be read, so inspection reports the failure.
pub(super) fn stat_media(root: &Path, relative_path: &str) -> Option<MediaStat> {
    let metadata = fs::metadata(join_relative(root, relative_path).ok()?).ok()?;
    if !metadata.is_file() {
        return None;
    }
    Some(MediaStat {
        file_size_bytes: i64::try_from(metadata.len()).ok()?,
        modified_at_ms: modified_at_ms(&metadata),
    })
}

fn modified_at_ms(metadata: &fs::Metadata) -> Option<i64> {
    metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .and_then(|value| i64::try_from(value.as_millis()).ok())
}

pub(crate) fn inspect_media(
    root: &Path,
    relative_path: &str,
    artwork_cache: &mut ArtworkFolderCache,
) -> Result<LocalMediaEvidence, String> {
    let path = join_relative(root, relative_path)?;
    let metadata = fs::metadata(&path)
        .map_err(|error| format!("cannot inspect '{relative_path}': {error}"))?;
    if !metadata.is_file() {
        return Err(format!("'{relative_path}' is no longer a file"));
    }
    let file_size_bytes = i64::try_from(metadata.len())
        .map_err(|_| format!("'{relative_path}' is too large to catalog"))?;
    let modified_at_ms = modified_at_ms(&metadata);
    let extension = lowercase_extension(&path);
    let media_kind = media_kind(&extension);
    let mut metadata_issues = Vec::new();
    let duration_ms = match duration_ms(&path, media_kind, &extension) {
        Ok(duration) => duration,
        Err(error) => {
            metadata_issues.push(error);
            None
        }
    };
    let tags = match read_tags(&path, &extension) {
        Ok(tags) => tags,
        Err(error) => {
            metadata_issues.push(error);
            LocalTags::default()
        }
    };
    let (original_artwork_identity, artwork_issue) = artwork_identity(root, &path, artwork_cache)?;
    metadata_issues.extend(artwork_issue);
    Ok(LocalMediaEvidence {
        relative_path: relative_path.to_string(),
        title: tags.title.unwrap_or_else(|| fallback_title(&path)),
        artist: tags.artist.unwrap_or_default(),
        album: tags.album.unwrap_or_default(),
        track_number: tags.track_number,
        duration_ms,
        media_kind,
        original_artwork_identity,
        file_size_bytes,
        modified_at_ms,
        lightweight_fingerprint: lightweight_fingerprint(&path, metadata.len())?,
        metadata_issue: (!metadata_issues.is_empty()).then(|| metadata_issues.join(" ")),
    })
}

/// Reads the length that the container of a cataloged media file names, without decoding it.
pub(super) fn resolve_duration_ms(root: &Path, relative_path: &str) -> Result<Option<i64>, String> {
    let path = join_relative(root, relative_path)?;
    read_container_duration_ms(&path, &lowercase_extension(&path))
}

fn lowercase_extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Finds the cover of a media file that is already cataloged.
pub(super) fn resolve_artwork_identity(
    root: &Path,
    relative_path: &str,
    artwork_cache: &mut ArtworkFolderCache,
) -> Result<Option<String>, String> {
    let path = join_relative(root, relative_path)?;
    artwork_identity(root, &path, artwork_cache).map(|(identity, _)| identity)
}

/// Returns the identity of the embedded cover of a media file or else of the one found near it,
/// with the problem that kept an embedded cover from being read.
fn artwork_identity(
    root: &Path,
    path: &Path,
    artwork_cache: &mut ArtworkFolderCache,
) -> Result<(Option<String>, Option<String>), String> {
    let issue = match extract_embedded_artwork(path) {
        Ok(Some(artwork)) => {
            let mut hasher = Sha256::new();
            hasher.update(artwork.content_type.as_bytes());
            hasher.update(&artwork.bytes);
            let identity = format!("embedded:sha256:{:x}", hasher.finalize());
            return Ok((Some(identity), None));
        }
        Ok(None) => None,
        Err(error) => Some(error),
    };
    let identity = find_track_artwork(path, root, artwork_cache)
        .map(|artwork_path| normalized_relative_path(root, &artwork_path))
        .transpose()?
        .map(|relative| format!("sidecar:{relative}"));
    Ok((identity, issue))
}

pub(crate) fn strong_fingerprint(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("cannot open media: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 256 * 1024];
    loop {
        let bytes_read = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot hash media: {error}"))?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }
    Ok(format!("sha256:{:x}", hasher.finalize()))
}

pub(super) fn join_relative(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    if relative_path.is_empty() {
        return Ok(root.to_path_buf());
    }
    let path = Path::new(relative_path);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err("refresh path escapes its logical root".to_string());
    }
    Ok(root.join(path))
}

fn normalized_relative_path(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "discovered path escaped its logical root".to_string())?;
    let components = relative
        .components()
        .map(|component| {
            component
                .as_os_str()
                .to_str()
                .ok_or_else(|| "a media path is not valid UTF-8".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(components.join("/"))
}

fn lightweight_fingerprint(path: &Path, file_size: u64) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("cannot open media: {error}"))?;
    let mut hasher = Sha256::new();
    hasher.update(file_size.to_le_bytes());
    let sample_size = usize::try_from(file_size.min(FINGERPRINT_SAMPLE_BYTES as u64))
        .map_err(|_| "media sample size is unsupported".to_string())?;
    let mut sample = vec![0_u8; sample_size];
    if sample_size > 0 {
        file.read_exact(&mut sample)
            .map_err(|error| format!("cannot read media fingerprint: {error}"))?;
        hasher.update(&sample);
    }
    if file_size > FINGERPRINT_SAMPLE_BYTES as u64 {
        file.seek(SeekFrom::End(-(FINGERPRINT_SAMPLE_BYTES as i64)))
            .map_err(|error| format!("cannot seek media fingerprint: {error}"))?;
        let mut tail = vec![0_u8; FINGERPRINT_SAMPLE_BYTES];
        file.read_exact(&mut tail)
            .map_err(|error| format!("cannot read media fingerprint tail: {error}"))?;
        hasher.update(&tail);
    }
    Ok(format!("sample-sha256:{:x}", hasher.finalize()))
}

fn duration_ms(path: &Path, kind: MusicMediaKind, extension: &str) -> Result<Option<i64>, String> {
    let is_video = kind == MusicMediaKind::Video;
    // The decoder knows only the sound of a video, and few of its containers.
    let container = if is_video {
        read_container_duration_ms(path, extension)
    } else {
        Ok(None)
    };
    if matches!(container, Ok(Some(_))) {
        return container;
    }
    let file = File::open(path).map_err(|error| format!("metadata open failed: {error}"))?;
    match Decoder::try_from(file) {
        Ok(decoder) => match decoder.total_duration() {
            Some(duration) => Ok(i64::try_from(duration.as_millis()).ok()),
            None => container,
        },
        Err(_) if is_video => container,
        Err(error) => Err(format!("audio metadata could not be decoded: {error}")),
    }
}

fn media_kind(extension: &str) -> MusicMediaKind {
    match extension {
        "avi" | "flv" | "m4v" | "mkv" | "mov" | "mp4" | "mpeg" | "mpg" | "ogv" | "webm" | "wmv" => {
            MusicMediaKind::Video
        }
        "aac" | "aif" | "aiff" | "alac" | "ape" | "flac" | "m4a" | "mp3" | "ogg" | "opus"
        | "wav" | "wma" => MusicMediaKind::Audio,
        _ => MusicMediaKind::Unknown,
    }
}

fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .map_or("Untitled media", bounded_item_description)
        .to_string()
}

fn display_relative(relative_path: &str) -> &str {
    if relative_path.is_empty() {
        "the selected root"
    } else {
        relative_path
    }
}
