//! Closed, bounded messages of protocol 1.
//!
//! Every message is a JSON object with a `type`. A parsed message is always valid, so its readers
//! need no checks of their own. The host and the app exchange one object per line.

use ganbaru_atomic_files::fill_random;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt;

#[cfg(test)]
mod tests;

/// The protocol that this build speaks.
pub const PROTOCOL: u32 = 1;
/// Largest message that travels towards the app.
pub const MAX_APP_MESSAGE_BYTES: usize = 256 * 1_024;
/// Largest message that travels towards the extension.
pub const MAX_EXTENSION_MESSAGE_BYTES: usize = 16 * 1_024;

const VIDEO_ID_LENGTH: usize = 11;
const PLAYLIST_ID_LENGTHS: std::ops::RangeInclusive<usize> = 2..=64;
const MAX_TEXT_UNITS: usize = 500;
const MAX_VERSION_BYTES: usize = 32;
const MAX_SESSION_BYTES: usize = 128;
const MAX_PLAYLIST_VIDEOS: usize = 200;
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
    /// A YouTube video identifier.
    VideoId,
    |value| value.len() == VIDEO_ID_LENGTH && is_identifier(value)
);
checked_text!(
    /// A YouTube playlist identifier.
    PlaylistId,
    |value| PLAYLIST_ID_LENGTHS.contains(&value.len()) && is_identifier(value)
);
checked_text!(
    /// Text that the page shows, such as a title.
    PageText,
    |value| value.encode_utf16().count() <= MAX_TEXT_UNITS
);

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
        session: String,
        generation: u64,
        video_id: VideoId,
        position_ms: u64,
        autoplay: bool,
        volume: f64,
        muted: bool,
        rate: f64,
    },
    Play {
        session: String,
        generation: u64,
    },
    Pause {
        session: String,
        generation: u64,
    },
    /// Closes the tab to free its memory.
    Release {
        session: String,
        generation: u64,
    },
    /// Brings the tab to the front.
    Show {
        session: String,
        generation: u64,
    },
    Seek {
        session: String,
        generation: u64,
        position_ms: u64,
    },
    Settings {
        session: String,
        generation: u64,
        volume: f64,
        muted: bool,
        rate: f64,
    },
    ReadPlaylist {
        request_id: u64,
        playlist_id: PlaylistId,
    },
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
        session: String,
        generation: u64,
        sequence: u64,
        video_id: VideoId,
        status: TabStatus,
        position_ms: u64,
        duration_ms: Option<u64>,
        title: Option<PageText>,
        channel: Option<PageText>,
        ad: bool,
    },
    /// The tab cannot start until the user acts in it.
    Attention {
        session: String,
        generation: u64,
        reason: AttentionReason,
    },
    /// The user closed the tab or took it over.
    Closed { session: String, generation: u64 },
    /// The user started playback in the browser while the app wanted a pause.
    Resumed { session: String, generation: u64 },
    Playlist {
        request_id: u64,
        title: Option<PageText>,
        total: Option<u64>,
        videos: Vec<PlaylistVideo>,
    },
    PlaylistFailed {
        request_id: u64,
        reason: PlaylistFailure,
    },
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
    /// The user has not turned YouTube on in the extension.
    Access,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaylistVideo {
    pub video_id: VideoId,
    pub title: Option<PageText>,
    pub channel: Option<PageText>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistFailure {
    /// The user has not given the extension access to YouTube.
    Access,
    NotFound,
    Timeout,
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
                session,
                generation,
                position_ms,
                volume,
                rate,
                ..
            } => {
                check_selection(session, *generation)?;
                check_integer(*position_ms, "positionMs")?;
                check_settings(*volume, *rate)
            }
            Self::Play {
                session,
                generation,
            }
            | Self::Pause {
                session,
                generation,
            }
            | Self::Release {
                session,
                generation,
            }
            | Self::Show {
                session,
                generation,
            } => check_selection(session, *generation),
            Self::Seek {
                session,
                generation,
                position_ms,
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
            Self::ReadPlaylist { request_id, .. } => check_integer(*request_id, "requestId"),
        }
    }
}

impl Message for Report {
    const MAX_BYTES: usize = MAX_APP_MESSAGE_BYTES;

    fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Self::State {
                session,
                generation,
                sequence,
                position_ms,
                duration_ms,
                ..
            } => {
                check_selection(session, *generation)?;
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
            }
            | Self::Resumed {
                session,
                generation,
            } => check_selection(session, *generation),
            Self::Playlist {
                request_id,
                total,
                videos,
                ..
            } => {
                check_integer(*request_id, "requestId")?;
                check_integer(total.unwrap_or(0), "total")?;
                check(videos.len() <= MAX_PLAYLIST_VIDEOS, "videos")?;
                videos.iter().try_for_each(|video| {
                    check_integer(video.duration_ms.unwrap_or(0), "durationMs")
                })
            }
            Self::PlaylistFailed { request_id, .. } => check_integer(*request_id, "requestId"),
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
