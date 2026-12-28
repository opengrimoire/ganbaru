//! Loopback server that lends local media files and covers to the desktop webviews.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::path_authority::{MusicPathKind, authorize};
use ganbaru_music_library::artwork::{ArtworkImage, extract_embedded_artwork, read_artwork_file};
use ganbaru_music_library::managed_artwork;
use ganbaru_vault::access::VaultAccess;
use sha2::{Digest, Sha256};

/// Loopback host secrets. Media URLs carry the token of this launch and keyed IDs.
pub struct MusicHostState {
    media_base_url: String,
    media_token: String,
    media_id_key: String,
    registry: Arc<Mutex<MusicMediaRegistry>>,
}

struct MusicHostShared {
    /// The exact `Host` header the loopback listener answers, which refuses DNS rebinding.
    host: String,
    media_token: String,
    registry: Arc<Mutex<MusicMediaRegistry>>,
    media_streams: Arc<MusicHostConnectionLimit>,
}

#[derive(Clone)]
enum HostedMedia {
    File(PathBuf),
    Bytes {
        content_type: String,
        bytes: Arc<Vec<u8>>,
    },
}

impl HostedMedia {
    fn resident_bytes(&self) -> usize {
        match self {
            Self::File(_) => 0,
            Self::Bytes { bytes, .. } => bytes.len(),
        }
    }
}

/// One window's claim on a hosted entry.
#[derive(Clone)]
struct HostedMediaHold {
    /// Newest playback generation of the window that asked for the entry.
    generation: u64,
    /// Whether the window reported the entry as on screen, which protects it from eviction.
    retained: bool,
}

#[derive(Clone)]
struct HostedMediaEntry {
    media: HostedMedia,
    /// Claims by window label. The entry lives while at least one window holds it.
    holders: HashMap<String, HostedMediaHold>,
    last_used: u64,
}

impl HostedMediaEntry {
    fn is_retained(&self) -> bool {
        self.holders.values().any(|hold| hold.retained)
    }
}

/// Media that the loopback host serves, held per window.
///
/// Every window presents playback by itself and numbers its own generations, so one window
/// never makes the registrations of another stale and never releases its media.
struct MusicMediaRegistry {
    entries: HashMap<String, HostedMediaEntry>,
    clock: u64,
    max_entries: usize,
    max_resident_bytes: usize,
}

impl MusicMediaRegistry {
    fn new() -> Self {
        Self::with_limits(
            MUSIC_HOST_MAX_REGISTRY_ENTRIES,
            MUSIC_HOST_MAX_REGISTRY_BYTES,
        )
    }

