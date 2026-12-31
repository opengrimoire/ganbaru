//! Types of Steam apps, read from the app details that Steam caches on this computer.
//!
//! Tools, soundtracks, and programs install into the same library as games, and only this cache
//! tells them apart without asking a server. Steam keeps it in one file, or since late 2026 in 256
//! shards with the type in their index. Other versions are ignored, which leaves the types unknown.

use super::vdf;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const SINGLE_FILE_MAGIC: u32 = 0x0756_4429;
const SHARD_MAGIC: u32 = 0x0756_442a;
const UNIVERSE_BYTES: i64 = 4;

/// Bytes of a record in the single file between its size and its document.
const RECORD_DETAIL_BYTES: usize = 60;
const MAX_RECORD_BYTES: usize = 16 * 1024 * 1024;
const MAX_KEY_TABLE_BYTES: u64 = 16 * 1024 * 1024;

const SHARD_HEADER_FIELDS_AFTER_MAGIC: usize = 10;
/// Bytes of a shard index entry up to and including the size of its remaining fields.
const SHARD_ENTRY_HEAD_BYTES: usize = 16;
/// Position of the type among the remaining fields of a shard index entry.
const SHARD_ENTRY_TYPE_OFFSET: usize = 37;
const MAX_SHARD_INDEX_BYTES: usize = 16 * 1024 * 1024;

const SHARD_TYPE_GAME: u32 = 1;
const SHARD_TYPE_DEMO: u32 = 8;
const SHARD_TYPE_BETA: u32 = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteamAppKind {
    Game,
    Other,
}

/// The kinds of the apps in `ids` that the cache in `appcache` knows.
pub fn app_kinds(appcache: &Path, ids: &HashSet<u32>) -> HashMap<u32, SteamAppKind> {
    let mut kinds = HashMap::new();
    if ids.is_empty() {
        return kinds;
    }
    let mut shards = HashMap::<u8, HashSet<u32>>::new();
    for id in ids {
        shards.entry(shard_of(*id)).or_default().insert(*id);
    }
    for (shard, ids) in shards {
        // The letter case of the number is not documented, and folders on Linux tell it apart.
        for name in [
            format!("appinfo_{shard:02x}.vdf"),
            format!("appinfo_{shard:02X}.vdf"),
        ] {
            // A partly read file still tells the kinds that come before the unreadable part.
            if read_shard(&appcache.join("appinfo").join(name), &ids, &mut kinds).is_some() {
                break;
            }
        }
    }
    if kinds.is_empty() {
        let _ = read_single_file(&appcache.join("appinfo.vdf"), ids, &mut kinds);
    }
    kinds
}

fn shard_of(id: u32) -> u8 {
    let mut hash = id;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xc2b2_ae35);
    hash ^= hash >> 16;
    hash.to_le_bytes()[0]
}

fn read_u32(reader: &mut impl Read) -> Option<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes).ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..)?
        .first_chunk::<4>()
        .map(|bytes| u32::from_le_bytes(*bytes))
}

fn read_shard(
    path: &Path,
    ids: &HashSet<u32>,
    kinds: &mut HashMap<u32, SteamAppKind>,
) -> Option<()> {
    let mut file = BufReader::new(File::open(path).ok()?);
    if read_u32(&mut file)? != SHARD_MAGIC {
        return None;
    }
    let mut header = [0; SHARD_HEADER_FIELDS_AFTER_MAGIC];
    for field in &mut header {
        *field = read_u32(&mut file)?;
    }
    let [_, _, _, _, index_size, ..] = header;
    let index_size = usize::try_from(index_size).ok()?;
    if index_size > MAX_SHARD_INDEX_BYTES {
        return None;
    }
    let mut index = vec![0; index_size];
    file.read_exact(&mut index).ok()?;
    let mut entries = index.as_slice();
    while !entries.is_empty() {
        let id = u32_at(entries, 0)?;
        let rest = entries.get(SHARD_ENTRY_HEAD_BYTES..)?;
        let rest_size = usize::try_from(u32_at(entries, SHARD_ENTRY_HEAD_BYTES - 4)?).ok()?;
        if ids.contains(&id) {
            let kind = u32_at(rest.get(..rest_size)?, SHARD_ENTRY_TYPE_OFFSET)?;
            if kind != 0 {
                let is_game = kind & (SHARD_TYPE_GAME | SHARD_TYPE_DEMO | SHARD_TYPE_BETA) != 0;
                kinds.insert(id, kind_of(is_game));
            }
        }
        entries = rest.get(rest_size..)?;
    }
    Some(())
}

fn read_single_file(
    path: &Path,
    ids: &HashSet<u32>,
    kinds: &mut HashMap<u32, SteamAppKind>,
) -> Option<()> {
    let mut file = BufReader::new(File::open(path).ok()?);
    if read_u32(&mut file)? != SINGLE_FILE_MAGIC {
        return None;
    }
    file.seek_relative(UNIVERSE_BYTES).ok()?;
    let mut keys_at = [0; 8];
    file.read_exact(&mut keys_at).ok()?;
    let records_at = file.stream_position().ok()?;
    file.seek(SeekFrom::Start(u64::from_le_bytes(keys_at)))
        .ok()?;
    let _key_count = read_u32(&mut file)?;
    let mut keys = Vec::new();
    file.by_ref()
        .take(MAX_KEY_TABLE_BYTES)
        .read_to_end(&mut keys)
        .ok()?;
    let key = |name: &[u8]| {
        keys.split(|byte| *byte == 0)
            .position(|key| key == name)
            .and_then(|position| u32::try_from(position).ok())
    };
    let (common, app_type) = (key(b"common")?, key(b"type")?);
    file.seek(SeekFrom::Start(records_at)).ok()?;
    let mut missing = ids.len();
    while missing > 0 {
        let id = read_u32(&mut file)?;
        if id == 0 {
            break;
        }
        let size = read_u32(&mut file)?;
        if !ids.contains(&id) {
            file.seek_relative(i64::from(size)).ok()?;
            continue;
        }
        missing -= 1;
        let size = usize::try_from(size).ok()?;
        if size > MAX_RECORD_BYTES {
            return None;
        }
        let mut record = vec![0; size];
        file.read_exact(&mut record).ok()?;
        let kind = record
            .get(RECORD_DETAIL_BYTES..)
            .and_then(|document| vdf::binary_string(document, common, app_type));
        if let Some(kind) = kind {
            let is_game = [b"game".as_slice(), b"demo", b"beta"]
                .iter()
                .any(|game| kind.eq_ignore_ascii_case(game));
            kinds.insert(id, kind_of(is_game));
        }
    }
    Some(())
}

fn kind_of(is_game: bool) -> SteamAppKind {
    if is_game {
        SteamAppKind::Game
    } else {
        SteamAppKind::Other
    }
}
