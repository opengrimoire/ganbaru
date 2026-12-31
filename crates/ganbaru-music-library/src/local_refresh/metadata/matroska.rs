//! Length of Matroska and WebM files, read from their segment information.

use std::io::{Read, Seek, SeekFrom};

const EBML_HEADER: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const INFORMATION: u32 = 0x1549_A966;
const TIMESTAMP_SCALE: u32 = 0x2AD7B1;
const DURATION: u32 = 0x4489;
/// The first group of media data, which follows the information.
const CLUSTER: u32 = 0x1F43_B675;

/// Nanoseconds of one timestamp unit in a file that names no other scale.
const DEFAULT_TIMESTAMP_SCALE: u64 = 1_000_000;
const NANOSECONDS_PER_MILLISECOND: f64 = 1_000_000.0;
/// Elements read at one level before a file counts as malformed.
const MAX_SIBLINGS: usize = 4_096;
/// The longest header: an id of 4 bytes and a size of 8.
const MAX_HEADER_BYTES: u64 = 12;

/// Where the content of one element lies in the file.
#[derive(Clone, Copy)]
struct Element {
    id: u32,
    start: u64,
    end: u64,
}

/// Returns the length of the file in milliseconds, or `None` when it names none.
pub(super) fn read_duration_ms(media: &mut (impl Read + Seek)) -> Result<Option<i64>, String> {
    let length = media
        .seek(SeekFrom::End(0))
        .map_err(|error| format!("Matroska inspection failed: {error}"))?;
    let Some(header) = element_at(media, 0, length)?.filter(|element| element.id == EBML_HEADER)
    else {
        return Ok(None);
    };
    let Some(segment) = find_child(media, header.end, length, SEGMENT)? else {
        return Ok(None);
    };
    let Some(information) = find_child(media, segment.start, segment.end, INFORMATION)? else {
        return Ok(None);
    };
    let scale = match find_child(media, information.start, information.end, TIMESTAMP_SCALE)? {
        Some(element) => read_unsigned(media, element)?,
        None => DEFAULT_TIMESTAMP_SCALE,
    };
    let Some(duration) = find_child(media, information.start, information.end, DURATION)? else {
        return Ok(None);
    };
    let milliseconds =
        (read_float(media, duration)? * scale as f64 / NANOSECONDS_PER_MILLISECOND).round();
    Ok((milliseconds >= 1.0 && milliseconds < i64::MAX as f64).then_some(milliseconds as i64))
}

/// Finds the first element `id` between `position` and `end`, before any media data.
fn find_child(
    media: &mut (impl Read + Seek),
    mut position: u64,
    end: u64,
    id: u32,
) -> Result<Option<Element>, String> {
    for _ in 0..MAX_SIBLINGS {
        let Some(element) = element_at(media, position, end)? else {
            return Ok(None);
        };
        if element.id == id {
            return Ok(Some(element));
        }
        if element.id == CLUSTER {
            return Ok(None);
        }
        position = element.end;
    }
    Err("Matroska file has too many elements before its information".to_string())
}

/// Reads the element header at `position`. The content stops at `end`, also when the element names
/// no size, as in files written while recording.
fn element_at(
    media: &mut (impl Read + Seek),
    position: u64,
    end: u64,
) -> Result<Option<Element>, String> {
    let available = end.saturating_sub(position).min(MAX_HEADER_BYTES);
    let mut header = Vec::with_capacity(MAX_HEADER_BYTES as usize);
    media
        .seek(SeekFrom::Start(position))
        .and_then(|_| media.by_ref().take(available).read_to_end(&mut header))
        .map_err(|error| format!("Matroska header read failed: {error}"))?;
    let Some((id, id_length)) = number(&header, 4, true) else {
        return Ok(None);
    };
    let Some((size, size_length)) = number(&header[id_length..], 8, false) else {
        return Ok(None);
    };
    let Ok(id) = u32::try_from(id) else {
        return Ok(None);
    };
    let start = position + (id_length + size_length) as u64;
    let unknown_size = size == (1_u64 << (7 * size_length)) - 1;
    Ok(Some(Element {
        id,
        start,
        end: if unknown_size {
            end
        } else {
            start.saturating_add(size)
        },
    }))
}

