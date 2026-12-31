//! Reading of YouTube and Spotify links, typed by a person or listed in an M3U8 file.
//!
//! This is the only place that knows which addresses the services use. Reading a link never uses
//! the network: a `spotify.link` address gives its code, and the caller asks Spotify where it leads.

use ganbaru_sync::domains::music::is_spotify_id;
use serde::Serialize;
use url::Url;

const YOUTUBE_SHORT_HOSTS: [&str; 2] = ["youtu.be", "www.youtu.be"];
const YOUTUBE_HOSTS: [&str; 6] = [
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
];
const SPOTIFY_HOSTS: [&str; 3] = ["open.spotify.com", "spotify.com", "www.spotify.com"];
const SPOTIFY_SCHEME: &str = "spotify";
const SPOTIFY_SHORT_LINK_HOST: &str = "spotify.link";

const VIDEO_ID_CHARS: std::ops::RangeInclusive<usize> = 6..=64;
const PLAYLIST_ID_CHARS: std::ops::RangeInclusive<usize> = 2..=100;
const SHORT_LINK_CODE_CHARS: std::ops::RangeInclusive<usize> = 1..=64;
/// The longest time a link can state, which JavaScript still reads as a whole number.
const MAX_TIMESTAMP_MS: f64 = 9_007_199_254_740_991.0;

/// What a link to an online service leads to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum MusicLinkSource {
    #[serde(rename = "youtube-video")]
    YouTubeVideo {
        video_id: String,
        start_ms: Option<i64>,
        end_ms: Option<i64>,
    },
    /// A playlist, with the video that the link opens it at.
    #[serde(rename = "youtube-playlist")]
    YouTubePlaylist {
        playlist_id: String,
        video_id: Option<String>,
        start_ms: Option<i64>,
        end_ms: Option<i64>,
    },
    SpotifyTrack {
        track_id: String,
    },
    SpotifyPlaylist {
        playlist_id: String,
    },
    /// A `spotify.link` address, which can lead to a song, a playlist, or neither.
    SpotifyShortLink {
        code: String,
    },
}

/// Why a link leads to nothing that the library takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MusicLinkError {
    /// The text is not a link of YouTube or Spotify.
    Unsupported,
    InvalidYoutubePlaylist,
    InvalidYoutubeVideo,
    MissingYoutubeId,
    UnsupportedSpotifyLink,
}

/// The answer to one typed link: exactly one of the two fields has a value.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MusicLinkReading {
    pub source: Option<MusicLinkSource>,
    pub error: Option<MusicLinkError>,
}

impl From<Result<MusicLinkSource, MusicLinkError>> for MusicLinkReading {
    fn from(result: Result<MusicLinkSource, MusicLinkError>) -> Self {
        match result {
            Ok(source) => Self {
                source: Some(source),
                error: None,
            },
            Err(error) => Self {
                source: None,
                error: Some(error),
            },
        }
    }
}

/// One song or video that can play.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LinkedMedia {
    YouTubeVideo(String),
    SpotifyTrack(String),
}

/// Reads a typed link. A link can leave out `https://`.
pub fn read_music_link(input: &str) -> Result<MusicLinkSource, MusicLinkError> {
    let url = parse_address(input).ok_or(MusicLinkError::Unsupported)?;
    match LinkService::of(&url).ok_or(MusicLinkError::Unsupported)? {
        LinkService::YouTube => read_youtube(&url),
        LinkService::Spotify => spotify_source(&url).ok_or(MusicLinkError::UnsupportedSpotifyLink),
        LinkService::SpotifyShortLink => short_link_code(&url)
            .map(|code| MusicLinkSource::SpotifyShortLink { code })
            .ok_or(MusicLinkError::UnsupportedSpotifyLink),
    }
}

/// The song or video that a playlist file line names. A video opened inside a list is that video,
/// since the line stands for one entry.
pub(crate) fn linked_media(input: &str) -> Option<LinkedMedia> {
    let url = parse_address(input)?;
    match LinkService::of(&url)? {
        LinkService::YouTube => youtube_video_id(&url)
            .filter(|id| is_link_id(id, VIDEO_ID_CHARS))
            .map(LinkedMedia::YouTubeVideo),
        LinkService::Spotify => match spotify_source(&url)? {
            MusicLinkSource::SpotifyTrack { track_id } => Some(LinkedMedia::SpotifyTrack(track_id)),
            _ => None,
        },
        LinkService::SpotifyShortLink => None,
    }
}

enum LinkService {
    YouTube,
    Spotify,
    SpotifyShortLink,
}

impl LinkService {
    fn of(url: &Url) -> Option<Self> {
        if url.scheme() == SPOTIFY_SCHEME {
            return Some(Self::Spotify);
        }
        let host = lowercase_host(url)?;
        let host = host.as_str();
        if YOUTUBE_HOSTS.contains(&host) || YOUTUBE_SHORT_HOSTS.contains(&host) {
            Some(Self::YouTube)
        } else if SPOTIFY_HOSTS.contains(&host) {
            Some(Self::Spotify)
        } else {
            (host == SPOTIFY_SHORT_LINK_HOST).then_some(Self::SpotifyShortLink)
        }
    }
}

/// Parses an address, and reads one without a scheme as a web address. A path is never an address.
fn parse_address(input: &str) -> Option<Url> {
    let trimmed = input.trim();
    match Url::parse(trimmed) {
        Ok(url) => Some(url),
        Err(url::ParseError::RelativeUrlWithoutBase) if !trimmed.starts_with(['/', '\\']) => {
            Url::parse(&format!("https://{trimmed}")).ok()
        }
        Err(_) => None,
    }
}

