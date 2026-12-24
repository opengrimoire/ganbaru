//! Cover art embedded in ID3v2, FLAC, MP4, WAV, AIFF, Ogg, and APE metadata.
//!
//! Files in real libraries often break their own format: an ID3 tag in front of a FLAC stream,
//! plain sizes where the format asks for synchsafe ones, or a declared image type that does not
//! match the image. Each parser skips what it cannot read and keeps looking, and only the leading
//! bytes of a picture decide whether it is an image.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::{ArtworkImage, MAX_ARTWORK_IMAGE_BYTES, sniff_image_content_type};

const MAX_TAG_BYTES: usize = 64 * 1024 * 1024;
/// Most ID3 tags read one after another at the start of a file.
const MAX_LEADING_ID3_TAGS: usize = 8;
/// Most chunks walked in a WAV or AIFF file, far above what any writer produces.
const MAX_IFF_CHUNKS: usize = 4_096;
/// Most comments or items read from one Vorbis or APE tag.
const MAX_TAG_ITEMS: u32 = 100_000;
/// Bytes after a picture description that may precede the image when its terminator is wrong.
const MISPLACED_IMAGE_SCAN_BYTES: usize = 512;
const FRONT_COVER: u32 = 3;

/// Extracts the preferred embedded cover from a media file, if any.
pub fn extract_embedded_artwork(path: &Path) -> Result<Option<ArtworkImage>, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open media file for artwork: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("failed to inspect media file for artwork: {e}"))?
        .len();
    let mut picture = PictureChoice::default();
    let start = read_leading_id3_tags(&mut file, file_len, &mut picture)?;
    if picture.has_front_cover() {
        return Ok(picture.into_image());
    }

    let header = read_up_to(&mut file, start, 12)?;
    if header.starts_with(b"fLaC") {
        read_flac(&mut file, start + 4, file_len, &mut picture)?;
    } else if header.get(4..8) == Some(b"ftyp") {
        read_mp4_atoms(&mut file, start, file_len, 0, &mut picture)?;
    } else if matches!(header.get(..4), Some(b"RIFF" | b"RF64"))
        && header.get(8..12) == Some(b"WAVE")
    {
        read_iff_chunks(
            &mut file,
            start + 12,
            file_len,
            u32::from_le_bytes,
            &mut picture,
        )?;
    } else if header.starts_with(b"FORM") && matches!(header.get(8..12), Some(b"AIFF" | b"AIFC")) {
        read_iff_chunks(
            &mut file,
            start + 12,
            file_len,
            u32::from_be_bytes,
            &mut picture,
        )?;
    } else if header.starts_with(b"OggS") {
        read_ogg(&mut file, start, &mut picture)?;
    }
    if picture.is_empty() {
        read_ape(&mut file, file_len, &mut picture)?;
    }
    Ok(picture.into_image())
}

/// Keeps the picture that fits a cover best among those of one file. The first one wins a tie.
#[derive(Default)]
struct PictureChoice(Option<(u8, ArtworkImage)>);

impl PictureChoice {
    fn offer(&mut self, picture_type: u32, image: Option<ArtworkImage>) {
        let Some(image) = image else {
            return;
        };
        let rank = picture_type_rank(picture_type);
        if self.0.as_ref().is_none_or(|(best, _)| rank < *best) {
            self.0 = Some((rank, image));
        }
    }

    fn has_front_cover(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(rank, _)| *rank == picture_type_rank(FRONT_COVER))
    }

    fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn into_image(self) -> Option<ArtworkImage> {
        self.0.map(|(_, image)| image)
    }
}

/// Orders ID3 picture types: the front cover, then unspecified pictures, then other artwork, with
/// the back cover and the small file icons last.
fn picture_type_rank(picture_type: u32) -> u8 {
    match picture_type {
        FRONT_COVER => 0,
        0 => 1,
        4 => 3,
        1 | 2 => 4,
        _ => 2,
    }
}