    fn with_limits(max_entries: usize, max_resident_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            clock: 0,
            max_entries,
            max_resident_bytes,
        }
    }

    /// Hosts media for a window until it retains a newer generation without it, or closes.
    fn register(
        &mut self,
        owner: &str,
        id: String,
        media: HostedMedia,
        generation: u64,
    ) -> Result<(), String> {
        self.clock = self.clock.saturating_add(1);
        let old_entry = self.entries.remove(&id);
        let mut holders = old_entry
            .as_ref()
            .map(|entry| entry.holders.clone())
            .unwrap_or_default();
        holders
            .entry(owner.to_string())
            .and_modify(|hold| hold.generation = hold.generation.max(generation))
            .or_insert(HostedMediaHold {
                generation,
                retained: false,
            });
        self.entries.insert(
            id.clone(),
            HostedMediaEntry {
                media,
                holders,
                last_used: self.clock,
            },
        );
        self.evict_unretained_to_limits();
        if self.is_over_limit() || !self.entries.contains_key(&id) {
            self.entries.remove(&id);
            if let Some(old_entry) = old_entry {
                self.entries.insert(id, old_entry);
            }
            self.evict_unretained_to_limits();
            return Err("media host registry is full".to_string());
        }
        Ok(())
    }

    /// Keeps the listed media for a window and releases its other media up to `generation`.
    /// Media that the window registered for a later generation stays.
    fn retain(&mut self, owner: &str, generation: u64, retained: &HashSet<String>) {
        self.entries.retain(|id, entry| {
            if retained.contains(id) {
                let hold = entry
                    .holders
                    .entry(owner.to_string())
                    .or_insert(HostedMediaHold {
                        generation,
                        retained: true,
                    });
                hold.generation = hold.generation.max(generation);
                hold.retained = true;
            } else if entry
                .holders
                .get(owner)
                .is_some_and(|hold| hold.generation <= generation)
            {
                entry.holders.remove(owner);
            }
            !entry.holders.is_empty()
        });
    }

    /// Releases everything a closed window held.
    fn release(&mut self, owner: &str) {
        self.entries.retain(|_, entry| {
            entry.holders.remove(owner);
            !entry.holders.is_empty()
        });
    }

    fn get(&mut self, id: &str) -> Option<HostedMedia> {
        self.clock = self.clock.saturating_add(1);
        let entry = self.entries.get_mut(id)?;
        entry.last_used = self.clock;
        Some(entry.media.clone())
    }

    fn resident_bytes(&self) -> usize {
        self.entries
            .values()
            .map(|entry| entry.media.resident_bytes())
            .fold(0, usize::saturating_add)
    }

    fn is_over_limit(&self) -> bool {
        self.entries.len() > self.max_entries || self.resident_bytes() > self.max_resident_bytes
    }

    fn evict_unretained_to_limits(&mut self) {
        while self.is_over_limit() {
            let candidate = self
                .entries
                .iter()
                .filter(|(_, entry)| !entry.is_retained())
                .min_by(|(left_id, left), (right_id, right)| {
                    left.last_used
                        .cmp(&right.last_used)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(candidate) = candidate else {
                break;
            };
            self.entries.remove(&candidate);
        }
    }

    #[cfg(test)]
    fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct HttpRequest {
    method: String,
    path: String,
    host: Option<String>,
    range: Option<String>,
}

struct DeadlineTcpReader<'a> {
    stream: &'a mut TcpStream,
    deadline: Instant,
}

impl<'a> DeadlineTcpReader<'a> {
    fn new(stream: &'a mut TcpStream, timeout: Duration) -> Self {
        Self {
            stream,
            deadline: Instant::now() + timeout,
        }
    }
}

impl Read for DeadlineTcpReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(buffer)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpRequestError {
    Incomplete,
    Malformed,
    Timeout,
    TooLarge,
}

impl HttpRequestError {
    fn response(self) -> (&'static str, &'static str) {
        match self {
            Self::Incomplete | Self::Malformed => ("400 Bad Request", "Bad request"),
            Self::Timeout => ("408 Request Timeout", "Request timeout"),
            Self::TooLarge => (
                "431 Request Header Fields Too Large",
                "Request headers too large",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ByteRange {
    pub(super) start: u64,
    pub(super) end: u64,
}

const MUSIC_HOST_TOKEN_BYTES: usize = 32;
/// Keyed media IDs keep 128 bits of the digest.
const MUSIC_HOST_MEDIA_ID_BYTES: usize = 16;
/// Connections still sending request headers; each holds a slot for at most the read timeout.
const MUSIC_HOST_MAX_PENDING_CONNECTIONS: usize = 32;
/// Authorized media responses, which only token holders can occupy.
const MUSIC_HOST_MAX_MEDIA_STREAMS: usize = 8;
const MUSIC_HOST_MAX_REQUEST_HEADER_BYTES: usize = 16 * 1024;
const MUSIC_HOST_READ_TIMEOUT: Duration = Duration::from_secs(3);
const MUSIC_HOST_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const MUSIC_HOST_MAX_REGISTRY_ENTRIES: usize = 128;
const MUSIC_HOST_MAX_REGISTRY_BYTES: usize = 64 * 1024 * 1024;
const MUSIC_HOST_MAX_MEDIA_URLS_PER_COMMAND: usize = 128;
const BASIC_RESPONSE_CSP: &str =
    "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; sandbox";

impl MusicHostState {
    fn registry(&self) -> Result<MutexGuard<'_, MusicMediaRegistry>, String> {
        self.registry
            .lock()
            .map_err(|_| "media host registry is temporarily unavailable".to_string())
    }

    /// Hosts a granted media file for the window `owner` and returns its URL. Reads the disk, so
    /// call it on a blocking thread.
    pub fn register_file(
        &self,
        vault: &VaultAccess,
        owner: &str,
        path: &str,
        generation: u64,
    ) -> Result<String, String> {
        let path = authorize(vault, path, MusicPathKind::File)?;
        let id = hosted_media_id(self, path.as_os_str().as_encoded_bytes());
        self.registry()?
            .register(owner, id.clone(), HostedMedia::File(path), generation)?;
        Ok(hosted_media_url(self, &id))
    }

    /// Hosts the cover of a playing track for the window `owner`, or returns `None` when the
    /// track has no readable cover. `artwork_path` is the stored cover location that the session
    /// reports. Reads the disk, so call it on a blocking thread.
    pub fn register_track_artwork(
        &self,
        vault: &VaultAccess,
        owner: &str,
        path: &str,
        artwork_path: Option<&str>,
        generation: u64,
    ) -> Result<Option<String>, String> {
        let Some(artwork) = load_track_artwork(vault, path, artwork_path)? else {
            return Ok(None);
        };
        let id = hosted_media_id(self, &artwork_identity(&artwork));
        self.registry()?.register(
            owner,
            id.clone(),
            HostedMedia::Bytes {
                content_type: artwork.content_type,
                bytes: Arc::new(artwork.bytes),
            },
            generation,
        )?;
        Ok(Some(hosted_media_url(self, &id)))
    }

    /// Keeps the listed media for the window `owner` and releases its other media up to
    /// `generation`.
    pub fn retain(
        &self,
        owner: &str,
        media_urls: Vec<String>,
        generation: u64,
    ) -> Result<(), String> {
        let ids = hosted_media_ids(self, media_urls)?;
        self.registry()?.retain(owner, generation, &ids);
        Ok(())
    }

    /// Releases the hosted media of a window that closed.
    pub fn release(&self, owner: &str) {
        match self.registry.lock() {
            Ok(mut registry) => registry.release(owner),
            Err(_) => eprintln!("media host registry is unavailable for a closed window"),
        }
    }
}

/// Identity of hosted cover bytes, so tracks that share a cover also share its URL.
fn artwork_identity(artwork: &ArtworkImage) -> Vec<u8> {
    let mut identity = b"artwork:".to_vec();
    identity.extend_from_slice(artwork.content_type.as_bytes());
    identity.extend_from_slice(&Sha256::digest(&artwork.bytes));
    identity
}

/// Loads the cover of a track from its stored location, then from the media file itself.
///
/// A stored cover can be deleted or replaced after the library recorded it, so a failure there
/// is logged and the next source is tried.
pub fn load_track_artwork(
    vault: &VaultAccess,
    path: &str,
    artwork_path: Option<&str>,
) -> Result<Option<ArtworkImage>, String> {
    let track = authorize(vault, path, MusicPathKind::File)?;
    if let Some(stored) = artwork_path.filter(|stored| !stored.is_empty()) {
        match load_stored_artwork(vault, stored) {
            Ok(artwork) => return Ok(Some(artwork)),
            Err(error) => {
                eprintln!("stored music cover is unavailable, trying the media file: {error}");
            }
        }
    }
    extract_embedded_artwork(&track)
}

/// Reads a managed vault cover or an image file inside an authorized library folder.
fn load_stored_artwork(vault: &VaultAccess, stored: &str) -> Result<ArtworkImage, String> {
    if managed_artwork::is_artwork_reference(stored) {
        let vault_root = vault.vault_path()?;
        let artwork = managed_artwork::read_artwork(&vault_root, stored)
            .map_err(|error| error.to_string())?;
        return Ok(ArtworkImage {
            content_type: artwork.content_type,
            bytes: artwork.bytes,
        });
    }
    let path = authorize(vault, stored, MusicPathKind::File)?;
    read_artwork_file(&path)
}

/// A per-launch keyed ID for hosted media, so a path or artwork identity cannot predict its URL.
fn hosted_media_id(state: &MusicHostState, identity: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(state.media_id_key.as_bytes());
    hasher.update([0]);
    hasher.update(identity);
    hex(&hasher.finalize()[..MUSIC_HOST_MEDIA_ID_BYTES])
}

fn hosted_media_url(state: &MusicHostState, id: &str) -> String {
    format!(
        "{}/media/{id}?token={}",
        state.media_base_url, state.media_token
    )
}

fn hosted_media_ids(
    state: &MusicHostState,
    media_urls: Vec<String>,
) -> Result<HashSet<String>, String> {
    if media_urls.len() > MUSIC_HOST_MAX_MEDIA_URLS_PER_COMMAND {
        return Err("too many hosted media URLs".to_string());
    }
    let prefix = format!("{}/media/", state.media_base_url);
    media_urls
        .into_iter()
        .map(|url| {
            let suffix = url
                .strip_prefix(&prefix)
                .ok_or_else(|| "invalid hosted media URL".to_string())?;
            let (id, _) = suffix
                .split_once('?')
                .ok_or_else(|| "invalid hosted media URL".to_string())?;
            if id.is_empty() || id.contains('/') {
                return Err("invalid hosted media URL".to_string());
            }
            let token =
                request_token(&url).ok_or_else(|| "invalid hosted media URL".to_string())?;
            if !constant_time_token_eq(&state.media_token, token) {
                return Err("invalid hosted media URL".to_string());
            }
            Ok(id.to_string())
        })
        .collect()
}

struct MusicHostConnectionLimit {
    active: AtomicUsize,
    max: usize,
}

impl MusicHostConnectionLimit {
    fn new(max: usize) -> Self {
        Self {
            active: AtomicUsize::new(0),
            max,
        }
    }

    fn try_acquire(self: &Arc<Self>) -> Option<MusicHostConnectionPermit> {
        let mut active = self.active.load(Ordering::Acquire);
        loop {
            if active >= self.max {
                return None;
            }
            match self.active.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(MusicHostConnectionPermit {
                        limit: Arc::clone(self),
                    });
                }
                Err(next) => active = next,
            }
        }
    }
}

struct MusicHostConnectionPermit {
    limit: Arc<MusicHostConnectionLimit>,
}

impl Drop for MusicHostConnectionPermit {
    fn drop(&mut self) {
        self.limit.active.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn spawn_music_host() -> Result<MusicHostState, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("failed to bind music player host: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to inspect music player host address: {e}"))?;
    let media_token = make_music_host_token()?;
    let registry = Arc::new(Mutex::new(MusicMediaRegistry::new()));
    let shared = Arc::new(MusicHostShared {
        host: addr.to_string(),
        media_token: media_token.clone(),
        registry: Arc::clone(&registry),
        media_streams: Arc::new(MusicHostConnectionLimit::new(MUSIC_HOST_MAX_MEDIA_STREAMS)),
    });
    let connection_limit = Arc::new(MusicHostConnectionLimit::new(
        MUSIC_HOST_MAX_PENDING_CONNECTIONS,
    ));
    let thread_shared = Arc::clone(&shared);
    let thread_connection_limit = Arc::clone(&connection_limit);
    thread::Builder::new()
        .name("music-player-host".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    continue;
                };
                let Some(permit) = thread_connection_limit.try_acquire() else {
                    reject_saturated_connection(stream);
                    continue;
                };
                let connection_shared = Arc::clone(&thread_shared);
                let spawn_result = thread::Builder::new()
                    .name("music-player-host-request".to_string())
                    .spawn(move || {
                        handle_music_host_stream(stream, connection_shared, permit);
                    });
                if spawn_result.is_err() {
                    continue;
                }
            }
        })
        .map_err(|e| format!("failed to start music player host: {e}"))?;

    Ok(MusicHostState {
        media_base_url: format!("http://{addr}"),
        media_token,
        media_id_key: make_music_host_token()?,
        registry,
    })
}

