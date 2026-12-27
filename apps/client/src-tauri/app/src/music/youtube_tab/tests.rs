use super::link::{PageRead, ReadProgress};
use super::*;
use ganbaru_youtube_tab::{
    endpoint::ENDPOINT_FILE,
    protocol::{
        Command, ConnectAnswer, Hello, Message, PROTOCOL, PageItem, PageText, ReadFailure,
        Rejection, Report, Token,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
};

const TEST_LIMIT: Duration = Duration::from_secs(10);
const SHORT_WAIT: Duration = Duration::from_millis(50);

/// The app side of the endpoint, with its own configuration directory.
pub(crate) struct TestEndpoint {
    pub tab: YoutubeTab,
    pub events: mpsc::Receiver<LinkEvent>,
}

impl TestEndpoint {
    pub(crate) fn open() -> Self {
        let endpoint = Self::closed();
        endpoint.listen();
        endpoint
    }

    fn closed() -> Self {
        let name = String::from(Token::random().unwrap());
        let directory = std::env::temp_dir().join(format!("ganbaru-youtube-tab-app-{name}"));
        std::fs::create_dir(&directory).unwrap();
        let (tab, events) = YoutubeTab::new(directory);
        Self { tab, events }
    }

    fn listen(&self) {
        self.tab
            .open(&tokio::runtime::Handle::current(), || None)
            .unwrap();
    }

    pub(crate) fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.tab.hub)
    }

    pub(crate) async fn event(&mut self) -> LinkEvent {
        timeout(TEST_LIMIT, self.events.recv())
            .await
            .unwrap()
            .unwrap()
    }

    fn has_file(&self) -> bool {
        self.tab.config_dir.join(ENDPOINT_FILE).exists()
    }

    fn endpoint(&self) -> Endpoint {
        Endpoint::read(&self.tab.config_dir).unwrap()
    }

    async fn try_connect(&self, token: Token, protocol: u32) -> (FakeBrowser, ConnectAnswer) {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.endpoint().port.get()))
            .await
            .unwrap();
        let (reader, writer) = stream.into_split();
        let mut browser = FakeBrowser {
            reader: BufReader::new(reader),
            writer,
        };
        browser
            .write(&Hello::Hello {
                token,
                protocol,
                extension_version: "1.0.0".to_string(),
            })
            .await;
        let answer = ConnectAnswer::parse(&browser.line().await.unwrap()).unwrap();
        (browser, answer)
    }

    /// Connects the way the messaging host does, from what the endpoint file says.
    pub(crate) async fn connect(&self) -> FakeBrowser {
        let (browser, answer) = self.try_connect(self.endpoint().token, PROTOCOL).await;
        assert_eq!(answer, ConnectAnswer::Welcome);
        browser
    }
}

impl Drop for TestEndpoint {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tab.config_dir);
    }
}

/// The browser side of the socket.
pub(crate) struct FakeBrowser {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
}

impl FakeBrowser {
    async fn write(&mut self, message: &impl Message) {
        self.writer
            .write_all(&message.to_line().unwrap())
            .await
            .unwrap();
    }

    pub(crate) async fn report(&mut self, report: Report) {
        self.write(&report).await;
    }

    /// Returns the next line, or `None` when the app closed the connection.
    async fn line(&mut self) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        timeout(TEST_LIMIT, self.reader.read_until(b'\n', &mut line))
            .await
            .unwrap()
            .ok()?;
        (line.pop() == Some(b'\n')).then_some(line)
    }

    pub(crate) async fn command(&mut self) -> Option<Command> {
        let line = self.line().await?;
        Some(Command::parse(&line).unwrap())
    }
}

fn media(id: &str) -> MediaId {
    MediaId::try_from(id.to_string()).unwrap()
}

fn limits(connect: Duration, silence: Duration) -> ReadLimits {
    ReadLimits { connect, silence }
}

fn playlist_request() -> PageRequest {
    PageRequest::Playlist(playlist())
}

fn playlist() -> PlaylistId {
    PlaylistId::try_from("PL0123456789abcdef".to_string()).unwrap()
}

