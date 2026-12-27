//! Closed, bounded messages of protocol 3.
//!
//! Every message is a JSON object with a `type`. A parsed message is always valid, so its readers
//! need no checks of their own. The host and the app exchange one object per line.

use ganbaru_atomic_files::fill_random;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt;

#[cfg(test)]
mod tests;

/// The protocol that this build speaks.
pub const PROTOCOL: u32 = 3;
/// Largest message that travels towards the app.
pub const MAX_APP_MESSAGE_BYTES: usize = 4 * 1_024 * 1_024;
/// Largest message that travels towards the extension.
pub const MAX_EXTENSION_MESSAGE_BYTES: usize = 16 * 1_024;

const ID_LENGTHS: std::ops::RangeInclusive<usize> = 2..=64;
const YOUTUBE_VIDEO_ID_LENGTH: usize = 11;
const SPOTIFY_ID_LENGTH: usize = 22;
const SPOTIFY_IMAGE_ID_LENGTH: usize = 40;
const MAX_TEXT_UNITS: usize = 500;
const MAX_VERSION_BYTES: usize = 32;
const MAX_SESSION_BYTES: usize = 128;
const MAX_YOUTUBE_PLAYLIST_ITEMS: usize = 200;
const MAX_SPOTIFY_PLAYLIST_ITEMS: usize = 5_000;
/// Largest integer that JavaScript represents exactly.
const MAX_INTEGER: u64 = (1 << 53) - 1;
const VOLUMES: std::ops::RangeInclusive<f64> = 0.0..=1.0;
const RATES: std::ops::RangeInclusive<f64> = 0.25..=2.0;
const TOKEN_BYTES: usize = 32;

/// Why a message was refused. It never repeats the content, which may hold the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    TooLarge,
    /// The text is not one of the messages that this direction accepts.
    Malformed,
    /// The named field is outside its range.
    OutOfRange(&'static str),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => formatter.write_str("player message exceeds its size limit"),
            Self::Malformed => formatter.write_str("player message has an unknown shape"),
            Self::OutOfRange(field) => write!(formatter, "player message has an invalid {field}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

fn is_identifier(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
}

fn is_spotify_id(value: &str) -> bool {
    value.len() == SPOTIFY_ID_LENGTH && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Declares a text type that only holds valid values.
macro_rules! checked_text {
    ($(#[$documentation:meta])* $name:ident, $valid:expr) => {
        $(#[$documentation])*
        #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = ProtocolError;

            fn try_from(value: String) -> Result<Self, ProtocolError> {
                let valid: fn(&str) -> bool = $valid;
                if valid(&value) {
                    Ok(Self(value))
                } else {
                    Err(ProtocolError::OutOfRange(stringify!($name)))
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

checked_text!(
    /// Identifier of a YouTube video or a Spotify track. The service of its message decides which.
    MediaId,
    |value| ID_LENGTHS.contains(&value.len()) && is_identifier(value)
);
checked_text!(
    /// Identifier of a playlist of the service that its message names.
    PlaylistId,
    |value| ID_LENGTHS.contains(&value.len()) && is_identifier(value)
);
checked_text!(
    /// Identifier of a Spotify cover image.
    ImageId,
    |value| value.len() == SPOTIFY_IMAGE_ID_LENGTH
        && value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
);
checked_text!(
    /// Text that the page shows, such as a title.
    PageText,
    |value| value.encode_utf16().count() <= MAX_TEXT_UNITS
);

/// The music service of a browser tab. Each service has a tab of its own.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Youtube,
    Spotify,
}

impl Service {
    pub const ALL: [Self; 2] = [Self::Youtube, Self::Spotify];

    /// Whether the text can be a song or video identifier of this service.
    pub fn accepts_media(self, id: &str) -> bool {
        match self {
            Self::Youtube => id.len() == YOUTUBE_VIDEO_ID_LENGTH && is_identifier(id),
            Self::Spotify => is_spotify_id(id),
        }
    }

    fn accepts_playlist(self, id: &PlaylistId) -> bool {
        match self {
            Self::Youtube => true,
            Self::Spotify => is_spotify_id(id.as_str()),
        }
    }

    const fn max_playlist_items(self) -> usize {
        match self {
            Self::Youtube => MAX_YOUTUBE_PLAYLIST_ITEMS,
            Self::Spotify => MAX_SPOTIFY_PLAYLIST_ITEMS,
        }
    }
}

/// The secret of one app launch.
#[derive(Clone, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Token(String);

impl Token {
    /// Draws a new secret.
    ///
    /// # Errors
    ///
    /// Returns an error when the secure random generator is unavailable.
    pub fn random() -> std::io::Result<Self> {
        let mut bytes = [0_u8; TOKEN_BYTES];
        fill_random(&mut bytes)?;
        Ok(Self(
            bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
        ))
    }
}

/// Compares in a time that does not depend on where the texts differ.
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        let (left, right) = (self.0.as_bytes(), other.0.as_bytes());
        let difference = left
            .iter()
            .zip(right)
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            });
        left.len() == right.len() && std::hint::black_box(difference) == 0
    }
}

impl Eq for Token {}

impl fmt::Debug for Token {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Token")
    }
}

impl TryFrom<String> for Token {
    type Error = ProtocolError;

    fn try_from(value: String) -> Result<Self, ProtocolError> {
        if value.len() == TOKEN_BYTES * 2 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(Self(value))
        } else {
            Err(ProtocolError::OutOfRange("token"))
        }
    }
}

impl From<Token> for String {
    fn from(value: Token) -> Self {
        value.0
    }
}

/// A message with a fixed direction, and so with a fixed size limit.
pub trait Message: Serialize + DeserializeOwned {
    const MAX_BYTES: usize;

    /// Checks the fields whose type allows more than the protocol does.
    ///
    /// # Errors
    ///
    /// Returns the field that is outside its range.
    fn validate(&self) -> Result<(), ProtocolError>;

    /// Parses one message.
    ///
    /// # Errors
    ///
    /// Returns an error when the message is too large, unknown, or has a field out of range.
    fn parse(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > Self::MAX_BYTES {
            return Err(ProtocolError::TooLarge);
        }
        let message: Self = serde_json::from_slice(bytes).map_err(|_| ProtocolError::Malformed)?;
        message.validate()?;
        Ok(message)
    }

    /// Writes one valid message without a line end.
    ///
    /// # Errors
    ///
    /// Returns an error when the message is too large or has a field out of range.
    fn to_json(&self) -> Result<Vec<u8>, ProtocolError> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|_| ProtocolError::Malformed)?;
        if bytes.len() > Self::MAX_BYTES {
            return Err(ProtocolError::TooLarge);
        }
        Ok(bytes)
    }

    /// Writes one valid message as a line.
    ///
    /// # Errors
    ///
    /// Returns an error when the message is too large or has a field out of range.
    fn to_line(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut line = self.to_json()?;
        line.push(b'\n');
        Ok(line)
    }
}

