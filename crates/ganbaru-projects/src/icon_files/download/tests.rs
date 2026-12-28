use super::super::tests::png;
use super::*;
use crate::icon_files::PROJECT_ICON_MAX_BYTES;
use std::{collections::VecDeque, sync::Mutex};

struct FakeProjectIconHttpTransport {
    responses: Mutex<VecDeque<Result<ProjectIconHttpHop, String>>>,
    requested_urls: Mutex<Vec<String>>,
    timeouts: Mutex<Vec<Duration>>,
}

impl FakeProjectIconHttpTransport {
    fn new(responses: Vec<Result<ProjectIconHttpHop, String>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            requested_urls: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
        }
    }

    fn request_count(&self) -> usize {
        self.requested_urls.lock().unwrap().len()
    }
}

impl ProjectIconHttpTransport for FakeProjectIconHttpTransport {
    fn fetch<'a>(&'a self, url: Url, timeout: Duration) -> ProjectIconHttpFuture<'a> {
        self.requested_urls.lock().unwrap().push(String::from(url));
        self.timeouts.lock().unwrap().push(timeout);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err("unexpected project icon request".to_string()));
        Box::pin(async move { response })
    }
}

#[test]
fn project_icon_network_policy_rejects_non_public_addresses() {
    for address in [
        "0.0.0.0",
        "10.0.0.1",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.1.1",
        "172.16.0.1",
        "192.0.0.1",
        "192.0.2.1",
        "192.168.0.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "240.0.0.1",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "100::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "3fff::1",
        "fc00::1",
        "fe80::1",
        "ff00::1",
    ] {
        let address = address.parse().unwrap();
        assert!(
            !is_public_project_icon_ip(address),
            "{address} must not be reachable by the downloader",
        );
    }
    for address in ["8.8.8.8", "93.184.216.34", "2001:4860:4860::8888"] {
        let address = address.parse().unwrap();
        assert!(
            is_public_project_icon_ip(address),
            "{address} should be accepted as globally routable",
        );
    }
}

#[test]
fn project_icon_url_policy_rejects_local_and_encoded_host_edges() {
    for url in [
        "http://127.0.0.1/icon.png",
        "http://2130706433/icon.png",
        "http://0177.0.0.1/icon.png",
        "http://0x7f000001/icon.png",
        "http://[::1]/icon.png",
        "http://[::ffff:127.0.0.1]/icon.png",
        "http://user@example.com/icon.png",
        "http://user:secret@example.com/icon.png",
        "http://127.0.0.1%2f@example.com/icon.png",
        "file:///tmp/icon.png",
    ] {
        assert!(
            validate_project_icon_network_url(url).is_err(),
            "{url} must be rejected",
        );
    }
}

#[test]
fn project_icon_dns_policy_rejects_mixed_public_and_private_results() {
    let addresses = vec![
        "93.184.216.34:443".parse().unwrap(),
        "127.0.0.1:443".parse().unwrap(),
    ];
    assert!(validate_project_icon_resolved_addresses(addresses).is_err());
    assert!(
        validate_project_icon_resolved_addresses(vec![
            "93.184.216.34:443".parse().unwrap(),
            "[2001:4860:4860::8888]:443".parse().unwrap(),
        ])
        .is_ok()
    );
}

#[test]
fn project_icon_public_to_private_redirect_is_rejected_before_second_request() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Redirect(
        "http://127.0.0.1/private.png".to_string(),
    ))]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, "project icon URL must use a public host");
    assert_eq!(transport.request_count(), 1);
}

#[test]
fn project_icon_redirect_with_credentials_is_rejected_before_following() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Redirect(
        "https://user:secret@example.net/icon.png".to_string(),
    ))]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, "project icon URL cannot contain credentials");
    assert_eq!(transport.request_count(), 1);
}

