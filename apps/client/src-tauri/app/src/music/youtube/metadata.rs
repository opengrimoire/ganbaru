use reqwest::{Client, Response, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;

const YOUTUBE_OEMBED_ENDPOINT: &str = "https://www.youtube.com/oembed";
const MAX_METADATA_VIDEOS: usize = 250;
const MAX_CONCURRENT_REQUESTS: usize = 12;
/// oEmbed documents are a few hundred bytes; larger bodies are refused while streaming.
const MAX_OEMBED_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const METADATA_BATCH_TIMEOUT: Duration = Duration::from_secs(12);

static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
/// Bounds oEmbed requests across concurrent metadata commands and thumbnail lookups.
static OEMBED_REQUEST_LIMIT: Semaphore = Semaphore::const_new(MAX_CONCURRENT_REQUESTS);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicYouTubeMetadataRequest {
    pub playlist_id: Option<String>,
    pub video_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicYouTubeMetadataItem {
    pub video_id: Option<String>,
    pub title: String,
    pub channel: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicYouTubeMetadataResponse {
    pub playlist: Option<MusicYouTubeMetadataItem>,
    pub videos: Vec<MusicYouTubeMetadataItem>,
    /// Requested videos that do not exist, were removed, or are private.
    pub missing_video_ids: Vec<String>,
    /// Requested videos whose owner blocks embedding. They still play on their own page.
    pub restricted_video_ids: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Deserialize)]
struct YouTubeOEmbedDocument {
    title: String,
    author_name: String,
    thumbnail_url: Option<String>,
}

/// What one oEmbed request says about a source.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OembedOutcome<T> {
    Found(T),
    Missing,
    Restricted,
    /// The request gave no usable answer, so nothing is known about the source.
    Unknown,
}

impl<T> OembedOutcome<T> {
    fn found(self) -> Option<T> {
        match self {
            Self::Found(value) => Some(value),
            Self::Missing | Self::Restricted | Self::Unknown => None,
        }
    }

    fn map<U>(self, convert: impl FnOnce(T) -> U) -> OembedOutcome<U> {
        match self {
            Self::Found(value) => OembedOutcome::Found(convert(value)),
            Self::Missing => OembedOutcome::Missing,
            Self::Restricted => OembedOutcome::Restricted,
            Self::Unknown => OembedOutcome::Unknown,
        }
    }
}

/// Classifies a response status. `None` means that the body holds the answer.
fn refusal<T>(status: StatusCode) -> Option<OembedOutcome<T>> {
    match status {
        status if status.is_success() => None,
        StatusCode::UNAUTHORIZED => Some(OembedOutcome::Restricted),
        StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
            Some(OembedOutcome::Missing)
        }
        _ => Some(OembedOutcome::Unknown),
    }
}

