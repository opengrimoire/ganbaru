use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;

const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xdb, 0x00, 0x43];
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// Extracts the cover of a file with `bytes` and returns its type and content.
fn cover(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "ganbaru-embedded-artwork-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, bytes).unwrap();
    let artwork = extract_embedded_artwork(&path);
    fs::remove_file(path).unwrap();
    artwork
        .unwrap()
        .map(|image| (image.content_type, image.bytes))
}

fn jpeg() -> Option<(String, Vec<u8>)> {
    Some(("image/jpeg".to_string(), JPEG.to_vec()))
}

fn png() -> Option<(String, Vec<u8>)> {
    Some(("image/png".to_string(), PNG.to_vec()))
}

fn synchsafe(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((size >> shift) & 0x7f) as u8)
}

fn plain(size: usize) -> [u8; 4] {
    u32::try_from(size).unwrap().to_be_bytes()
}

fn id3_tag(version: u8, flags: u8, frames: &[u8]) -> Vec<u8> {
    let mut tag = vec![b'I', b'D', b'3', version, 0, flags];
    tag.extend(synchsafe(frames.len()));
    tag.extend(frames);
    tag
}

fn id3_frame(id: &[u8; 4], size: [u8; 4], flags: u8, content: &[u8]) -> Vec<u8> {
    let mut frame = id.to_vec();
    frame.extend(size);
    frame.extend([0, flags]);
    frame.extend(content);
    frame
}

/// Content of an ID3 picture frame with an empty Latin-1 description.
fn apic(picture_type: u8, mime: &str, image: &[u8]) -> Vec<u8> {
    let mut content = vec![0];
    content.extend(mime.as_bytes());
    content.extend([0, picture_type, 0]);
    content.extend(image);
    content
}

fn id3v23_with(content: &[u8]) -> Vec<u8> {
    id3_tag(3, 0, &id3_frame(b"APIC", plain(content.len()), 0, content))
}

fn flac_picture(picture_type: u32, image: &[u8]) -> Vec<u8> {
    let mut block = picture_type.to_be_bytes().to_vec();
    block.extend(plain(10));
    block.extend(b"image/jpeg");
    block.extend([0; 20]);
    block.extend(plain(image.len()));
    block.extend(image);
    block
}

fn flac_stream(blocks: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut stream = b"fLaC".to_vec();
    for (index, (block_type, content)) in blocks.iter().enumerate() {
        let last = if index + 1 == blocks.len() { 0x80 } else { 0 };
        stream.push(block_type | last);
        stream.extend(&plain(content.len())[1..]);
        stream.extend(content);
    }
    stream
}

fn vorbis_comments(comments: &[String]) -> Vec<u8> {
    let mut block = 4_u32.to_le_bytes().to_vec();
    block.extend(b"test");
    block.extend(u32::try_from(comments.len()).unwrap().to_le_bytes());
    for comment in comments {
        block.extend(u32::try_from(comment.len()).unwrap().to_le_bytes());
        block.extend(comment.as_bytes());
    }
    block
}

/// One Ogg page of stream `serial` that carries `lacing` and `body`.
fn ogg_page(serial: u32, lacing: &[u8], body: &[u8]) -> Vec<u8> {
    let mut page = b"OggS\0\0".to_vec();
    page.extend([0; 8]);
    page.extend(serial.to_le_bytes());
    page.extend([0; 8]);
    page.push(u8::try_from(lacing.len()).unwrap());
    page.extend(lacing);
    page.extend(body);
    page
}