/// Reads a number whose leading zero bits tell its length, and returns both. Ids keep the bit that
/// marks the length.
fn number(bytes: &[u8], max_length: usize, keep_marker: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let length = first.leading_zeros() as usize + 1;
    if length > max_length || bytes.len() < length {
        return None;
    }
    let first = if keep_marker {
        u64::from(first)
    } else {
        u64::from(first) & ((1_u64 << (8 - length)) - 1)
    };
    let value = bytes[1..length]
        .iter()
        .fold(first, |value, byte| value << 8 | u64::from(*byte));
    Some((value, length))
}

fn read_unsigned(media: &mut (impl Read + Seek), element: Element) -> Result<u64, String> {
    let bytes = read_value(media, element)?;
    Ok(bytes
        .iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte)))
}

fn read_float(media: &mut (impl Read + Seek), element: Element) -> Result<f64, String> {
    let bytes = read_value(media, element)?;
    if let Ok(bytes) = <[u8; 8]>::try_from(bytes.as_slice()) {
        Ok(f64::from_be_bytes(bytes))
    } else if let Ok(bytes) = <[u8; 4]>::try_from(bytes.as_slice()) {
        Ok(f64::from(f32::from_be_bytes(bytes)))
    } else {
        Err("Matroska duration has an unsupported size".to_string())
    }
}

/// Reads a number of at most 8 bytes.
fn read_value(media: &mut (impl Read + Seek), element: Element) -> Result<Vec<u8>, String> {
    let length = element.end - element.start;
    if length > 8 {
        return Err("Matroska number exceeds 8 bytes".to_string());
    }
    let mut bytes = vec![0_u8; length as usize];
    media
        .seek(SeekFrom::Start(element.start))
        .and_then(|_| media.read_exact(&mut bytes))
        .map_err(|error| format!("Matroska number read failed: {error}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const VOID: u32 = 0xEC;
    const UNKNOWN_SIZE: [u8; 8] = [0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];

    fn id_bytes(id: u32) -> Vec<u8> {
        let bytes = id.to_be_bytes();
        bytes[bytes.iter().position(|byte| *byte != 0).unwrap()..].to_vec()
    }

    fn element(id: u32, content: &[u8]) -> Vec<u8> {
        let mut bytes = id_bytes(id);
        bytes.extend((content.len() as u32 | 0x1000_0000).to_be_bytes());
        bytes.extend(content);
        bytes
    }

    fn file(segment: Vec<u8>) -> Cursor<Vec<u8>> {
        Cursor::new([element(EBML_HEADER, &[0; 20]), segment].concat())
    }

    #[test]
    fn reads_the_length_with_the_scale_of_the_file() {
        let duration = element(DURATION, &92_933.0_f64.to_be_bytes());
        let short = element(DURATION, &1_500.0_f32.to_be_bytes());
        let scale = element(TIMESTAMP_SCALE, &100_000_u32.to_be_bytes());
        for (information, expected) in [
            (duration.clone(), Some(92_933)),
            // The scale counts wherever it is.
            ([duration, scale].concat(), Some(9_293)),
            (short, Some(1_500)),
            (element(DURATION, &0.0_f64.to_be_bytes()), None),
            (element(DURATION, &f64::NAN.to_be_bytes()), None),
            (Vec::new(), None),
        ] {
            let children = [element(VOID, &[0; 300]), element(INFORMATION, &information)].concat();
            assert_eq!(
                read_duration_ms(&mut file(element(SEGMENT, &children))),
                Ok(expected)
            );
        }
    }

    #[test]
    fn reads_a_segment_without_a_size() {
        let information = element(INFORMATION, &element(DURATION, &5_000.0_f64.to_be_bytes()));
        let segment = [id_bytes(SEGMENT), UNKNOWN_SIZE.to_vec(), information].concat();
        assert_eq!(read_duration_ms(&mut file(segment)), Ok(Some(5_000)));
    }

    #[test]
    fn stops_at_the_media_data_and_at_damaged_files() {
        let information = element(INFORMATION, &element(DURATION, &5_000.0_f64.to_be_bytes()));
        let late = [element(CLUSTER, &[0; 40]), information.clone()].concat();
        assert_eq!(
            read_duration_ms(&mut file(element(SEGMENT, &late))),
            Ok(None)
        );
        assert_eq!(
            read_duration_ms(&mut Cursor::new(b"not a video at all".to_vec())),
            Ok(None)
        );
        assert_eq!(read_duration_ms(&mut Cursor::new(Vec::new())), Ok(None));
        let whole = file(element(SEGMENT, &information)).into_inner();
        for length in 0..whole.len() {
            assert!(!matches!(
                read_duration_ms(&mut Cursor::new(whole[..length].to_vec())),
                Ok(Some(_))
            ));
        }
    }
}