#[test]
fn project_icon_redirect_loop_is_rejected_without_repeating_request() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Redirect(
        "/icon.png".to_string(),
    ))]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, "project icon redirect loop detected");
    assert_eq!(transport.request_count(), 1);
}

#[test]
fn project_icon_requests_use_https_for_typed_and_redirected_urls() {
    let expected = png(100, 50);
    let transport = FakeProjectIconHttpTransport::new(vec![
        Ok(ProjectIconHttpHop::Redirect(
            "http://cdn.example.net/icon.png".to_string(),
        )),
        Ok(ProjectIconHttpHop::Image {
            bytes: expected.clone(),
            content_type: Some("image/png".to_string()),
        }),
    ]);
    let actual = block_on(download_project_icon_url_with_transport(
        &transport,
        "http://example.com/icon.png",
    ))
    .unwrap();
    assert_eq!(actual, expected);
    assert_eq!(
        *transport.requested_urls.lock().unwrap(),
        [
            "https://example.com/icon.png",
            "https://cdn.example.net/icon.png"
        ]
    );
}

#[test]
fn project_icon_downgrade_redirect_to_the_same_url_stops_as_a_loop() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Redirect(
        "http://example.com/icon.png".to_string(),
    ))]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, "project icon redirect loop detected");
    assert_eq!(transport.request_count(), 1);
}

#[test]
fn project_icon_urls_refuse_schemes_other_than_https() {
    for url in ["ftp://example.com/icon.png", "file:///tmp/icon.png"] {
        assert_eq!(
            validate_project_icon_network_url(url).unwrap_err(),
            "project icon URL must use https"
        );
    }
}
#[test]
fn project_icon_redirect_count_stays_at_the_existing_limit() {
    let transport = FakeProjectIconHttpTransport::new(
        (1..=5)
            .map(|index| {
                Ok(ProjectIconHttpHop::Redirect(format!(
                    "/redirect-{index}.png"
                )))
            })
            .collect(),
    );
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, "project icon URL exceeded the 4 redirect limit",);
    assert_eq!(transport.request_count(), 5);
}

#[test]
fn oversized_chunked_project_icon_body_is_rejected_while_streaming() {
    let mut bytes = Vec::new();
    let first_chunk = vec![0; PROJECT_ICON_MAX_BYTES];
    append_project_icon_response_chunk(&mut bytes, &first_chunk).unwrap();
    let error = append_project_icon_response_chunk(&mut bytes, &[0]).unwrap_err();
    assert_eq!(error, project_icon_size_limit_error());
    assert_eq!(bytes.len(), PROJECT_ICON_MAX_BYTES);
}

#[test]
fn valid_public_project_icon_response_returns_sniffed_image() {
    let expected = png(100, 50);
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Image {
        bytes: expected.clone(),
        content_type: Some("image/png".to_string()),
    })]);
    let actual = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap();
    assert_eq!(actual, expected);
    assert_eq!(transport.request_count(), 1);
    assert!(
        transport
            .timeouts
            .lock()
            .unwrap()
            .iter()
            .all(|timeout| *timeout <= PROJECT_ICON_DOWNLOAD_TIMEOUT)
    );
}

#[test]
fn successful_non_image_response_is_rejected_after_sniffing() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Image {
        bytes: b"remote secret error body".to_vec(),
        content_type: None,
    })]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(error, project_icon_unsupported_type_error());
    assert!(!error.contains("remote secret error body"));
}

#[test]
fn successful_image_response_rejects_mime_signature_mismatch() {
    let transport = FakeProjectIconHttpTransport::new(vec![Ok(ProjectIconHttpHop::Image {
        bytes: png(100, 50),
        content_type: Some("image/jpeg; charset=binary".to_string()),
    })]);
    let error = block_on(download_project_icon_url_with_transport(
        &transport,
        "https://example.com/icon.png",
    ))
    .unwrap_err();
    assert_eq!(
        error,
        "project icon response MIME type does not match its image contents"
    );
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}