/// Reads the ID3 tags at the start of a file and returns the offset after the last one.
fn read_leading_id3_tags(
    file: &mut File,
    file_len: u64,
    picture: &mut PictureChoice,
) -> Result<u64, String> {
    let mut offset = 0;
    for _ in 0..MAX_LEADING_ID3_TAGS {
        let Some(end) = read_id3_tag(file, offset, file_len, picture)? else {
            break;
        };
        offset = end;
    }
    Ok(offset)
}

/// Reads one ID3v2 tag at `offset` and returns where it ends, or `None` when no tag is there.
fn read_id3_tag(
    file: &mut File,
    offset: u64,
    file_len: u64,
    picture: &mut PictureChoice,
) -> Result<Option<u64>, String> {
    let header = read_up_to(file, offset, 10)?;
    if header.len() < 10 || &header[..3] != b"ID3" {
        return Ok(None);
    }
    let version = header[3];
    let flags = header[5];
    let Some(tag_size) = synchsafe_u32(&header[6..10]) else {
        return Ok(None);
    };
    let footer = if version == 4 && flags & 0x10 != 0 {
        10
    } else {
        0
    };
    let end = offset
        .saturating_add(10 + footer + u64::from(tag_size))
        .min(file_len);
    if tag_size as usize > MAX_TAG_BYTES {
        return Ok(Some(end));
    }
    let mut tag = read_up_to(file, offset + 10, tag_size as usize)?;
    // Version 2.4 applies unsynchronization to each frame, and its frame sizes count the inserted
    // bytes. Older versions apply it to the whole tag, so it has to be undone before parsing.
    if flags & 0x80 != 0 && version < 4 {
        tag = remove_id3_unsynchronization(&tag);
    }
    let frames = &tag[id3_frame_start(version, flags, &tag)..];
    if version == 2 {
        read_id3v22_frames(frames, picture);
    } else {
        read_id3_frames(version, flags & 0x80 != 0, frames, picture);
    }
    Ok(Some(end))
}

fn remove_id3_unsynchronization(bytes: &[u8]) -> Vec<u8> {
    let mut clean = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        clean.push(bytes[index]);
        index += if bytes[index] == 0xff && bytes.get(index + 1) == Some(&0) {
            2
        } else {
            1
        };
    }
    clean
}

fn id3_frame_start(version: u8, flags: u8, tag: &[u8]) -> usize {
    if version < 3 || flags & 0x40 == 0 || tag.len() < 4 {
        return 0;
    }
    if version == 4 {
        let Some(size) = synchsafe_u32(&tag[..4]) else {
            return 0;
        };
        (size as usize).min(tag.len())
    } else {
        let size = u32::from_be_bytes([tag[0], tag[1], tag[2], tag[3]]) as usize;
        size.saturating_add(4).min(tag.len())
    }
}

fn read_id3_frames(
    version: u8,
    tag_unsynchronized: bool,
    frames: &[u8],
    picture: &mut PictureChoice,
) {
    let mut offset = 0;
    while let Some(header) = frames.get(offset..offset + 10) {
        if !is_id3_frame_id(&header[..4]) {
            break;
        }
        let size = if version == 4 {
            id3v24_frame_size(frames, offset)
        } else {
            u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize
        };
        offset += 10;
        let Some(content) = offset
            .checked_add(size)
            .and_then(|end| frames.get(offset..end))
        else {
            break;
        };
        if &header[..4] == b"APIC" {
            if let Some(content) =
                id3_frame_payload(version, tag_unsynchronized, header[9], content)
            {
                read_apic_frame(&content, picture);
            }
        }
        offset += size;
    }
}