fn make_music_host_token() -> Result<String, String> {
    let provider = rustls::crypto::ring::default_provider();
    let mut bytes = [0_u8; MUSIC_HOST_TOKEN_BYTES];
    provider
        .secure_random
        .fill(&mut bytes)
        .map_err(|_| "failed to generate music host authorization".to_string())?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

/// Reads the request under a pending-connection permit and releases it before responding, so
/// connections that never authenticate cannot hold the slots that authorized media streams use.
fn handle_music_host_stream(
    mut stream: TcpStream,
    shared: Arc<MusicHostShared>,
    pending: MusicHostConnectionPermit,
) {
    if stream
        .set_write_timeout(Some(MUSIC_HOST_WRITE_TIMEOUT))
        .is_err()
    {
        return;
    }
    let request = read_http_request(&mut DeadlineTcpReader::new(
        &mut stream,
        MUSIC_HOST_READ_TIMEOUT,
    ));
    drop(pending);
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            let (status, body) = error.response();
            let _ = write_http_response(
                &mut stream,
                status,
                "text/plain; charset=utf-8",
                body,
                false,
                BASIC_RESPONSE_CSP,
            );
            return;
        }
    };
    handle_music_host_request(&mut stream, &request, &shared);
}

fn reject_saturated_connection(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(MUSIC_HOST_WRITE_TIMEOUT));
    let _ = write_http_response(
        &mut stream,
        "503 Service Unavailable",
        "text/plain; charset=utf-8",
        "Service unavailable",
        false,
        BASIC_RESPONSE_CSP,
    );
}

