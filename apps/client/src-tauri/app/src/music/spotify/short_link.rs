//! The address behind a `spotify.link` short link, which the phone app can copy.
//!
//! Spotify answers a short link with a redirect or with a page that redirects by script. Both name the address, so one
//! request is enough and the redirect is never followed.

use ganbaru_music_services::response_body::read_bounded_body;
use reqwest::header::LOCATION;
use reqwest::{Client, Url, redirect::Policy};
use std::sync::OnceLock;
use std::time::Duration;

const SHORT_LINK_ORIGIN: &str = "https://spotify.link/";
const TARGET_HOST: &str = "open.spotify.com";
const TARGET_ORIGIN: &str = "https://open.spotify.com/";
const MAX_CODE_LENGTH: usize = 64;
/// The page takes about 8 KB; larger bodies are refused while streaming.
const MAX_PAGE_BYTES: usize = 256 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();

fn is_short_link_code(value: &str) -> bool {
    (1..=MAX_CODE_LENGTH).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Keeps a page address of the Spotify website, without the parts that identify who shared it.
fn target_address(value: &str) -> Option<String> {
    let mut url = Url::parse(value).ok()?;
    let is_page = url.scheme() == "https"
        && url.host_str() == Some(TARGET_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() != "/";
    if !is_page {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

/// Finds the first page address of the Spotify website in the text of a page.
fn address_in_page(page: &str) -> Option<String> {
    page.match_indices(TARGET_ORIGIN).find_map(|(start, _)| {
        let rest = &page[start..];
        let end = rest
            .find(|character: char| {
                character.is_whitespace() || matches!(character, '"' | '\'' | '<' | '>' | '\\')
            })
            .unwrap_or(rest.len());
        target_address(&rest[..end])
    })
}

async fn request_target(client: &Client, request_url: String) -> Result<Option<String>, String> {
    let response = client
        .get(request_url)
        .send()
        .await
        .map_err(|error| format!("request Spotify short link: {error}"))?;
    if response.status().is_redirection() {
        return Ok(response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(target_address));
    }
    if !response.status().is_success() {
        return Ok(None);
    }
    let body = read_bounded_body(response, MAX_PAGE_BYTES).await;
    Ok(body.and_then(|bytes| address_in_page(&String::from_utf8_lossy(&bytes))))
}

/// The client names no agent, because Spotify then answers with a plain redirect.
fn short_link_client() -> Result<&'static Client, String> {
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .timeout(REQUEST_TIMEOUT)
                .build()
                .map_err(|error| format!("prepare Spotify short link request: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Reads the address on `open.spotify.com` that a short link leads to, or `None` when Spotify names none.
#[tauri::command]
pub async fn music_spotify_short_link(code: String) -> Result<Option<String>, String> {
    if !is_short_link_code(&code) {
        return Err("The Spotify short link is invalid.".to_string());
    }
    request_target(short_link_client()?, format!("{SHORT_LINK_ORIGIN}{code}")).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYLIST: &str = "https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd";

    #[test]
    fn rejects_codes_that_could_change_the_remote_url() {
        assert!(is_short_link_code("hRkBrwub9xb"));
        for code in ["", "../account", "code?next=1", "code#part", "a b"] {
            assert!(!is_short_link_code(code), "{code}");
        }
        assert!(!is_short_link_code(&"a".repeat(MAX_CODE_LENGTH + 1)));
    }

    #[test]
    fn keeps_only_pages_of_the_spotify_website_without_the_sharer() {
        assert_eq!(
            target_address(&format!("{PLAYLIST}?si=abc&_branch_match_id=link-1#part")).as_deref(),
            Some(PLAYLIST)
        );
        for address in [
            "https://open.spotify.com/",
            "http://open.spotify.com/track/7xtG2Kac0KPcd1ThPEGbZw",
            "https://open.spotify.com:8443/track/7xtG2Kac0KPcd1ThPEGbZw",
            "https://person@open.spotify.com/track/7xtG2Kac0KPcd1ThPEGbZw",
            "https://open.spotify.com.example.com/track/7xtG2Kac0KPcd1ThPEGbZw",
            "https://www.spotify.com/us/download/pc",
            "/track/7xtG2Kac0KPcd1ThPEGbZw",
        ] {
            assert_eq!(target_address(address), None, "{address}");
        }
    }

    #[test]
    fn finds_the_address_in_the_page_that_redirects_by_script() {
        let page = r#"<link href="https://open.spotify.com/"><a class="secondary-action"
            href="https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd?si=abc&nd=1">open</a>
            <script>window.top.location = validateProtocol("https://open.spotify.com/track/other")</script>"#;
        assert_eq!(address_in_page(page).as_deref(), Some(PLAYLIST));
        assert_eq!(address_in_page("<title>Spotify</title>"), None);
    }

    /// Serves one response and returns the URL to request.
    async fn serve(head: String, body: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request).await;
            let answer = format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n{body}");
            let _ = stream.write_all(answer.as_bytes()).await;
        });
        format!("http://{address}/code")
    }

    #[tokio::test]
    async fn reads_a_redirect_and_a_page_and_knows_nothing_from_a_refusal() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let link = format!("<a href=\"{PLAYLIST}?si=abc\">");
        for (head, body, expected) in [
            (
                format!("307 Temporary Redirect\r\nLocation: {PLAYLIST}?si=abc"),
                String::new(),
                Some(PLAYLIST),
            ),
            (
                "307 Temporary Redirect\r\nLocation: https://example.com/".to_string(),
                link.clone(),
                None,
            ),
            ("200 OK".to_string(), link.clone(), Some(PLAYLIST)),
            (
                "200 OK".to_string(),
                format!("{}{link}", " ".repeat(MAX_PAGE_BYTES)),
                None,
            ),
            ("404 Not Found".to_string(), link.clone(), None),
        ] {
            let url = serve(head.clone(), body).await;
            let target = request_target(short_link_client().unwrap(), url)
                .await
                .unwrap();
            assert_eq!(target.as_deref(), expected, "{head}");
        }
    }

    #[tokio::test]
    async fn fails_when_spotify_cannot_be_reached() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/code", listener.local_addr().unwrap());
        drop(listener);
        assert!(
            request_target(short_link_client().unwrap(), url)
                .await
                .is_err()
        );
    }
}