async fn wait_for(hub: &Hub, expected: fn(&Presence) -> bool) {
    let mut presence = hub.subscribe();
    timeout(TEST_LIMIT, presence.wait_for(expected))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn the_endpoint_file_lives_as_long_as_the_endpoint() {
    let endpoint = TestEndpoint::closed();
    assert!(!endpoint.has_file());
    endpoint.listen();
    let first = endpoint.endpoint();
    endpoint.tab.remove_stale().unwrap();
    endpoint.listen();
    assert_eq!(endpoint.endpoint(), first);
    endpoint.tab.finish().unwrap();
    assert!(!endpoint.has_file());
    endpoint.listen();
    assert!(!endpoint.has_file());
}

#[tokio::test]
async fn a_file_of_an_earlier_launch_is_removed_before_the_endpoint_opens() {
    let endpoint = TestEndpoint::closed();
    std::fs::write(endpoint.tab.config_dir.join(ENDPOINT_FILE), "{}").unwrap();
    endpoint.tab.remove_stale().unwrap();
    assert!(!endpoint.has_file());
}

#[tokio::test]
async fn a_wrong_token_learns_nothing_about_the_player() {
    let endpoint = TestEndpoint::open();
    let (mut browser, answer) = endpoint
        .try_connect(Token::random().unwrap(), PROTOCOL + 1)
        .await;
    assert_eq!(
        answer,
        ConnectAnswer::Rejected {
            reason: Rejection::Token
        }
    );
    assert!(browser.line().await.is_none());
    assert!(matches!(endpoint.hub().presence(), Presence::Waiting));
}

#[tokio::test]
async fn another_protocol_counts_as_outdated_until_a_current_extension_connects() {
    let mut endpoint = TestEndpoint::open();
    let (_, answer) = endpoint
        .try_connect(endpoint.endpoint().token, PROTOCOL + 1)
        .await;
    assert_eq!(
        answer,
        ConnectAnswer::Rejected {
            reason: Rejection::Protocol
        }
    );
    assert!(matches!(endpoint.hub().presence(), Presence::Outdated));
    let _browser = endpoint.connect().await;
    assert!(matches!(endpoint.event().await, LinkEvent::Connected(_)));
    assert!(matches!(endpoint.hub().presence(), Presence::Linked(_)));
}

#[tokio::test]
async fn a_second_browser_waits_until_the_first_one_leaves() {
    let mut endpoint = TestEndpoint::open();
    let first = endpoint.connect().await;
    let LinkEvent::Connected(link) = endpoint.event().await else {
        panic!("the first browser connects");
    };
    let (_, answer) = endpoint
        .try_connect(endpoint.endpoint().token, PROTOCOL)
        .await;
    assert_eq!(
        answer,
        ConnectAnswer::Rejected {
            reason: Rejection::Busy
        }
    );
    drop(first);
    assert!(
        matches!(endpoint.event().await, LinkEvent::Disconnected { link: id } if id == link.id())
    );
    assert!(matches!(endpoint.hub().presence(), Presence::Waiting));
    endpoint.connect().await;
}

#[tokio::test]
async fn dropping_the_link_sends_its_queued_commands_and_then_disconnects() {
    let mut endpoint = TestEndpoint::open();
    let mut browser = endpoint.connect().await;
    let LinkEvent::Connected(link) = endpoint.event().await else {
        panic!("the browser connects");
    };
    let release = Command::Release {
        service: Service::Youtube,
        session: "session".to_string(),
        generation: 1,
    };
    assert!(link.send(release.clone()));
    drop(link);
    assert_eq!(browser.command().await, Some(release));
    assert_eq!(browser.command().await, None);
    wait_for(&endpoint.hub(), |presence| {
        matches!(presence, Presence::Waiting)
    })
    .await;
}

#[tokio::test]
async fn an_invalid_report_ends_the_connection() {
    let mut endpoint = TestEndpoint::open();
    let mut browser = endpoint.connect().await;
    let LinkEvent::Connected(link) = endpoint.event().await else {
        panic!("the browser connects");
    };
    browser
        .writer
        .write_all(b"{\"type\":\"x\"}\n")
        .await
        .unwrap();
    assert!(
        matches!(endpoint.event().await, LinkEvent::Disconnected { link: id } if id == link.id())
    );
}

#[tokio::test]
async fn a_playlist_read_waits_for_a_browser_and_returns_its_answer() {
    let mut endpoint = TestEndpoint::open();
    let hub = endpoint.hub();
    let read = tokio::spawn(async move {
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(TEST_LIMIT, TEST_LIMIT),
            |_| {},
        )
        .await
    });
    let mut browser = endpoint.connect().await;
    let _link = endpoint.event().await;
    let Some(Command::ReadPlaylist {
        service: Service::Youtube,
        request_id,
        playlist_id,
    }) = browser.command().await
    else {
        panic!("the browser has to read the playlist");
    };
    assert_eq!(playlist_id, playlist());
    let cover = "ab67706c0000da84755e164993798e0c9ef7d7a0";
    let items = vec![PageItem {
        media_id: media("aaaaaaaaaaa"),
        title: Some(PageText::try_from("First".to_string()).unwrap()),
        creator: None,
        image_id: None,
        duration_ms: Some(1_000),
    }];
    browser
        .report(Report::Playlist {
            service: Service::Youtube,
            request_id,
            title: None,
            image_id: Some(
                ganbaru_youtube_tab::protocol::ImageId::try_from(cover.to_string()).unwrap(),
            ),
            total: Some(250),
            items: items.clone(),
            end: Some(ReadEnd::Limit),
        })
        .await;
    assert_eq!(
        read.await.unwrap(),
        Ok(PageRead {
            title: None,
            image_id: Some(cover.to_string()),
            total: Some(250),
            items,
            end: Some(ReadEnd::Limit),
        })
    );
}