fn handle_music_host_request<W: Write>(
    stream: &mut W,
    request: &HttpRequest,
    shared: &MusicHostShared,
) {
    let is_head = request.method == "HEAD";
    if request.host.as_deref() != Some(shared.host.as_str()) {
        let _ = write_http_response(
            stream,
            "421 Misdirected Request",
            "text/plain; charset=utf-8",
            "Misdirected request",
            is_head,
            BASIC_RESPONSE_CSP,
        );
        return;
    }
    let token = request_token(&request.path);
    if request.method != "GET" && request.method != "HEAD" {
        let _ = write_http_response(
            stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            "Method not allowed",
            false,
            BASIC_RESPONSE_CSP,
        );
        return;
    }
    let route = request.path.split('?').next().unwrap_or_default();
    if route.starts_with("/media/")
        && token.is_some_and(|token| constant_time_token_eq(&shared.media_token, token))
    {
        let Some(_media_stream) = shared.media_streams.try_acquire() else {
            let _ = write_http_response(
                stream,
                "503 Service Unavailable",
                "text/plain; charset=utf-8",
                "Service unavailable",
                is_head,
                BASIC_RESPONSE_CSP,
            );
            return;
        };
        match media_from_request(request, shared) {
            Ok(media) => {
                if write_hosted_media_response(stream, request, &media).is_err() {
                    let _ = write_http_response(
                        stream,
                        "500 Internal Server Error",
                        "text/plain; charset=utf-8",
                        "Media read failed",
                        is_head,
                        BASIC_RESPONSE_CSP,
                    );
                }
            }
            Err(status) => {
                let _ = write_http_response(
                    stream,
                    status,
                    "text/plain; charset=utf-8",
                    status,
                    is_head,
                    BASIC_RESPONSE_CSP,
                );
            }
        }
        return;
    }
    let _ = write_http_response(
        stream,
        "404 Not Found",
        "text/plain; charset=utf-8",
        "Not found",
        is_head,
        BASIC_RESPONSE_CSP,
    );
}