fn lowercase_host(url: &Url) -> Option<String> {
    url.host_str().map(str::to_ascii_lowercase)
}

fn read_youtube(url: &Url) -> Result<MusicLinkSource, MusicLinkError> {
    let video_id = youtube_video_id(url);
    // A song copied while its radio plays names the radio too, and only the song was meant.
    let playlist_id = query_value(url, "list")
        .filter(|id| !id.is_empty() && !(video_id.is_some() && is_automatic_list(id)));
    if playlist_id
        .as_deref()
        .is_some_and(|id| !is_link_id(id, PLAYLIST_ID_CHARS))
    {
        return Err(MusicLinkError::InvalidYoutubePlaylist);
    }
    if video_id
        .as_deref()
        .is_some_and(|id| !is_link_id(id, VIDEO_ID_CHARS))
    {
        return Err(MusicLinkError::InvalidYoutubeVideo);
    }
    let start_ms = first_query_value(url, &["start", "t", "time_continue"])
        .and_then(|value| timestamp_ms(&value));
    let end_ms =
        first_query_value(url, &["end", "end_seconds"]).and_then(|value| timestamp_ms(&value));
    match (playlist_id, video_id) {
        (Some(playlist_id), video_id) => Ok(MusicLinkSource::YouTubePlaylist {
            playlist_id,
            video_id,
            start_ms,
            end_ms,
        }),
        (None, Some(video_id)) => Ok(MusicLinkSource::YouTubeVideo {
            video_id,
            start_ms,
            end_ms,
        }),
        (None, None) => Err(MusicLinkError::MissingYoutubeId),
    }
}

/// The text in the place of the video id, which can still have a wrong shape.
fn youtube_video_id(url: &Url) -> Option<String> {
    let mut segments = url.path().split('/').filter(|segment| !segment.is_empty());
    if YOUTUBE_SHORT_HOSTS.contains(&lowercase_host(url)?.as_str()) {
        return segments.next().map(str::to_string);
    }
    if url.path() == "/watch" {
        return query_value(url, "v").filter(|id| !id.is_empty());
    }
    matches!(segments.next()?, "embed" | "shorts" | "live")
        .then(|| segments.next().map(str::to_string))
        .flatten()
}

/// Whether YouTube makes up this list around one video, such as `RDMM` and `RDAMVM` followed by its
/// id. Such a list has no page to read. `RDCLAK` lists are real playlists of YouTube Music.
fn is_automatic_list(list_id: &str) -> bool {
    list_id.starts_with("RD") && !list_id.starts_with("RDCLAK")
}

/// Reads a Spotify link or URI. A link can start with a language segment and both forms can name
/// the playlist owner, so the kind and the id are the last two parts.
fn spotify_source(url: &Url) -> Option<MusicLinkSource> {
    let separator = if url.scheme() == SPOTIFY_SCHEME {
        ':'
    } else {
        '/'
    };
    let mut parts = url.path().rsplit(separator).filter(|part| !part.is_empty());
    let id = parts.next().filter(|id| is_spotify_id(id))?.to_string();
    match parts.next()? {
        "track" => Some(MusicLinkSource::SpotifyTrack { track_id: id }),
        "playlist" => Some(MusicLinkSource::SpotifyPlaylist { playlist_id: id }),
        _ => None,
    }
}

fn short_link_code(url: &Url) -> Option<String> {
    let path = url.path().strip_prefix('/')?;
    let code = path.strip_suffix('/').unwrap_or(path);
    is_link_id(code, SHORT_LINK_CODE_CHARS).then(|| code.to_string())
}

fn is_link_id(value: &str, chars: std::ops::RangeInclusive<usize>) -> bool {
    chars.contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn query_value(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn first_query_value(url: &Url, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| query_value(url, name))
}

/// Reads a time as seconds (`90`), as `mm:ss` or `hh:mm:ss`, or as units (`1h2m3s`).
fn timestamp_ms(value: &str) -> Option<i64> {
    let text = value.trim().to_ascii_lowercase();
    let seconds = decimal(&text)
        .or_else(|| colon_seconds(&text))
        .or_else(|| unit_seconds(&text))?;
    let milliseconds = (seconds * 1_000.0).round();
    (milliseconds <= MAX_TIMESTAMP_MS).then_some(milliseconds as i64)
}

/// Reads digits with an optional fraction, without a sign or an exponent.
fn decimal(value: &str) -> Option<f64> {
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let valid = match value.split_once('.') {
        Some((whole, fraction)) => is_digits(whole) && is_digits(fraction),
        None => is_digits(value),
    };
    valid.then(|| value.parse().ok()).flatten()
}

fn colon_seconds(value: &str) -> Option<f64> {
    let parts = value.split(':').map(decimal).collect::<Option<Vec<_>>>()?;
    match parts[..] {
        [minutes, seconds] => Some(minutes * 60.0 + seconds),
        [hours, minutes, seconds] => Some(hours * 3_600.0 + minutes * 60.0 + seconds),
        _ => None,
    }
}

fn unit_seconds(value: &str) -> Option<f64> {
    let mut words = value.split_whitespace().peekable();
    words.peek()?;
    let mut total = 0.0;
    for mut rest in words {
        while !rest.is_empty() {
            let unit = rest.find(['h', 'm', 's'])?;
            let factor = match rest.as_bytes()[unit] {
                b'h' => 3_600.0,
                b'm' => 60.0,
                _ => 1.0,
            };
            total += decimal(&rest[..unit])? * factor;
            rest = &rest[unit + 1..];
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests;