fn is_id3_frame_id(id: &[u8]) -> bool {
    id.iter()
        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// Reads the size of a version 2.4 frame, which some writers store as a plain number instead of
/// the synchsafe one the format asks for. The reading that lands on another frame, on padding, or
/// at the end of the tag is the right one.
fn id3v24_frame_size(frames: &[u8], offset: usize) -> usize {
    let bytes = &frames[offset + 4..offset + 8];
    let plain = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let Some(synchsafe) = synchsafe_u32(bytes).map(|size| size as usize) else {
        return plain;
    };
    let lands_on_boundary = |size: usize| {
        let Some(next) = offset.checked_add(10).and_then(|at| at.checked_add(size)) else {
            return false;
        };
        match frames.get(next..) {
            Some(rest) if rest.len() >= 4 => rest[0] == 0 || is_id3_frame_id(&rest[..4]),
            Some(rest) => rest.iter().all(|byte| *byte == 0),
            None => false,
        }
    };
    if plain != synchsafe && !lands_on_boundary(synchsafe) && lands_on_boundary(plain) {
        plain
    } else {
        synchsafe
    }
}

/// Returns the frame content without the extra fields its format flags announce, or `None` for a
/// compressed or encrypted frame.
fn id3_frame_payload(
    version: u8,
    tag_unsynchronized: bool,
    flags: u8,
    content: &[u8],
) -> Option<Vec<u8>> {
    let (opaque, grouped, unsynchronized, has_length) = if version == 4 {
        (
            flags & 0x0c != 0,
            flags & 0x40 != 0,
            tag_unsynchronized || flags & 0x02 != 0,
            flags & 0x01 != 0,
        )
    } else {
        (flags & 0xc0 != 0, flags & 0x20 != 0, false, false)
    };
    if opaque {
        return None;
    }
    let extra = usize::from(grouped) + if has_length { 4 } else { 0 };
    let content = content.get(extra..)?;
    Some(if unsynchronized {
        remove_id3_unsynchronization(content)
    } else {
        content.to_vec()
    })
}

fn read_id3v22_frames(frames: &[u8], picture: &mut PictureChoice) {
    let mut offset = 0;
    while let Some(header) = frames.get(offset..offset + 6) {
        if !is_id3_frame_id(&header[..3]) {
            break;
        }
        let size = be_u24(&header[3..6]);
        offset += 6;
        let Some(content) = frames.get(offset..offset + size) else {
            break;
        };
        // A picture frame holds the encoding, a three letter format, and the picture type.
        if &header[..3] == b"PIC" && content.len() > 5 {
            picture.offer(
                u32::from(content[4]),
                described_image(content[0], &content[5..]),
            );
        }
        offset += size;
    }
}

fn read_apic_frame(frame: &[u8], picture: &mut PictureChoice) {
    let Some((&encoding, rest)) = frame.split_first() else {
        return;
    };
    let Some(mime_end) = rest.iter().position(|byte| *byte == 0) else {
        return;
    };
    let Some((&picture_type, described)) = rest[mime_end + 1..].split_first() else {
        return;
    };
    picture.offer(
        u32::from(picture_type),
        described_image(encoding, described),
    );
}

/// Reads the image after an ID3 picture description.
///
/// Some writers end a UTF-16 description like a single byte one, or the other way round, so an
/// image that does not start where the declared encoding puts it is looked for right after.
fn described_image(encoding: u8, described: &[u8]) -> Option<ArtworkImage> {
    if let Some(start) = description_length(encoding, described) {
        if let Some(image) = image_from(&described[start..]) {
            return Some(image);
        }
    }
    (0..described.len().min(MISPLACED_IMAGE_SCAN_BYTES))
        .find(|start| {
            matches!(
                sniff_image_content_type(&described[*start..]),
                Some("image/jpeg" | "image/png" | "image/webp" | "image/gif")
            )
        })
        .and_then(|start| image_from(&described[start..]))
}

/// Length of a text description with its terminator, which is two bytes wide in UTF-16.
fn description_length(encoding: u8, value: &[u8]) -> Option<usize> {
    if encoding == 1 || encoding == 2 {
        return value
            .as_chunks::<2>()
            .0
            .iter()
            .position(|unit| *unit == [0, 0])
            .map(|index| index * 2 + 2);
    }
    value
        .iter()
        .position(|byte| *byte == 0)
        .map(|index| index + 1)
}

fn image_from(bytes: &[u8]) -> Option<ArtworkImage> {
    if bytes.len() > MAX_ARTWORK_IMAGE_BYTES {
        return None;
    }
    Some(ArtworkImage {
        content_type: sniff_image_content_type(bytes)?.to_string(),
        bytes: bytes.to_vec(),
    })
}

/// Reads the metadata blocks of a FLAC stream whose signature ends at `offset`.
fn read_flac(
    file: &mut File,
    mut offset: u64,
    file_len: u64,
    picture: &mut PictureChoice,
) -> Result<(), String> {
    while offset < file_len {
        let header = read_up_to(file, offset, 4)?;
        if header.len() < 4 {
            break;
        }
        let size = be_u24(&header[1..4]);
        offset += 4;
        match header[0] & 0x7f {
            6 => read_flac_picture(&read_up_to(file, offset, size)?, picture),
            4 => read_vorbis_comments(&read_up_to(file, offset, size)?, picture),
            _ => {}
        }
        if picture.has_front_cover() || header[0] & 0x80 != 0 {
            break;
        }
        offset += size as u64;
    }
    Ok(())
}

/// Reads a FLAC picture block, which Ogg comments also carry.
fn read_flac_picture(block: &[u8], picture: &mut PictureChoice) {
    let Some((picture_type, image)) = parse_flac_picture(block) else {
        return;
    };
    picture.offer(picture_type, image_from(image));
}

fn parse_flac_picture(block: &[u8]) -> Option<(u32, &[u8])> {
    let mut offset = 0;
    let picture_type = take_be_u32(block, &mut offset)?;
    for _ in 0..2 {
        let text_len = take_be_u32(block, &mut offset)? as usize;
        take_bytes(block, &mut offset, text_len)?;
    }
    take_bytes(block, &mut offset, 16)?;
    let image_len = take_be_u32(block, &mut offset)? as usize;
    Some((picture_type, take_bytes(block, &mut offset, image_len)?))
}

/// Reads the pictures in a Vorbis comment block.
fn read_vorbis_comments(block: &[u8], picture: &mut PictureChoice) {
    let mut offset = 0;
    let Some(vendor_len) = take_le_u32(block, &mut offset) else {
        return;
    };
    if take_bytes(block, &mut offset, vendor_len as usize).is_none() {
        return;
    }
    let count = take_le_u32(block, &mut offset).unwrap_or(0);
    for _ in 0..count.min(MAX_TAG_ITEMS) {
        let Some(comment) = take_le_u32(block, &mut offset)
            .and_then(|len| take_bytes(block, &mut offset, len as usize))
        else {
            return;
        };
        let Some(separator) = comment.iter().position(|byte| *byte == b'=') else {
            continue;
        };
        let (key, value) = (&comment[..separator], &comment[separator + 1..]);
        if key.eq_ignore_ascii_case(b"METADATA_BLOCK_PICTURE") {
            if let Ok(block) = BASE64.decode(value.trim_ascii()) {
                read_flac_picture(&block, picture);
            }
        } else if key.eq_ignore_ascii_case(b"COVERART") {
            if let Ok(image) = BASE64.decode(value.trim_ascii()) {
                picture.offer(0, image_from(&image));
            }
        }
    }
}

/// Reads the comment header of the first Ogg stream, which is its second packet.
fn read_ogg(file: &mut File, start: u64, picture: &mut PictureChoice) -> Result<(), String> {
    let mut offset = start;
    let mut serial = None;
    let mut finished_packets = 0;
    let mut comments = Vec::new();
    while comments.len() <= MAX_TAG_BYTES {
        let header = read_up_to(file, offset, 27)?;
        if header.len() < 27 || !header.starts_with(b"OggS") {
            return Ok(());
        }
        let lacing = read_up_to(file, offset + 27, usize::from(header[26]))?;
        let body_len: usize = lacing.iter().map(|len| usize::from(*len)).sum();
        let body_start = offset + 27 + lacing.len() as u64;
        offset = body_start + body_len as u64;
        if *serial.get_or_insert([header[14], header[15], header[16], header[17]]) != header[14..18]
        {
            continue;
        }
        let body = read_up_to(file, body_start, body_len)?;
        let mut position = 0;
        for len in lacing.into_iter().map(usize::from) {
            let Some(segment) = body.get(position..position + len) else {
                return Ok(());
            };
            position += len;
            if finished_packets == 1 {
                comments.extend_from_slice(segment);
            }
            if len < 255 {
                finished_packets += 1;
            }
            if finished_packets == 2 {
                for marker in [b"\x03vorbis".as_slice(), b"OpusTags".as_slice()] {
                    if let Some(block) = comments.strip_prefix(marker) {
                        read_vorbis_comments(block, picture);
                    }
                }
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Reads the ID3 chunks of a WAV or AIFF file.
fn read_iff_chunks(
    file: &mut File,
    mut offset: u64,
    file_len: u64,
    decode_size: fn([u8; 4]) -> u32,
    picture: &mut PictureChoice,
) -> Result<(), String> {
    for _ in 0..MAX_IFF_CHUNKS {
        let header = read_up_to(file, offset, 8)?;
        if header.len() < 8 {
            break;
        }
        let size = u64::from(decode_size([header[4], header[5], header[6], header[7]]));
        offset += 8;
        if header[..4].eq_ignore_ascii_case(b"ID3 ") {
            read_id3_tag(file, offset, file_len, picture)?;
        }
        if picture.has_front_cover() {
            break;
        }
        offset = offset.saturating_add(size).saturating_add(size % 2);
    }
    Ok(())
}

/// Reads the front cover of an APE tag at the end of a file, before an ID3v1 tag when present.
fn read_ape(file: &mut File, file_len: u64, picture: &mut PictureChoice) -> Result<(), String> {
    const FOOTER_BYTES: u64 = 32;
    const ID3V1_BYTES: u64 = 128;
    for trailer in [0, ID3V1_BYTES] {
        let Some(footer_start) = file_len.checked_sub(FOOTER_BYTES + trailer) else {
            return Ok(());
        };
        let footer = read_up_to(file, footer_start, FOOTER_BYTES as usize)?;
        if footer.len() < FOOTER_BYTES as usize || !footer.starts_with(b"APETAGEX") {
            continue;
        }
        let mut cursor = 12;
        // The size counts the items and this footer, but not the optional header.
        let size = take_le_u32(&footer, &mut cursor).unwrap_or(0) as usize;
        let count = take_le_u32(&footer, &mut cursor).unwrap_or(0);
        let Some(items_len) = size.checked_sub(FOOTER_BYTES as usize) else {
            return Ok(());
        };
        let Some(items_start) = footer_start.checked_sub(items_len as u64) else {
            return Ok(());
        };
        if items_len <= MAX_TAG_BYTES {
            read_ape_items(&read_up_to(file, items_start, items_len)?, count, picture);
        }
        return Ok(());
    }
    Ok(())
}

fn read_ape_items(items: &[u8], count: u32, picture: &mut PictureChoice) {
    let mut offset = 0;
    for _ in 0..count.min(MAX_TAG_ITEMS) {
        let Some(value_len) = take_le_u32(items, &mut offset) else {
            return;
        };
        if take_bytes(items, &mut offset, 4).is_none() {
            return;
        }
        let Some(key_len) = items[offset..].iter().position(|byte| *byte == 0) else {
            return;
        };
        let key = &items[offset..offset + key_len];
        let front_cover = key.eq_ignore_ascii_case(b"Cover Art (Front)");
        offset += key_len + 1;
        let Some(value) = take_bytes(items, &mut offset, value_len as usize) else {
            return;
        };
        if front_cover {
            // The value is the original file name, a zero byte, and the image.
            picture.offer(FRONT_COVER, described_image(0, value));
        }
    }
}

fn read_mp4_atoms(
    file: &mut File,
    start: u64,
    end: u64,
    depth: u8,
    picture: &mut PictureChoice,
) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    let mut offset = start;
    while offset.saturating_add(8) <= end && picture.is_empty() {
        let header = read_up_to(file, offset, 16)?;
        if header.len() < 8 {
            break;
        }
        let (atom_size, header_size) =
            match u32::from_be_bytes([header[0], header[1], header[2], header[3]]) {
                0 => (end - offset, 8),
                1 => {
                    let Ok(size) = <[u8; 8]>::try_from(&header[8..]) else {
                        break;
                    };
                    (u64::from_be_bytes(size), 16)
                }
                size => (u64::from(size), 8),
            };
        let atom_end = offset.saturating_add(atom_size);
        if atom_size < header_size || atom_end > end {
            break;
        }
        let content_start = offset + header_size;
        match &header[4..8] {
            b"moov" | b"udta" | b"ilst" => {
                read_mp4_atoms(file, content_start, atom_end, depth + 1, picture)?;
            }
            b"meta" => {
                // QuickTime writes this atom without the version field that MP4 puts first.
                let has_version = read_up_to(file, content_start + 4, 4)? != b"hdlr";
                let items_start = content_start + if has_version { 4 } else { 0 };
                read_mp4_atoms(file, items_start, atom_end, depth + 1, picture)?;
            }
            b"covr" => read_mp4_cover(file, content_start, atom_end, picture)?,
            _ => {}
        }
        offset = atom_end;
    }
    Ok(())
}

/// Reads the first usable image of an MP4 cover atom, which can hold several.
fn read_mp4_cover(
    file: &mut File,
    start: u64,
    end: u64,
    picture: &mut PictureChoice,
) -> Result<(), String> {
    let mut offset = start;
    while offset.saturating_add(16) <= end && picture.is_empty() {
        let header = read_up_to(file, offset, 8)?;
        if header.len() < 8 {
            break;
        }
        let atom_size = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        if atom_size < 8 || offset.saturating_add(atom_size) > end {
            break;
        }
        if &header[4..8] == b"data" && atom_size > 16 {
            let image_len = atom_size - 16;
            if image_len <= MAX_ARTWORK_IMAGE_BYTES as u64 {
                let image = read_up_to(file, offset + 16, image_len as usize)?;
                picture.offer(FRONT_COVER, image_from(&image));
            }
        }
        offset += atom_size;
    }
    Ok(())
}

/// Reads up to `len` bytes at `offset`. A truncated file returns the bytes it still has.
fn read_up_to(file: &mut File, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("failed to seek artwork metadata: {e}"))?;
    file.take(len as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed to read artwork metadata: {e}"))?;
    Ok(bytes)
}

fn take_bytes<'a>(bytes: &'a [u8], offset: &mut usize, len: usize) -> Option<&'a [u8]> {
    let end = offset.checked_add(len)?;
    let value = bytes.get(*offset..end)?;
    *offset = end;
    Some(value)
}

fn take_u32_bytes(bytes: &[u8], offset: &mut usize) -> Option<[u8; 4]> {
    take_bytes(bytes, offset, 4)?.try_into().ok()
}

fn take_be_u32(bytes: &[u8], offset: &mut usize) -> Option<u32> {
    take_u32_bytes(bytes, offset).map(u32::from_be_bytes)
}

fn take_le_u32(bytes: &[u8], offset: &mut usize) -> Option<u32> {
    take_u32_bytes(bytes, offset).map(u32::from_le_bytes)
}

fn be_u24(bytes: &[u8]) -> usize {
    (usize::from(bytes[0]) << 16) | (usize::from(bytes[1]) << 8) | usize::from(bytes[2])
}

fn synchsafe_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 4 || bytes.iter().any(|byte| byte & 0x80 != 0) {
        return None;
    }
    Some(
        bytes
            .iter()
            .fold(0, |size, byte| (size << 7) | u32::from(*byte)),
    )
}

#[cfg(test)]
mod tests;