fn read_http_request<R: Read>(stream: &mut R) -> Result<HttpRequest, HttpRequestError> {
    let mut bytes = Vec::with_capacity(1024);
    let header_end = loop {
        if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
        if bytes.len() >= MUSIC_HOST_MAX_REQUEST_HEADER_BYTES {
            return Err(HttpRequestError::TooLarge);
        }
        let mut buffer = [0_u8; 1024];
        let read_limit = buffer
            .len()
            .min(MUSIC_HOST_MAX_REQUEST_HEADER_BYTES - bytes.len());
        match stream.read(&mut buffer[..read_limit]) {
            Ok(0) => return Err(HttpRequestError::Incomplete),
            Ok(size) => bytes.extend_from_slice(&buffer[..size]),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(HttpRequestError::Timeout);
            }
            Err(_) => return Err(HttpRequestError::Malformed),
        }
    };
    let request =
        std::str::from_utf8(&bytes[..header_end]).map_err(|_| HttpRequestError::Malformed)?;
    let mut lines = request.split("\r\n");
    let request_line = lines.next().ok_or(HttpRequestError::Malformed)?;
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts
        .next()
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .ok_or(HttpRequestError::Malformed)?
        .to_string();
    let path = request_parts
        .next()
        .filter(|value| value.starts_with('/'))
        .ok_or(HttpRequestError::Malformed)?
        .to_string();
    let version = request_parts.next().ok_or(HttpRequestError::Malformed)?;
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || request_parts.next().is_some() {
        return Err(HttpRequestError::Malformed);
    }
    let mut host = None;
    let mut range = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(HttpRequestError::Malformed)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() && byte != b'\t')
        {
            return Err(HttpRequestError::Malformed);
        }
        if name.eq_ignore_ascii_case("host") {
            if host.is_some() {
                return Err(HttpRequestError::Malformed);
            }
            host = Some(value.trim().to_string());
        }
        if name.eq_ignore_ascii_case("range") {
            if range.is_some() {
                return Err(HttpRequestError::Malformed);
            }
            range = Some(value.trim().to_string());
        }
    }
    Ok(HttpRequest {
        method,
        path,
        host,
        range,
    })
}