fn is_valid_youtube_id(value: &str, minimum_length: usize, maximum_length: usize) -> bool {
    (minimum_length..=maximum_length).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn validate_request(request: &MusicYouTubeMetadataRequest) -> Result<(), String> {
    if request.video_ids.len() > 5_000 {
        return Err("A YouTube metadata request cannot contain more than 5000 videos.".to_string());
    }
    if request
        .playlist_id
        .as_deref()
        .is_some_and(|value| !is_valid_youtube_id(value, 6, 100))
    {
        return Err("The YouTube playlist id is invalid.".to_string());
    }
    if request
        .video_ids
        .iter()
        .any(|value| !is_valid_youtube_id(value, 6, 64))
    {
        return Err("A YouTube video id is invalid.".to_string());
    }
    Ok(())
}

async fn fetch_oembed(client: &Client, source_url: &str) -> OembedOutcome<YouTubeOEmbedDocument> {
    let request_url = format!(
        "{YOUTUBE_OEMBED_ENDPOINT}?url={}&format=json",
        percent_encode_query_value(source_url)
    );
    let Ok(_permit) = OEMBED_REQUEST_LIMIT.acquire().await else {
        return OembedOutcome::Unknown;
    };
    request_oembed(client, request_url).await
}

async fn request_oembed(
    client: &Client,
    request_url: String,
) -> OembedOutcome<YouTubeOEmbedDocument> {
    let Ok(response) = client.get(request_url).send().await else {
        return OembedOutcome::Unknown;
    };
    if let Some(refusal) = refusal(response.status()) {
        return refusal;
    }
    read_bounded_body(response, MAX_OEMBED_BYTES)
        .await
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .map_or(OembedOutcome::Unknown, OembedOutcome::Found)
}

/// Reads a response body chunk by chunk, abandoning it as soon as it exceeds `limit` bytes.
async fn read_bounded_body(mut response: Response, limit: usize) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

/// Reads the thumbnail URL supplied by YouTube for a validated video ID.
pub(super) async fn fetch_video_thumbnail_url(client: &Client, video_id: &str) -> Option<String> {
    let source_url = format!("https://www.youtube.com/watch?v={video_id}");
    fetch_oembed(client, &source_url)
        .await
        .found()?
        .thumbnail_url
}

fn percent_encode_query_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

async fn fetch_playlist(
    client: &Client,
    playlist_id: Option<&str>,
) -> Option<MusicYouTubeMetadataItem> {
    let playlist_id = playlist_id?;
    let source_url = format!("https://www.youtube.com/playlist?list={playlist_id}");
    let document = fetch_oembed(client, &source_url).await.found()?;
    Some(MusicYouTubeMetadataItem {
        video_id: None,
        title: document.title,
        channel: document.author_name,
    })
}

/// Asks about every video and returns the outcomes in request order.
async fn fetch_videos(
    client: &Client,
    video_ids: &[String],
) -> Vec<OembedOutcome<MusicYouTubeMetadataItem>> {
    let mut next_index = 0;
    let mut tasks = JoinSet::new();
    let mut resolved = vec![OembedOutcome::Unknown; video_ids.len()];
    let deadline = Instant::now() + METADATA_BATCH_TIMEOUT;

    while next_index < video_ids.len() && tasks.len() < MAX_CONCURRENT_REQUESTS {
        spawn_video_request(
            &mut tasks,
            client.clone(),
            next_index,
            video_ids[next_index].clone(),
        );
        next_index += 1;
    }

    while !tasks.is_empty() {
        let result = tokio::select! {
            result = tasks.join_next() => result,
            () = tokio::time::sleep_until(deadline) => {
                tasks.abort_all();
                break;
            }
        };
        if let Some(Ok((index, outcome))) = result {
            resolved[index] = outcome;
        }
        if next_index < video_ids.len() {
            spawn_video_request(
                &mut tasks,
                client.clone(),
                next_index,
                video_ids[next_index].clone(),
            );
            next_index += 1;
        }
    }

    resolved
}

fn spawn_video_request(
    tasks: &mut JoinSet<(usize, OembedOutcome<MusicYouTubeMetadataItem>)>,
    client: Client,
    index: usize,
    video_id: String,
) {
    tasks.spawn(async move {
        let source_url = format!("https://www.youtube.com/watch?v={video_id}");
        let outcome =
            fetch_oembed(&client, &source_url)
                .await
                .map(|document| MusicYouTubeMetadataItem {
                    video_id: Some(video_id),
                    title: document.title,
                    channel: document.author_name,
                });
        (index, outcome)
    });
}

fn metadata_client() -> Result<&'static Client, String> {
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .timeout(REQUEST_TIMEOUT)
                .user_agent("Ganbaru/0.1 YouTube metadata preview")
                .build()
                .map_err(|error| format!("Could not prepare the YouTube metadata request: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[tauri::command]
pub async fn music_youtube_metadata(
    request: MusicYouTubeMetadataRequest,
) -> Result<MusicYouTubeMetadataResponse, String> {
    validate_request(&request)?;
    let client = metadata_client()?;
    let truncated = request.video_ids.len() > MAX_METADATA_VIDEOS;
    let video_ids = request
        .video_ids
        .iter()
        .take(MAX_METADATA_VIDEOS)
        .cloned()
        .collect::<Vec<_>>();
    let (playlist, outcomes) = tokio::join!(
        fetch_playlist(client, request.playlist_id.as_deref()),
        fetch_videos(client, &video_ids),
    );
    Ok(response(playlist, video_ids, outcomes, truncated))
}

fn response(
    playlist: Option<MusicYouTubeMetadataItem>,
    video_ids: Vec<String>,
    outcomes: Vec<OembedOutcome<MusicYouTubeMetadataItem>>,
    truncated: bool,
) -> MusicYouTubeMetadataResponse {
    let mut response = MusicYouTubeMetadataResponse {
        playlist,
        videos: Vec::new(),
        missing_video_ids: Vec::new(),
        restricted_video_ids: Vec::new(),
        truncated,
    };
    for (video_id, outcome) in video_ids.into_iter().zip(outcomes) {
        match outcome {
            OembedOutcome::Found(item) => response.videos.push(item),
            OembedOutcome::Missing => response.missing_video_ids.push(video_id),
            OembedOutcome::Restricted => response.restricted_video_ids.push(video_id),
            OembedOutcome::Unknown => {}
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_bounded_youtube_identifiers() {
        assert!(
            validate_request(&MusicYouTubeMetadataRequest {
                playlist_id: Some("PLdR7m7PFLzQ5uOyE0psTM3pCleLxeKaCj".to_string()),
                video_ids: vec!["01L4CFQdrWA".to_string()],
            })
            .is_ok()
        );
    }

    #[test]
    fn rejects_identifiers_that_could_change_the_remote_url() {
        assert!(
            validate_request(&MusicYouTubeMetadataRequest {
                playlist_id: Some("playlist&format=xml".to_string()),
                video_ids: vec!["01L4CFQdrWA".to_string()],
            })
            .is_err()
        );
        assert!(
            validate_request(&MusicYouTubeMetadataRequest {
                playlist_id: None,
                video_ids: vec!["../../account".to_string()],
            })
            .is_err()
        );
    }

    #[test]
    fn only_a_definite_refusal_names_a_video_missing_or_restricted() {
        let classify = |status: u16| refusal::<()>(StatusCode::from_u16(status).unwrap());
        assert_eq!(classify(200), None);
        assert_eq!(classify(401), Some(OembedOutcome::Restricted));
        for status in [400, 403, 404] {
            assert_eq!(classify(status), Some(OembedOutcome::Missing));
        }
        for status in [302, 408, 429, 500, 503] {
            assert_eq!(classify(status), Some(OembedOutcome::Unknown));
        }
    }

    #[test]
    fn a_response_lists_each_outcome_in_request_order() {
        let ids = ["first", "second", "third", "fourth", "fifth"];
        let response = response(
            None,
            ids.map(str::to_string).to_vec(),
            vec![
                OembedOutcome::Missing,
                OembedOutcome::Restricted,
                OembedOutcome::Found(MusicYouTubeMetadataItem {
                    video_id: Some("third".to_string()),
                    title: "Song".to_string(),
                    channel: "Channel".to_string(),
                }),
                OembedOutcome::Unknown,
                OembedOutcome::Missing,
            ],
            false,
        );
        let value = serde_json::to_value(response).unwrap();
        assert_eq!(
            value["missingVideoIds"],
            serde_json::json!(["first", "fifth"])
        );
        assert_eq!(value["restrictedVideoIds"], serde_json::json!(["second"]));
        assert_eq!(value["videos"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn served_refusals_and_broken_documents_are_told_apart() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::new();
        for (status, body, expected) in [
            (
                "401 Unauthorized",
                &b"Unauthorized"[..],
                OembedOutcome::Restricted,
            ),
            ("400 Bad Request", b"Bad Request", OembedOutcome::Missing),
            ("200 OK", b"not json", OembedOutcome::Unknown),
        ] {
            let url = serve_status(status, body, false).await;
            let outcome = request_oembed(&client, url).await.map(|_| ());
            assert_eq!(outcome, expected, "{status}");
        }
    }

    /// Serves one response whose body is `body_prefix` followed by an endless stream when
    /// `endless` is set, and returns the URL to request.
    async fn serve_once(body_prefix: &'static [u8], endless: bool) -> String {
        serve_status("200 OK", body_prefix, endless).await
    }

    async fn serve_status(
        status: &'static str,
        body_prefix: &'static [u8],
        endless: bool,
    ) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request).await;
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n"
            );
            if stream.write_all(head.as_bytes()).await.is_err()
                || stream.write_all(body_prefix).await.is_err()
            {
                return;
            }
            let filler = [b' '; 16 * 1024];
            while endless && stream.write_all(&filler).await.is_ok() {}
        });
        format!("http://{address}/oembed")
    }

    async fn read_from(url: String) -> Option<Vec<u8>> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let response = Client::new().get(url).send().await.unwrap();
        tokio::time::timeout(
            Duration::from_secs(10),
            read_bounded_body(response, MAX_OEMBED_BYTES),
        )
        .await
        .expect("an oversized body is abandoned instead of buffered")
    }

    #[tokio::test]
    async fn oembed_body_without_length_is_abandoned_at_the_cap() {
        let url = serve_once(b"{\"title\":\"", true).await;
        assert!(read_from(url).await.is_none());
    }

    #[tokio::test]
    async fn oembed_body_within_the_cap_is_read_whole() {
        let document = br#"{"title":"Song","author_name":"Channel"}"#;
        let url = serve_once(document, false).await;
        assert_eq!(read_from(url).await.as_deref(), Some(&document[..]));
    }

    #[test]
    fn oembed_source_url_is_encoded_as_one_query_value() {
        assert_eq!(
            percent_encode_query_value("https://www.youtube.com/watch?v=01L4CFQdrWA"),
            "https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D01L4CFQdrWA"
        );
    }
}