/// First message of the extension, which turns its messaging host into a relay.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ConnectRequest {
    PlayerConnect {
        protocol: u32,
        extension_version: String,
    },
}

/// First line of the host to the app.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Hello {
    Hello {
        token: Token,
        protocol: u32,
        extension_version: String,
    },
}

/// Answer to a connection request. The host passes on the one of the app.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConnectAnswer {
    Welcome,
    Rejected {
        reason: Rejection,
    },
    /// The app does not listen.
    PlayerUnavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// The extension speaks another protocol.
    Protocol,
    /// Another browser plays.
    Busy,
    Token,
}

/// What the app asks of the extension.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Command {
    Load {
        service: Service,
        session: String,
        generation: u64,
        media_id: MediaId,
        position_ms: u64,
        autoplay: bool,
        volume: f64,
        muted: bool,
        rate: f64,
    },
    Play {
        service: Service,
        session: String,
        generation: u64,
    },
    Pause {
        service: Service,
        session: String,
        generation: u64,
    },
    /// Closes the tab to free its memory.
    Release {
        service: Service,
        session: String,
        generation: u64,
    },
    /// Brings the tab to the front.
    Show {
        service: Service,
        session: String,
        generation: u64,
    },
    Seek {
        service: Service,
        session: String,
        generation: u64,
        position_ms: u64,
    },
    Settings {
        service: Service,
        session: String,
        generation: u64,
        volume: f64,
        muted: bool,
        rate: f64,
    },
    ReadPlaylist {
        service: Service,
        request_id: u64,
        playlist_id: PlaylistId,
    },
    /// Reads the name of one song without playing it.
    ReadSong {
        service: Service,
        request_id: u64,
        media_id: MediaId,
    },
    /// Stops a read and closes its page. The extension sends no answer.
    CancelRead { service: Service, request_id: u64 },
}