fn request_token(path: &str) -> Option<&str> {
    let query = path.split_once('?')?.1;
    let mut token = None;
    for part in query.split('&') {
        let (name, value) = part.split_once('=')?;
        if name == "token" {
            if token.is_some() {
                return None;
            }
            token = Some(value);
        }
    }
    token
}

fn constant_time_token_eq(expected: &str, candidate: &str) -> bool {
    let expected = expected.as_bytes();
    let candidate = candidate.as_bytes();
    let mut difference = expected.len() ^ candidate.len();
    for (index, expected_byte) in expected.iter().enumerate() {
        difference |= usize::from(*expected_byte ^ candidate.get(index).copied().unwrap_or(0));
    }
    difference == 0
}

fn media_from_request(
    request: &HttpRequest,
    shared: &MusicHostShared,
) -> Result<HostedMedia, &'static str> {
    let path_without_query = request.path.split('?').next().unwrap_or_default();
    let id = path_without_query
        .strip_prefix("/media/")
        .filter(|value| !value.is_empty())
        .ok_or("404 Not Found")?;
    shared
        .registry
        .lock()
        .map_err(|_| "503 Service Unavailable")?
        .get(id)
        .ok_or("404 Not Found")
}

fn write_media_file_response<W: Write>(
    stream: &mut W,
    request: &HttpRequest,
    path: &Path,
) -> std::io::Result<()> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let content_type = media_content_type(path);
    let Some(range) = request
        .range
        .as_deref()
        .and_then(|value| parse_byte_range(value, len))
    else {
        write_media_headers(stream, "200 OK", content_type, len, None)?;
        if request.method != "HEAD" {
            copy_limited(&mut file, stream, len)?;
        }
        return Ok(());
    };

    write_media_headers(
        stream,
        "206 Partial Content",
        content_type,
        range.end - range.start + 1,
        Some((range, len)),
    )?;
    if request.method != "HEAD" {
        file.seek(SeekFrom::Start(range.start))?;
        copy_limited(&mut file, stream, range.end - range.start + 1)?;
    }
    Ok(())
}

fn write_hosted_media_response<W: Write>(
    stream: &mut W,
    request: &HttpRequest,
    media: &HostedMedia,
) -> std::io::Result<()> {
    match media {
        HostedMedia::File(path) => write_media_file_response(stream, request, path),
        HostedMedia::Bytes {
            content_type,
            bytes,
        } => write_media_bytes_response(stream, request, content_type, bytes.as_slice()),
    }
}

fn write_media_bytes_response<W: Write>(
    stream: &mut W,
    request: &HttpRequest,
    content_type: &str,
    bytes: &[u8],
) -> std::io::Result<()> {
    let len = bytes.len() as u64;
    let Some(range) = request
        .range
        .as_deref()
        .and_then(|value| parse_byte_range(value, len))
    else {
        write_media_headers(stream, "200 OK", content_type, len, None)?;
        if request.method != "HEAD" {
            stream.write_all(bytes)?;
            stream.flush()?;
        }
        return Ok(());
    };

    write_media_headers(
        stream,
        "206 Partial Content",
        content_type,
        range.end - range.start + 1,
        Some((range, len)),
    )?;
    if request.method != "HEAD" {
        let start = range.start as usize;
        let end = range.end as usize + 1;
        stream.write_all(&bytes[start..end])?;
        stream.flush()?;
    }
    Ok(())
}