fn iff_chunk(name: &[u8; 4], size: [u8; 4], content: &[u8]) -> Vec<u8> {
    let mut chunk = name.to_vec();
    chunk.extend(size);
    chunk.extend(content);
    if content.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

fn mp4_atom(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut atom = plain(content.len() + 8).to_vec();
    atom.extend(name);
    atom.extend(content);
    atom
}

fn mp4_data(data_type: u32, image: &[u8]) -> Vec<u8> {
    let mut content = data_type.to_be_bytes().to_vec();
    content.extend([0; 4]);
    content.extend(image);
    mp4_atom(b"data", &content)
}

fn mp4_with_meta(meta: &[u8]) -> Vec<u8> {
    let mut file = mp4_atom(b"ftyp", b"M4A \0\0\0\0M4A ");
    file.extend(mp4_atom(
        b"moov",
        &mp4_atom(b"udta", &mp4_atom(b"meta", meta)),
    ));
    file
}

#[test]
fn id3_front_cover_wins_over_other_pictures() {
    let icon = apic(1, "image/png", PNG);
    let front = apic(3, "image/jpeg", JPEG);
    let mut frames = id3_frame(b"TIT2", plain(5), 0, b"\0Song");
    frames.extend(id3_frame(b"APIC", plain(icon.len()), 0, &icon));
    frames.extend(id3_frame(b"APIC", plain(front.len()), 0, &front));
    assert_eq!(cover(&id3_tag(3, 0, &frames)), jpeg());
}

#[test]
fn other_picture_wins_over_back_cover_and_icon() {
    let back = apic(4, "image/png", PNG);
    let other = apic(0, "image/jpeg", JPEG);
    let mut frames = id3_frame(b"APIC", plain(back.len()), 0, &back);
    frames.extend(id3_frame(b"APIC", plain(other.len()), 0, &other));
    assert_eq!(cover(&id3_tag(3, 0, &frames)), jpeg());
}

#[test]
fn back_cover_is_used_when_it_is_the_only_picture() {
    assert_eq!(cover(&id3v23_with(&apic(4, "image/png", PNG))), png());
}

#[test]
fn empty_id3_frame_does_not_hide_the_frames_after_it() {
    let front = apic(3, "image/jpeg", JPEG);
    let mut frames = id3_frame(b"TXXX", plain(0), 0, b"");
    frames.extend(id3_frame(b"APIC", plain(front.len()), 0, &front));
    assert_eq!(cover(&id3_tag(3, 0, &frames)), jpeg());
}

#[test]
fn picture_type_comes_from_the_image_not_from_the_declared_mime() {
    assert_eq!(cover(&id3v23_with(&apic(3, "image/jpeg", PNG))), png());
    assert_eq!(cover(&id3v23_with(&apic(3, "JPG", JPEG))), jpeg());
    assert_eq!(
        cover(&id3v23_with(&apic(3, "-->", b"http://example.com/a.jpg"))),
        None
    );
}

#[test]
fn utf16_description_ends_at_an_aligned_terminator() {
    // The character U+0100 in little endian puts two zero bytes across a unit boundary.
    let mut content = vec![1];
    content.extend(b"image/jpeg\0\x03");
    content.extend([0xff, 0xfe, 0x41, 0x00, 0x00, 0x01, 0x00, 0x00]);
    content.extend(JPEG);
    assert_eq!(cover(&id3v23_with(&content)), jpeg());
}

#[test]
fn image_is_found_after_a_description_with_the_wrong_terminator() {
    let mut content = vec![1];
    content.extend(b"image/jpeg\0\x03cover\0");
    content.extend(JPEG);
    assert_eq!(cover(&id3v23_with(&content)), jpeg());
}

#[test]
fn id3v24_accepts_plain_frame_sizes() {
    let mut image = JPEG.to_vec();
    image.resize(300, 0x11);
    let front = apic(3, "image/jpeg", &image);
    for size in [synchsafe(front.len()), plain(front.len())] {
        let mut frames = id3_frame(b"APIC", size, 0, &front);
        frames.extend(id3_frame(b"TIT2", synchsafe(5), 0, b"\0Song"));
        assert_eq!(
            cover(&id3_tag(4, 0, &frames)),
            Some(("image/jpeg".to_string(), image.clone()))
        );
    }
}

#[test]
fn id3v24_frame_flags_are_undone_before_reading_the_picture() {
    let image = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0x00, 0x01];
    let stored = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0x00, 0x00, 0x01];
    let mut content = synchsafe(0).to_vec();
    content.extend(apic(3, "image/jpeg", &stored));
    let frame = id3_frame(b"APIC", synchsafe(content.len()), 0x03, &content);
    assert_eq!(
        cover(&id3_tag(4, 0x80, &frame)),
        Some(("image/jpeg".to_string(), image.to_vec()))
    );

    let compressed = id3_frame(b"APIC", synchsafe(content.len()), 0x08, &content);
    assert_eq!(cover(&id3_tag(4, 0, &compressed)), None);
}

#[test]
fn id3v22_picture_is_read() {
    let mut content = b"\0JPG\x03\0".to_vec();
    content.extend(JPEG);
    let mut frame = b"PIC".to_vec();
    frame.extend(&plain(content.len())[1..]);
    frame.extend(content);
    assert_eq!(cover(&id3_tag(2, 0, &frame)), jpeg());
}

#[test]
fn truncated_id3_tag_still_yields_its_complete_picture() {
    let front = apic(3, "image/jpeg", JPEG);
    let mut tag = id3v23_with(&front);
    tag[6..10].copy_from_slice(&synchsafe(5_000));
    assert_eq!(cover(&tag), jpeg());
}

#[test]
fn flac_picture_is_read_after_leading_id3_tags() {
    let text = id3_tag(3, 0, &id3_frame(b"TIT2", plain(5), 0, b"\0Song"));
    let mut file = text.clone();
    file.extend(&text);
    file.extend(flac_stream(&[(0, vec![0; 34]), (6, flac_picture(3, JPEG))]));
    assert_eq!(cover(&file), jpeg());
}

#[test]
fn flac_front_cover_wins_over_an_earlier_picture() {
    let file = flac_stream(&[(6, flac_picture(5, PNG)), (6, flac_picture(3, JPEG))]);
    assert_eq!(cover(&file), jpeg());
}

#[test]
fn oversized_picture_is_skipped_without_failing_the_track() {
    let mut content = apic(3, "image/jpeg", JPEG);
    content.resize(MAX_ARTWORK_IMAGE_BYTES + 64, 0);
    assert_eq!(cover(&id3v23_with(&content)), None);
}