#[tokio::test]
async fn a_playlist_read_says_why_it_failed() {
    let mut endpoint = TestEndpoint::open();
    let hub = endpoint.hub();
    assert_eq!(
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(SHORT_WAIT, TEST_LIMIT),
            |_| {}
        )
        .await,
        Err(ReadError::Unavailable)
    );
    hub.mark_outdated();
    assert_eq!(
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(TEST_LIMIT, TEST_LIMIT),
            |_| {}
        )
        .await,
        Err(ReadError::Outdated)
    );
    let mut browser = endpoint.connect().await;
    let _link = endpoint.event().await;
    assert_eq!(
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(TEST_LIMIT, SHORT_WAIT),
            |_| {}
        )
        .await,
        Err(ReadError::Timeout)
    );
    assert!(browser.command().await.is_some());
    assert!(matches!(
        browser.command().await,
        Some(Command::CancelRead { .. })
    ));
    for (reason, expected) in [
        (ReadFailure::Access, ReadError::Access),
        (ReadFailure::Busy, ReadError::Busy),
        (ReadFailure::SignIn, ReadError::SignIn),
        (ReadFailure::NotFound, ReadError::NotFound),
        (ReadFailure::Timeout, ReadError::Timeout),
        (ReadFailure::Hidden, ReadError::Hidden),
        (ReadFailure::Closed, ReadError::Closed),
        (ReadFailure::Failed, ReadError::Failed),
    ] {
        let answer = async {
            let Some(Command::ReadPlaylist { request_id, .. }) = browser.command().await else {
                panic!("the browser has to read the playlist");
            };
            browser
                .report(Report::ReadFailed {
                    service: Service::Youtube,
                    request_id,
                    reason,
                })
                .await;
        };
        let (result, ()) = tokio::join!(
            hub.read_page(
                Service::Youtube,
                playlist_request(),
                limits(TEST_LIMIT, TEST_LIMIT),
                |_| {}
            ),
            answer
        );
        assert_eq!(result, Err(expected));
    }
    let (result, ()) = tokio::join!(
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(TEST_LIMIT, TEST_LIMIT),
            |_| {}
        ),
        async {
            browser.command().await;
            drop(browser);
        }
    );
    assert_eq!(result, Err(ReadError::Unavailable));
}

#[tokio::test]
async fn a_long_read_goes_on_while_the_browser_reports_progress() {
    let mut endpoint = TestEndpoint::open();
    let hub = endpoint.hub();
    let mut browser = endpoint.connect().await;
    let _link = endpoint.event().await;
    let silence = Duration::from_millis(400);
    let answer = async {
        let Some(Command::ReadPlaylist { request_id, .. }) = browser.command().await else {
            panic!("the browser has to read the playlist");
        };
        for read in 1..=4 {
            tokio::time::sleep(silence / 2).await;
            browser
                .report(Report::ReadProgress {
                    service: Service::Youtube,
                    request_id,
                    read,
                    total: None,
                    hidden: read == 2,
                })
                .await;
        }
        // An answer about another service is not the answer to this request.
        browser
            .report(Report::ReadFailed {
                service: Service::Spotify,
                request_id,
                reason: ReadFailure::Failed,
            })
            .await;
    };
    let mut progress = Vec::new();
    let started = std::time::Instant::now();
    let (result, ()) = tokio::join!(
        hub.read_page(
            Service::Youtube,
            playlist_request(),
            limits(TEST_LIMIT, silence),
            |step| progress.push(step)
        ),
        answer
    );
    assert_eq!(result, Err(ReadError::Timeout));
    assert!(started.elapsed() >= silence * 3);
    let steps = [(0, false), (1, false), (2, true), (3, false), (4, false)];
    assert_eq!(
        progress,
        steps.map(|(read, hidden)| ReadProgress::Reading {
            read,
            total: None,
            hidden
        })
    );
}

