use reqwest::{Client, Response, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

const YOUTUBE_OEMBED_ENDPOINT: &str = "https://www.youtube.com/oembed";
/// oEmbed documents are a few hundred bytes; larger bodies are refused while streaming.
const MAX_OEMBED_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();

/// What YouTube's keyless oEmbed endpoint says about one video.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum MusicYouTubeVideoMetadata {
    Found {
        title: String,
        channel: String,
    },
    /// The video does not exist, was removed, or is private.
    Missing,
    /// The owner blocks embedding, so oEmbed gives no details. The video still plays in its tab.
    Restricted,
    /// The request gave no usable answer, so nothing is known about the video.
    Unknown,
}

#[derive(Debug, Deserialize)]
struct YouTubeOEmbedDocument {
    title: String,
    author_name: String,
}

/// Classifies a response status. `None` means that the body holds the answer.
fn refusal(status: StatusCode) -> Option<MusicYouTubeVideoMetadata> {
    match status {
        status if status.is_success() => None,
        StatusCode::UNAUTHORIZED => Some(MusicYouTubeVideoMetadata::Restricted),
        StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
            Some(MusicYouTubeVideoMetadata::Missing)
        }
        _ => Some(MusicYouTubeVideoMetadata::Unknown),
    }
}

fn is_valid_video_id(value: &str) -> bool {
    (6..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

async fn request_oembed(client: &Client, request_url: String) -> MusicYouTubeVideoMetadata {
    let Ok(response) = client.get(request_url).send().await else {
        return MusicYouTubeVideoMetadata::Unknown;
    };
    if let Some(refusal) = refusal(response.status()) {
        return refusal;
    }
    read_bounded_body(response, MAX_OEMBED_BYTES)
        .await
        .and_then(|bytes| serde_json::from_slice::<YouTubeOEmbedDocument>(&bytes).ok())
        .map_or(MusicYouTubeVideoMetadata::Unknown, |document| {
            MusicYouTubeVideoMetadata::Found {
                title: document.title,
                channel: document.author_name,
            }
        })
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

/// Reads the public title and channel of one video.
#[tauri::command]
pub async fn music_youtube_metadata(video_id: String) -> Result<MusicYouTubeVideoMetadata, String> {
    if !is_valid_video_id(&video_id) {
        return Err("The YouTube video id is invalid.".to_string());
    }
    let source_url = format!("https://www.youtube.com/watch?v={video_id}");
    let request_url = format!(
        "{YOUTUBE_OEMBED_ENDPOINT}?url={}&format=json",
        percent_encode_query_value(&source_url)
    );
    Ok(request_oembed(metadata_client()?, request_url).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_identifiers_that_could_change_the_remote_url() {
        assert!(is_valid_video_id("01L4CFQdrWA"));
        for id in ["../../account", "video&format=xml", "short"] {
            assert!(!is_valid_video_id(id), "{id}");
        }
        assert!(!is_valid_video_id(&"a".repeat(65)));
    }

    #[test]
    fn only_a_definite_refusal_names_a_video_missing_or_restricted() {
        let classify = |status: u16| refusal(StatusCode::from_u16(status).unwrap());
        assert_eq!(classify(200), None);
        assert_eq!(classify(401), Some(MusicYouTubeVideoMetadata::Restricted));
        for status in [400, 403, 404] {
            assert_eq!(classify(status), Some(MusicYouTubeVideoMetadata::Missing));
        }
        for status in [302, 408, 429, 500, 503] {
            assert_eq!(classify(status), Some(MusicYouTubeVideoMetadata::Unknown));
        }
    }

    #[test]
    fn answers_name_their_status_for_the_frontend() {
        let found = MusicYouTubeVideoMetadata::Found {
            title: "Song".to_string(),
            channel: "Channel".to_string(),
        };
        assert_eq!(
            serde_json::to_value(found).unwrap(),
            serde_json::json!({ "status": "found", "title": "Song", "channel": "Channel" })
        );
        assert_eq!(
            serde_json::to_value(MusicYouTubeVideoMetadata::Restricted).unwrap(),
            serde_json::json!({ "status": "restricted" })
        );
    }

    #[tokio::test]
    async fn served_refusals_and_documents_are_told_apart() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::new();
        for (status, body, expected) in [
            (
                "401 Unauthorized",
                &b"Unauthorized"[..],
                MusicYouTubeVideoMetadata::Restricted,
            ),
            (
                "400 Bad Request",
                b"Bad Request",
                MusicYouTubeVideoMetadata::Missing,
            ),
            ("200 OK", b"not json", MusicYouTubeVideoMetadata::Unknown),
            (
                "200 OK",
                br#"{"title":"Song","author_name":"Channel"}"#,
                MusicYouTubeVideoMetadata::Found {
                    title: "Song".to_string(),
                    channel: "Channel".to_string(),
                },
            ),
        ] {
            let url = serve_status(status, body, false).await;
            let outcome = request_oembed(&client, url).await;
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