#[test]
fn wav_and_aiff_id3_chunks_are_read() {
    let tag = id3v23_with(&apic(3, "image/jpeg", JPEG));
    let mut wav = b"RIFF\0\0\0\0WAVE".to_vec();
    wav.extend(iff_chunk(b"data", 3_u32.to_le_bytes(), &[1, 2, 3]));
    wav.extend(iff_chunk(
        b"id3 ",
        u32::try_from(tag.len()).unwrap().to_le_bytes(),
        &tag,
    ));
    assert_eq!(cover(&wav), jpeg());

    let mut aiff = b"FORM\0\0\0\0AIFF".to_vec();
    aiff.extend(iff_chunk(b"SSND", plain(3), &[1, 2, 3]));
    aiff.extend(iff_chunk(b"ID3 ", plain(tag.len()), &tag));
    assert_eq!(cover(&aiff), jpeg());
}

#[test]
fn ogg_picture_spanning_pages_of_a_multiplexed_file_is_read() {
    let mut image = JPEG.to_vec();
    image.resize(600, 0x22);
    let mut comments = b"\x03vorbis".to_vec();
    comments.extend(vorbis_comments(&[
        "TITLE=Song".to_string(),
        format!(
            "metadata_block_picture={}",
            BASE64.encode(flac_picture(3, &image))
        ),
    ]));
    let (first, second) = comments.split_at(255 * 2);
    let mut rest = vec![255_u8; second.len() / 255];
    rest.push((second.len() % 255) as u8);

    let mut file = ogg_page(7, &[30], &[0; 30]);
    file.extend(ogg_page(9, &[8], b"fishead\0"));
    file.extend(ogg_page(7, &[255, 255], first));
    file.extend(ogg_page(9, &[4], b"skip"));
    file.extend(ogg_page(7, &rest, second));
    assert_eq!(cover(&file), Some(("image/jpeg".to_string(), image)));
}

#[test]
fn opus_tags_with_a_bare_cover_are_read() {
    let mut comments = b"OpusTags".to_vec();
    comments.extend(vorbis_comments(&[format!(
        "COVERART={}",
        BASE64.encode(JPEG)
    )]));
    let mut file = ogg_page(1, &[19], &[0; 19]);
    file.extend(ogg_page(
        1,
        &[u8::try_from(comments.len()).unwrap()],
        &comments,
    ));
    assert_eq!(cover(&file), jpeg());
}

#[test]
fn ape_cover_is_read_before_an_id3v1_tag() {
    let mut value = b"cover.jpg\0".to_vec();
    value.extend(JPEG);
    let mut item = u32::try_from(value.len()).unwrap().to_le_bytes().to_vec();
    item.extend([0; 4]);
    item.extend(b"Cover Art (Front)\0");
    item.extend(value);

    let mut file = vec![0x55; 64];
    file.extend(&item);
    file.extend(b"APETAGEX");
    file.extend(2_000_u32.to_le_bytes());
    file.extend(u32::try_from(item.len() + 32).unwrap().to_le_bytes());
    file.extend(1_u32.to_le_bytes());
    file.extend([0; 12]);
    assert_eq!(cover(&file), jpeg());

    file.extend(b"TAG");
    file.extend([0; 125]);
    assert_eq!(cover(&file), jpeg());
}

#[test]
fn mp4_cover_skips_empty_and_mislabeled_data() {
    let mut images = mp4_data(13, b"");
    images.extend(mp4_data(13, PNG));
    let items = mp4_atom(b"ilst", &mp4_atom(b"covr", &images));
    let mut meta = vec![0; 4];
    meta.extend(mp4_atom(b"hdlr", &[0; 25]));
    meta.extend(&items);
    assert_eq!(cover(&mp4_with_meta(&meta)), png());

    let mut quicktime_meta = mp4_atom(b"hdlr", &[0; 25]);
    quicktime_meta.extend(&items);
    assert_eq!(cover(&mp4_with_meta(&quicktime_meta)), png());
}

#[test]
fn malformed_metadata_yields_no_cover() {
    let huge = [0xff, 0xff, 0xff, 0xff];
    for bytes in [
        b"".as_slice(),
        b"ID3",
        b"ID3\x03\0\0\x7f\x7f\x7f\x7f",
        b"fLaC\x06\xff\xff\xff",
        b"RIFF\0\0\0\0WAVEid3 \xff\xff\xff\xff",
        b"OggS",
        b"\0\0\0\x18ftypM4A \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01moov",
    ] {
        assert_eq!(cover(bytes), None);
    }
    let mut frames = b"APIC".to_vec();
    frames.extend(huge);
    frames.extend([0, 0, 1, 2, 3]);
    for version in [2, 3, 4] {
        assert_eq!(cover(&id3_tag(version, 0xc0, &frames)), None);
    }
    let mut block = 3_u32.to_be_bytes().to_vec();
    block.extend(huge);
    assert_eq!(cover(&flac_stream(&[(6, block)])), None);
}