fn write_media_headers<W: Write>(
    stream: &mut W,
    status: &str,
    content_type: &str,
    content_length: u64,
    content_range: Option<(ByteRange, u64)>,
) -> std::io::Result<()> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {content_length}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nContent-Security-Policy: {BASIC_RESPONSE_CSP}\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n"
    );
    if let Some((range, len)) = content_range {
        response.push_str(&format!(
            "Content-Range: bytes {}-{}/{}\r\n",
            range.start, range.end, len
        ));
    }
    response.push_str("\r\n");
    stream.write_all(response.as_bytes())
}

fn copy_limited<W: Write>(
    file: &mut File,
    stream: &mut W,
    mut remaining: u64,
) -> std::io::Result<()> {
    let mut buffer = [0_u8; 64 * 1024];
    while remaining > 0 {
        let read_limit =
            usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
        let bytes_read = file.read(&mut buffer[..read_limit])?;
        if bytes_read == 0 {
            break;
        }
        stream.write_all(&buffer[..bytes_read])?;
        remaining = remaining.saturating_sub(bytes_read as u64);
    }
    stream.flush()
}

pub(super) fn parse_byte_range(header: &str, len: u64) -> Option<ByteRange> {
    if len == 0 {
        return None;
    }
    let range = header.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (start, end) = range.split_once('-')?;
    if start.is_empty() {
        let suffix_len = end.parse::<u64>().ok()?.min(len);
        if suffix_len == 0 {
            return None;
        }
        return Some(ByteRange {
            start: len - suffix_len,
            end: len - 1,
        });
    }
    let start = start.parse::<u64>().ok()?;
    if start >= len {
        return None;
    }
    let end = if end.is_empty() {
        len - 1
    } else {
        end.parse::<u64>().ok()?.min(len - 1)
    };
    if end < start {
        return None;
    }
    Some(ByteRange { start, end })
}

pub(super) fn media_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("aac") => "audio/aac",
        Some("aif") | Some("aiff") => "audio/aiff",
        Some("flac") => "audio/flac",
        Some("m4a") | Some("alac") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("wma") => "audio/x-ms-wma",
        Some("avi") => "video/x-msvideo",
        Some("flv") => "video/x-flv",
        Some("m4v") | Some("mp4") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("mpeg") | Some("mpg") => "video/mpeg",
        Some("ogv") => "video/ogg",
        Some("webm") => "video/webm",
        Some("wmv") => "video/x-ms-wmv",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn write_http_response<W: Write>(
    stream: &mut W,
    status: &str,
    content_type: &str,
    body: &str,
    head_only: bool,
    content_security_policy: &str,
) -> io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: {content_security_policy}\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(response.as_bytes())?;
    if !head_only {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()
}

#[cfg(all(test, desktop))]
mod host_security_contract_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_range_parser_accepts_open_and_suffix_ranges() {
        assert_eq!(
            parse_byte_range("bytes=10-", 100),
            Some(ByteRange { start: 10, end: 99 })
        );
        assert_eq!(
            parse_byte_range("bytes=10-20", 100),
            Some(ByteRange { start: 10, end: 20 })
        );
        assert_eq!(
            parse_byte_range("bytes=-25", 100),
            Some(ByteRange { start: 75, end: 99 })
        );
    }

    #[test]
    fn byte_range_parser_rejects_unsatisfiable_ranges() {
        assert_eq!(parse_byte_range("bytes=100-200", 100), None);
        assert_eq!(parse_byte_range("bytes=20-10", 100), None);
        assert_eq!(parse_byte_range("items=0-10", 100), None);
    }

    #[test]
    fn media_content_type_maps_common_audio_formats() {
        assert_eq!(
            media_content_type(Path::new("/music/focus.mp3")),
            "audio/mpeg"
        );
        assert_eq!(
            media_content_type(Path::new("/music/focus.flac")),
            "audio/flac"
        );
    }

    #[test]
    fn media_content_type_maps_common_image_formats() {
        assert_eq!(
            media_content_type(Path::new("/music/cover.jpg")),
            "image/jpeg"
        );
        assert_eq!(
            media_content_type(Path::new("/music/folder.webp")),
            "image/webp"
        );
    }
}
