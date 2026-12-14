//! Track artwork discovery from image files near a track and from covers embedded in media files.

mod embedded;

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

pub use embedded::extract_embedded_artwork;

use crate::media::is_supported_media_path;

/// Largest cover image shown anywhere, whether it is embedded or an image file.
pub const MAX_ARTWORK_IMAGE_BYTES: usize = 24 * 1024 * 1024;
const IMAGE_EXTENSIONS: &[&str] = &["avif", "bmp", "gif", "jpeg", "jpg", "png", "webp"];
/// Folder names that hold the artwork of an album, most specific first, compared without case and
/// separators.
const ARTWORK_FOLDER_NAMES: &[&str] = &[
    "cover", "covers", "coverart", "artwork", "artworks", "albumart", "art", "jacket", "scans",
    "scan", "booklet", "booklets", "bk",
];
/// Names of folders that hold one audio format of an album next to its other formats.
const FORMAT_FOLDER_NAMES: &[&str] = &[
    "flac", "mp3", "wav", "wave", "aiff", "alac", "m4a", "aac", "ogg", "opus", "lossless", "lossy",
];
/// Most entries read from one folder while looking for sidecar artwork, far above any album or
/// scans folder, so a linked folder with millions of files cannot stall a refresh.
const MAX_ARTWORK_DIRECTORY_ENTRIES: usize = 10_000;
/// Most parent folders searched above a track, far deeper than any real library layout.
const MAX_ARTWORK_PARENT_DEPTH: usize = 128;
/// Leading bytes read from a sidecar candidate to confirm it is an image.
const ARTWORK_SIGNATURE_BYTES: u64 = 16;
/// Last rank for an image named exactly like the track or like a cover.
const LAST_EXACT_NAME_RANK: u8 = 4;
/// Shortest track name that can claim an image by being part of its name.
const MIN_CONTAINED_STEM_CHARS: usize = 3;

/// Validated cover image read from a media file or an image file.
pub struct ArtworkImage {
    /// Sniffed image media type.
    pub content_type: String,
    /// Raw image bytes within [`MAX_ARTWORK_IMAGE_BYTES`].
    pub bytes: Vec<u8>,
}

/// Folder listings shared by the cover lookups of one scan, so each folder is read once.
#[derive(Default)]
pub struct ArtworkFolderCache(HashMap<PathBuf, ArtworkFolder>);

impl ArtworkFolderCache {
    fn folder(&mut self, path: &Path) -> &ArtworkFolder {
        self.0
            .entry(path.to_path_buf())
            .or_insert_with(|| ArtworkFolder::read(path))
    }
}

/// What one folder offers to the tracks in and below it.
#[derive(Default)]
struct ArtworkFolder {
    images: Vec<PathBuf>,
    media: Vec<PathBuf>,
    /// Subfolders that hold artwork, most specific name first.
    artwork_folders: Vec<PathBuf>,
    /// Subfolders that hold the same album in one audio format.
    format_folders: Vec<PathBuf>,
}

impl ArtworkFolder {
    fn read(path: &Path) -> Self {
        let mut folder = Self::default();
        let Ok(entries) = fs::read_dir(path) else {
            return folder;
        };
        let mut artwork_folders = Vec::new();
        for entry in entries.take(MAX_ARTWORK_DIRECTORY_ENTRIES).flatten() {
            let path = entry.path();
            if is_supported_image_path(&path) && is_cover_image(&path) {
                folder.images.push(path);
            } else if is_supported_media_path(&path) && path.is_file() {
                folder.media.push(path);
            } else if let Some(order) = artwork_folder_order(&path).filter(|_| path.is_dir()) {
                artwork_folders.push((order, path));
            } else if is_format_folder(&path) && path.is_dir() {
                folder.format_folders.push(path);
            }
        }
        artwork_folders.sort();
        folder.artwork_folders = artwork_folders.into_iter().map(|(_, path)| path).collect();
        folder.media.sort();
        folder.format_folders.sort();
        folder
    }
}

/// How well an image fits a track. The lowest value wins.
///
/// Images named like a cover or like the track come before any other image. Within each group the
/// closest folder wins, then the better name, then the more specific artwork subfolder.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ArtworkScore {
    unnamed: bool,
    distance: usize,
    name_rank: u8,
    folder_order: usize,
    name: String,
}

fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

/// Finds the best cover for a track that embeds none: an image in its folder, in an artwork
/// subfolder, or in a parent folder up to `root`, or the same recording in another audio format.
///
/// The result is an image file or, for another format, a media file that embeds a cover. Both are
/// read with [`read_artwork_file`]. An image whose name says nothing about a cover is the last
/// resort, because it may belong to something else.
///
/// Symbolic links are followed, so libraries that link folders or covers from elsewhere keep
/// their artwork. Each resolved folder is searched once per track, folder reads and the parent
/// walk are capped, and a candidate counts only when its size is within
/// [`MAX_ARTWORK_IMAGE_BYTES`] and its leading bytes are a supported image signature.
pub fn find_track_artwork(
    track_path: &Path,
    root: &Path,
    cache: &mut ArtworkFolderCache,
) -> Option<PathBuf> {
    let track_folder = track_path.parent()?;
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let track_stem = normalized_stem(track_path);
    let mut best: Option<(ArtworkScore, PathBuf)> = None;
    let mut visited = HashSet::new();

    for (distance, folder) in track_folder
        .ancestors()
        .take(MAX_ARTWORK_PARENT_DEPTH)
        .enumerate()
    {
        let resolved = canonical(folder);
        let is_root = resolved == root;
        let mut searched = vec![folder.to_path_buf()];
        searched.extend(cache.folder(folder).artwork_folders.iter().cloned());
        for (folder_order, searched) in searched.iter().enumerate() {
            if visited.insert(canonical(searched)) {
                let contents = cache.folder(searched);
                consider_images(contents, &track_stem, distance, folder_order, &mut best);
            }
        }
        if is_root {
            break;
        }
    }

    if best.as_ref().is_none_or(|(score, _)| score.unnamed) {
        if let Some(copy) = find_cover_in_other_format(track_path, &root, cache) {
            return Some(copy);
        }
    }
    best.map(|(_, path)| path)
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn consider_images(
    folder: &ArtworkFolder,
    track_stem: &str,
    distance: usize,
    folder_order: usize,
    best: &mut Option<(ArtworkScore, PathBuf)>,
) {
    for path in &folder.images {
        let beside_track = distance == 0 && folder_order == 0;
        let (name_rank, unnamed) = artwork_name_rank(path, track_stem, beside_track);
        if name_rank > LAST_EXACT_NAME_RANK && belongs_to_other_media(path, folder) {
            continue;
        }
        let score = ArtworkScore {
            unnamed,
            distance,
            name_rank,
            folder_order,
            name: natural_sort_key(path),
        };
        if best.as_ref().is_none_or(|(current, _)| score < *current) {
            *best = Some((score, path.clone()));
        }
    }
}

/// Reports whether an image is named after a media file next to it, so it is the cover of that
/// file and not of the album.
fn belongs_to_other_media(image: &Path, folder: &ArtworkFolder) -> bool {
    let stem = normalized_stem(image);
    folder
        .media
        .iter()
        .any(|media| normalized_stem(media) == stem)
}

/// Finds a file with the name of the track that embeds a cover in a folder for another audio
/// format of the album, such as `FLAC` next to or below the folder of the track.
fn find_cover_in_other_format(
    track_path: &Path,
    root: &Path,
    cache: &mut ArtworkFolderCache,
) -> Option<PathBuf> {
    let track_folder = track_path.parent()?;
    let track_stem = normalized_stem(track_path);
    let mut folders = Vec::new();
    let mut album = track_folder;
    if is_format_folder(track_folder) && canonical(track_folder) != *root {
        album = track_folder.parent()?;
        folders.push(album.to_path_buf());
    }
    folders.extend(cache.folder(album).format_folders.iter().cloned());
    folders
        .iter()
        .filter(|folder| folder.as_path() != track_folder)
        .find_map(|folder| {
            cache
                .folder(folder)
                .media
                .iter()
                .filter(|media| normalized_stem(media) == track_stem)
                .find(|media| matches!(extract_embedded_artwork(media), Ok(Some(_))))
                .cloned()
        })
}

fn artwork_folder_order(path: &Path) -> Option<usize> {
    let name = normalized(path.file_name()?.to_str()?);
    ARTWORK_FOLDER_NAMES
        .iter()
        .position(|candidate| *candidate == name)
}

fn is_format_folder(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| FORMAT_FOLDER_NAMES.contains(&normalized(name).as_str()))
}