#[tokio::test]
async fn a_cancelled_read_stops_the_browser_and_frees_its_id() {
    let mut endpoint = TestEndpoint::open();
    let hub = endpoint.hub();
    let mut progress = Vec::new();
    let reads = RunningReads::default();
    let connect = async {
        let mut browser = endpoint.connect().await;
        let link = endpoint.event().await;
        let Some(Command::ReadPlaylist { request_id, .. }) = browser.command().await else {
            panic!("the browser has to read the playlist");
        };
        reads.cancel("other");
        reads.cancel("read");
        (browser, link, request_id)
    };
    let (result, (mut browser, _link, request_id)) = tokio::join!(
        reads.run(
            "read",
            hub.read_page(
                Service::Youtube,
                playlist_request(),
                limits(TEST_LIMIT, TEST_LIMIT),
                |step| progress.push(step)
            )
        ),
        connect
    );
    assert_eq!(result, Err(ReadError::Cancelled));
    assert_eq!(
        browser.command().await,
        Some(Command::CancelRead {
            service: Service::Youtube,
            request_id
        })
    );
    assert_eq!(progress[0], ReadProgress::Connecting);
    assert_eq!(reads.run("read", async { Ok(1) }).await, Ok(1));
    assert!(reads.entries().is_empty());
}

#[test]
fn progress_keeps_its_exact_shape_for_the_frontend() {
    let reading = ReadProgress::Reading {
        read: 30,
        total: Some(47),
        hidden: false,
    };
    assert_eq!(
        serde_json::to_value([ReadProgress::Connecting, reading]).unwrap(),
        serde_json::json!([
            {"phase": "connecting"},
            {"phase": "reading", "read": 30, "total": 47, "hidden": false},
        ])
    );
}

#[tokio::test]
async fn a_song_read_returns_its_one_item() {
    const TRACK: &str = "4PTG3Z6ehGkBFwjybzWkR8";
    let mut endpoint = TestEndpoint::open();
    let hub = endpoint.hub();
    let mut browser = endpoint.connect().await;
    let _link = endpoint.event().await;
    let item = PageItem {
        media_id: media(TRACK),
        title: Some(PageText::try_from("Song".to_string()).unwrap()),
        creator: Some(PageText::try_from("Artist".to_string()).unwrap()),
        image_id: None,
        duration_ms: Some(213_000),
    };
    let answer = async {
        let Some(Command::ReadSong {
            service: Service::Spotify,
            request_id,
            media_id,
        }) = browser.command().await
        else {
            panic!("the browser has to read the song");
        };
        assert_eq!(media_id, media(TRACK));
        browser
            .report(Report::Song {
                service: Service::Spotify,
                request_id,
                item: item.clone(),
            })
            .await;
    };
    let (result, ()) = tokio::join!(
        hub.read_page(
            Service::Spotify,
            PageRequest::Song(media(TRACK)),
            limits(TEST_LIMIT, TEST_LIMIT),
            |_| {}
        ),
        answer
    );
    let read = result.unwrap();
    assert_eq!((read.title, read.total), (None, Some(1)));
    assert_eq!(read.items, [item]);
}

#[test]
fn only_a_state_poll_that_got_no_connection_proves_an_outdated_extension() {
    let since = Utc::now();
    let contact = |message_type: &str, at| ExtensionContact {
        at,
        message_type: message_type.to_string(),
    };
    let later = since + CONNECT_GRACE;
    assert!(proves_outdated(&contact(STATE_POLL, since), since, later));
    assert!(!proves_outdated(
        &contact(STATE_POLL, since),
        since,
        later - TimeDelta::milliseconds(1)
    ));
    assert!(!proves_outdated(
        &contact("player_connect", since),
        since,
        later
    ));
    assert!(!proves_outdated(
        &contact(STATE_POLL, since - TimeDelta::milliseconds(1)),
        since,
        later
    ));
}