/// What the extension tells the app.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Report {
    State {
        service: Service,
        session: String,
        generation: u64,
        sequence: u64,
        media_id: MediaId,
        status: TabStatus,
        position_ms: u64,
        duration_ms: Option<u64>,
        title: Option<PageText>,
        creator: Option<PageText>,
        /// Only Spotify names its covers. YouTube derives them from the video.
        image_id: Option<ImageId>,
        ad: bool,
    },
    /// The tab cannot start until the user acts in it.
    Attention {
        service: Service,
        session: String,
        generation: u64,
        reason: AttentionReason,
    },
    /// The user closed the tab or took it over.
    Closed {
        service: Service,
        session: String,
        generation: u64,
    },
    /// The user started playback in the browser while the app wanted a pause.
    Resumed {
        service: Service,
        session: String,
        generation: u64,
    },
    /// A long read goes on.
    ReadProgress {
        service: Service,
        request_id: u64,
        read: u64,
        /// Unknown until the page has loaded.
        total: Option<u64>,
        /// The page is out of sight, so the read waits.
        hidden: bool,
    },
    Playlist {
        service: Service,
        request_id: u64,
        title: Option<PageText>,
        /// The cover of the playlist itself, which only Spotify names.
        #[serde(default)]
        image_id: Option<ImageId>,
        total: Option<u64>,
        items: Vec<PageItem>,
        /// Why the read ended, from a service whose page is read in steps.
        end: Option<ReadEnd>,
    },
    Song {
        service: Service,
        request_id: u64,
        item: PageItem,
    },
    ReadFailed {
        service: Service,
        request_id: u64,
        reason: ReadFailure,
    },
}

impl Report {
    /// The service whose tab the report is about.
    pub const fn service(&self) -> Service {
        match self {
            Self::State { service, .. }
            | Self::Attention { service, .. }
            | Self::Closed { service, .. }
            | Self::Resumed { service, .. }
            | Self::ReadProgress { service, .. }
            | Self::Playlist { service, .. }
            | Self::Song { service, .. }
            | Self::ReadFailed { service, .. } => *service,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabStatus {
    Loading,
    Ready,
    Playing,
    Paused,
    Ended,
    /// The page asks for a sign-in. That tells about the account of this browser, not the video.
    Refused,
    /// The page itself says that it cannot play the video.
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttentionReason {
    /// The tab was never on screen, so the browser loads no media in it.
    Hidden,
    /// The browser or the page waits for a click.
    Click,
    /// The user has not turned the service on in the extension.
    Access,
}

/// A song or video as a page of its service lists it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageItem {
    pub media_id: MediaId,
    pub title: Option<PageText>,
    pub creator: Option<PageText>,
    pub image_id: Option<ImageId>,
    pub duration_ms: Option<u64>,
}

/// Why a read in steps ended. Every reason but the first one leaves items out.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReadEnd {
    Complete,
    /// The playlist holds more items than one read returns.
    Limit,
    /// The page showed no further items.
    Stalled,
    /// The page stayed out of sight for too long.
    Hidden,
    /// The user closed the page or went on to another one.
    Closed,
    /// The page showed another list, for example because the user searched in it or sorted it.
    Changed,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReadFailure {
    /// The user has not given the extension access to the service.
    Access,
    /// The service plays music now, and reading would interrupt it.
    Busy,
    /// The page asks for a sign-in.
    SignIn,
    NotFound,
    Timeout,
    /// The page stayed out of sight until the read gave up.
    Hidden,
    /// The user closed the page before it showed any item.
    Closed,
    Failed,
}

fn check(valid: bool, field: &'static str) -> Result<(), ProtocolError> {
    if valid {
        Ok(())
    } else {
        Err(ProtocolError::OutOfRange(field))
    }
}

fn check_integer(value: u64, field: &'static str) -> Result<(), ProtocolError> {
    check(value <= MAX_INTEGER, field)
}

fn check_version(value: &str) -> Result<(), ProtocolError> {
    check(
        !value.is_empty()
            && value.len() <= MAX_VERSION_BYTES
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.'),
        "extensionVersion",
    )
}

fn check_selection(session: &str, generation: u64) -> Result<(), ProtocolError> {
    check(
        !session.is_empty() && session.len() <= MAX_SESSION_BYTES && is_identifier(session),
        "session",
    )?;
    check_integer(generation, "generation")
}

fn check_media(service: Service, media_id: &MediaId) -> Result<(), ProtocolError> {
    check(service.accepts_media(media_id.as_str()), "mediaId")
}

fn check_item(service: Service, item: &PageItem) -> Result<(), ProtocolError> {
    check_media(service, &item.media_id)?;
    check_integer(item.duration_ms.unwrap_or(0), "durationMs")
}

fn check_settings(volume: f64, rate: f64) -> Result<(), ProtocolError> {
    check(VOLUMES.contains(&volume), "volume")?;
    check(RATES.contains(&rate), "rate")
}

impl Message for ConnectRequest {
    const MAX_BYTES: usize = MAX_APP_MESSAGE_BYTES;

    fn validate(&self) -> Result<(), ProtocolError> {
        let Self::PlayerConnect {
            extension_version, ..
        } = self;
        check_version(extension_version)
    }
}

impl Message for Hello {
    const MAX_BYTES: usize = 1_024;

    fn validate(&self) -> Result<(), ProtocolError> {
        let Self::Hello {
            extension_version, ..
        } = self;
        check_version(extension_version)
    }
}

impl Message for ConnectAnswer {
    const MAX_BYTES: usize = MAX_EXTENSION_MESSAGE_BYTES;

    fn validate(&self) -> Result<(), ProtocolError> {
        Ok(())
    }
}

impl Message for Command {
    const MAX_BYTES: usize = MAX_EXTENSION_MESSAGE_BYTES;

    fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Self::Load {
                service,
                session,
                generation,
                media_id,
                position_ms,
                volume,
                rate,
                ..
            } => {
                check_selection(session, *generation)?;
                check_media(*service, media_id)?;
                check_integer(*position_ms, "positionMs")?;
                check_settings(*volume, *rate)
            }
            Self::Play {
                session,
                generation,
                ..
            }
            | Self::Pause {
                session,
                generation,
                ..
            }
            | Self::Release {
                session,
                generation,
                ..
            }
            | Self::Show {
                session,
                generation,
                ..
            } => check_selection(session, *generation),
            Self::Seek {
                session,
                generation,
                position_ms,
                ..
            } => {
                check_selection(session, *generation)?;
                check_integer(*position_ms, "positionMs")
            }
            Self::Settings {
                session,
                generation,
                volume,
                rate,
                ..
            } => {
                check_selection(session, *generation)?;
                check_settings(*volume, *rate)
            }
            Self::ReadPlaylist {
                service,
                request_id,
                playlist_id,
            } => {
                check_integer(*request_id, "requestId")?;
                check(service.accepts_playlist(playlist_id), "playlistId")
            }
            Self::ReadSong {
                service,
                request_id,
                media_id,
            } => {
                check_integer(*request_id, "requestId")?;
                check_media(*service, media_id)
            }
            Self::CancelRead { request_id, .. } => check_integer(*request_id, "requestId"),
        }
    }
}

impl Message for Report {
    const MAX_BYTES: usize = MAX_APP_MESSAGE_BYTES;

    fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Self::State {
                service,
                session,
                generation,
                media_id,
                sequence,
                position_ms,
                duration_ms,
                ..
            } => {
                check_selection(session, *generation)?;
                check_media(*service, media_id)?;
                check_integer(*sequence, "sequence")?;
                check_integer(*position_ms, "positionMs")?;
                check_integer(duration_ms.unwrap_or(0), "durationMs")
            }
            Self::Attention {
                session,
                generation,
                ..
            }
            | Self::Closed {
                session,
                generation,
                ..
            }
            | Self::Resumed {
                session,
                generation,
                ..
            } => check_selection(session, *generation),
            Self::ReadProgress {
                request_id,
                read,
                total,
                ..
            } => {
                check_integer(*request_id, "requestId")?;
                check_integer(*read, "read")?;
                check_integer(total.unwrap_or(0), "total")
            }
            Self::Playlist {
                service,
                request_id,
                total,
                items,
                ..
            } => {
                check_integer(*request_id, "requestId")?;
                check_integer(total.unwrap_or(0), "total")?;
                check(items.len() <= service.max_playlist_items(), "items")?;
                items.iter().try_for_each(|item| check_item(*service, item))
            }
            Self::Song {
                service,
                request_id,
                item,
            } => {
                check_integer(*request_id, "requestId")?;
                check_item(*service, item)
            }
            Self::ReadFailed { request_id, .. } => check_integer(*request_id, "requestId"),
        }
    }
}

/// Splits received bytes into lines and never holds more than one message of its direction.
#[derive(Debug)]
pub struct LineBuffer {
    limit: usize,
    pending: Vec<u8>,
}

impl LineBuffer {
    /// Creates a buffer for lines of the given message type.
    pub fn for_message<M: Message>() -> Self {
        Self {
            limit: M::MAX_BYTES,
            pending: Vec::new(),
        }
    }

    /// Adds received bytes. Read the lines before adding more.
    pub fn extend(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
    }

    /// Takes the next complete line without its end.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::TooLarge`] when the next line exceeds the limit, complete or not.
    pub fn next_line(&mut self) -> Result<Option<Vec<u8>>, ProtocolError> {
        let end = self.pending.iter().position(|byte| *byte == b'\n');
        if end.unwrap_or(self.pending.len()) > self.limit {
            return Err(ProtocolError::TooLarge);
        }
        Ok(end.map(|end| {
            let mut line: Vec<u8> = self.pending.drain(..=end).collect();
            line.pop();
            line
        }))
    }
}