/// Reports whether a file is an image that can be shown, so a linked or renamed file that is not
/// an image never becomes artwork and an oversized scan never hides a usable one.
fn is_cover_image(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut header = Vec::new();
    file.metadata().is_ok_and(|metadata| {
        metadata.is_file() && metadata.len() <= MAX_ARTWORK_IMAGE_BYTES as u64
    }) && file
        .take(ARTWORK_SIGNATURE_BYTES)
        .read_to_end(&mut header)
        .is_ok()
        && sniff_image_content_type(&header).is_some()
}

/// Ranks the name of an image and reports whether the name is unrelated to the track and to
/// covers. `beside_track` is true for an image in the folder of the track itself.
fn artwork_name_rank(path: &Path, track_stem: &str, beside_track: bool) -> (u8, bool) {
    let stem = normalized_stem(path);
    // A track named only by its number matches numbered scan pages by accident.
    let distinctive = track_stem.chars().any(char::is_alphabetic);
    let contains = |words: &[&str]| words.iter().any(|word| stem.contains(word));
    let is_other_side = contains(&["back", "inlay", "tray", "spine"]);
    if !track_stem.is_empty() && stem == track_stem && (beside_track || distinctive) {
        return (0, false);
    }
    match stem.as_str() {
        "cover" => return (1, false),
        "folder" => return (2, false),
        "front" => return (3, false),
        "albumart" | "album" => return (4, false),
        _ => {}
    }
    if distinctive
        && track_stem.chars().count() >= MIN_CONTAINED_STEM_CHARS
        && stem.contains(track_stem)
    {
        (5, false)
    } else if contains(&["front"]) || (contains(&["cover", "folder"]) && !is_other_side) {
        (if is_other_side { 7 } else { 6 }, false)
    } else if contains(&["album", "thumb"]) && !is_other_side {
        (if contains(&["small", "thumb"]) { 9 } else { 8 }, false)
    } else {
        let is_packaging = is_other_side || contains(&["disc", "disk"]);
        (if is_packaging { 11 } else { 10 }, true)
    }
}

fn normalized_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .map(normalized)
        .unwrap_or_default()
}

fn normalized(name: &str) -> String {
    name.to_lowercase().replace([' ', '_', '-', '.'], "")
}

/// File name with every number padded, so page 2 sorts before page 10.
fn natural_sort_key(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let mut key = String::with_capacity(name.len());
    let mut digits = String::new();
    for character in name.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
            continue;
        }
        push_padded(&mut key, &mut digits);
        key.push(character);
    }
    push_padded(&mut key, &mut digits);
    key
}

fn push_padded(key: &mut String, digits: &mut String) {
    if !digits.is_empty() {
        key.push_str(&format!("{digits:0>10}"));
        digits.clear();
    }
}

/// Reads the cover that [`find_track_artwork`] chose, refusing other content and images over the
/// size limit. A media file yields the cover it embeds.
///
/// The read is bounded on one open handle, so a file that grows or is swapped after it was chosen
/// cannot force an unbounded read.
pub fn read_artwork_file(path: &Path) -> Result<ArtworkImage, String> {
    if is_supported_media_path(path) {
        return extract_embedded_artwork(path)?
            .ok_or_else(|| "the media file embeds no cover".to_string());
    }
    let file = File::open(path).map_err(|e| format!("failed to read artwork: {e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_ARTWORK_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed to read artwork: {e}"))?;
    if bytes.len() > MAX_ARTWORK_IMAGE_BYTES {
        return Err(format!(
            "artwork file exceeds the {} MB display limit",
            MAX_ARTWORK_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    let content_type = sniff_image_content_type(&bytes)
        .ok_or_else(|| "artwork file is not a supported image".to_string())?
        .to_string();
    Ok(ArtworkImage {
        content_type,
        bytes,
    })
}

/// Returns the media type of a supported image from its leading signature bytes.
pub fn sniff_image_content_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    if bytes.get(4..8) == Some(b"ftyp") && matches!(bytes.get(8..12), Some(b"avif" | b"avis")) {
        return Some("image/avif");
    }
    None
}

#[cfg(test)]
mod tests;
