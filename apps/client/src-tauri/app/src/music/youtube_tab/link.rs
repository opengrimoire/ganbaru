//! The authenticated connection of one browser, from the loopback socket to the Music owner.

use ganbaru_youtube_tab::protocol::{
    Command, ConnectAnswer, Hello, LineBuffer, Message, PROTOCOL, PlaylistFailure, PlaylistId,
    PlaylistVideo, Rejection, Report, Token,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc, oneshot, watch},
    time::timeout,
};

const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);
/// A messaging host that takes no bytes for this long no longer runs well.
const WRITE_LIMIT: Duration = Duration::from_secs(5);
const ACCEPT_RETRY: Duration = Duration::from_secs(1);
/// Connections that may authenticate at the same time.
const MAX_HANDSHAKES: usize = 4;
/// Commands that may wait for the socket. A connection that falls further behind is lost.
const COMMAND_CAPACITY: usize = 64;
const READ_BYTES: usize = 8 * 1_024;

/// The connection that plays.
#[derive(Debug)]
pub(crate) struct Link {
    id: u64,
    /// The connection ends once the owner drops this and the queued commands went out.
    commands: mpsc::Sender<Command>,
}

impl Link {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    fn handle(&self) -> LinkHandle {
        LinkHandle {
            id: self.id,
            commands: self.commands.downgrade(),
        }
    }

    /// Queues a command, or returns `false` when the connection is lost or too far behind.
    pub(crate) fn send(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }
}

/// Shared access to a connection that does not keep it open.
#[derive(Clone, Debug)]
pub(crate) struct LinkHandle {
    id: u64,
    commands: mpsc::WeakSender<Command>,
}

impl LinkHandle {
    fn send(&self, command: Command) -> bool {
        self.commands
            .upgrade()
            .is_some_and(|commands| commands.try_send(command).is_ok())
    }
}

/// What the Music owner learns about the connection, in the order in which it happened.
#[derive(Debug)]
pub(crate) enum LinkEvent {
    Connected(Link),
    Report { link: u64, report: Report },
    Disconnected { link: u64 },
}

/// Which browser can play now. This value alone decides who owns playback.
#[derive(Clone, Debug)]
pub(crate) enum Presence {
    Waiting,
    /// An extension that cannot speak this protocol is installed.
    Outdated,
    Linked(LinkHandle),
}

/// What a playlist page says about its videos.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlaylistRead {
    pub title: Option<String>,
    pub total: Option<u64>,
    pub videos: Vec<PlaylistVideo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistError {
    Unavailable,
    Outdated,
    /// The browser has no access to YouTube yet, and now asks the user for it.
    Access,
    NotFound,
    Timeout,
    Failed,
}

impl PlaylistError {
    /// Returns the code that the frontend turns into a message.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "youtube-player-unavailable",
            Self::Outdated => "youtube-extension-outdated",
            Self::Access => "youtube-access-needed",
            Self::NotFound => "youtube-playlist-not-found",
            Self::Timeout => "youtube-playlist-timeout",
            Self::Failed => "youtube-playlist-failed",
        }
    }
}

type PlaylistAnswer = Result<PlaylistRead, PlaylistError>;

/// State shared by the listener, the Music owner, and the playlist command.
pub(crate) struct Hub {
    presence: watch::Sender<Presence>,
    next_link: AtomicU64,
    next_request: AtomicU64,
    playlists: Mutex<HashMap<u64, oneshot::Sender<PlaylistAnswer>>>,
    handshakes: Arc<Semaphore>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            presence: watch::Sender::new(Presence::Waiting),
            next_link: AtomicU64::new(1),
            next_request: AtomicU64::new(1),
            playlists: Mutex::default(),
            handshakes: Arc::new(Semaphore::new(MAX_HANDSHAKES)),
        }
    }
}

impl Hub {
    pub(crate) fn presence(&self) -> Presence {
        self.presence.borrow().clone()
    }

    pub(super) fn subscribe(&self) -> watch::Receiver<Presence> {
        self.presence.subscribe()
    }

    /// Gives playback to a connection unless another one has it.
    fn claim(&self, link: &Link) -> bool {
        self.presence.send_if_modified(|presence| {
            let free = !matches!(presence, Presence::Linked(_));
            if free {
                *presence = Presence::Linked(link.handle());
            }
            free
        })
    }

    /// Frees playback when the connection still has it.
    fn release(&self, link: u64) {
        let released = self.presence.send_if_modified(|presence| {
            let owned = matches!(presence, Presence::Linked(current) if current.id == link);
            if owned {
                *presence = Presence::Waiting;
            }
            owned
        });
        if released {
            self.playlists().clear();
        }
    }

    /// Records that the installed extension cannot play. A connected browser proves otherwise.
    pub(crate) fn mark_outdated(&self) {
        self.presence.send_if_modified(|presence| {
            let waiting = matches!(presence, Presence::Waiting);
            if waiting {
                *presence = Presence::Outdated;
            }
            waiting
        });
    }

    fn playlists(&self) -> MutexGuard<'_, HashMap<u64, oneshot::Sender<PlaylistAnswer>>> {
        self.playlists
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn answer_playlist(&self, request_id: u64, answer: PlaylistAnswer) {
        // A request that gave up has no entry, and one that is gone needs no answer.
        if let Some(reply) = self.playlists().remove(&request_id) {
            let _ = reply.send(answer);
        }
    }

    /// Reads a playlist page through the browser, after waiting for one to connect.
    pub(crate) async fn read_playlist(
        &self,
        playlist_id: PlaylistId,
        connect_limit: Duration,
        read_limit: Duration,
    ) -> PlaylistAnswer {
        let mut presence = self.subscribe();
        let link = timeout(connect_limit, async {
            loop {
                match &*presence.borrow_and_update() {
                    Presence::Linked(link) => return Ok(link.clone()),
                    Presence::Outdated => return Err(PlaylistError::Outdated),
                    Presence::Waiting => {}
                }
                if presence.changed().await.is_err() {
                    return Err(PlaylistError::Unavailable);
                }
            }
        })
        .await
        .unwrap_or(Err(PlaylistError::Unavailable))?;
        let request_id = self.next_request.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = oneshot::channel();
        self.playlists().insert(request_id, reply);
        let still_linked =
            matches!(&*self.presence.borrow(), Presence::Linked(current) if current.id == link.id);
        let sent = still_linked
            && link.send(Command::ReadPlaylist {
                request_id,
                playlist_id,
            });
        let result = if sent {
            match timeout(read_limit, answer).await {
                Ok(answer) => answer.unwrap_or(Err(PlaylistError::Unavailable)),
                Err(_) => Err(PlaylistError::Timeout),
            }
        } else {
            Err(PlaylistError::Unavailable)
        };
        self.playlists().remove(&request_id);
        result
    }
}

/// Accepts connections until the task is dropped.
pub(super) async fn serve(
    listener: TcpListener,
    token: Token,
    hub: Arc<Hub>,
    events: mpsc::Sender<LinkEvent>,
) {
    while let Ok(permit) = Arc::clone(&hub.handshakes).acquire_owned().await {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                eprintln!("YouTube tab player: accept a connection: {error}");
                tokio::time::sleep(ACCEPT_RETRY).await;
                continue;
            }
        };
        let (token, hub, events) = (token.clone(), Arc::clone(&hub), events.clone());
        tokio::spawn(async move {
            let authenticated = authenticate(stream, &token, &hub).await;
            drop(permit);
            if let Some(connection) = authenticated {
                connection.run(&hub, &events).await;
            }
        });
    }
}

struct Connection {
    link: Link,
    commands: mpsc::Receiver<Command>,
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

/// Checks the first line of a connection and gives it playback. Every refusal closes the socket.
async fn authenticate(stream: TcpStream, token: &Token, hub: &Hub) -> Option<Connection> {
    let _ = stream.set_nodelay(true);
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let hello = timeout(HANDSHAKE_LIMIT, read_hello(&mut reader))
        .await
        .ok()??;
    let Hello::Hello {
        token: offered,
        protocol,
        ..
    } = hello;
    let (outgoing, commands) = mpsc::channel(COMMAND_CAPACITY);
    let link = Link {
        id: hub.next_link.fetch_add(1, Ordering::Relaxed),
        commands: outgoing,
    };
    let refusal = if offered != *token {
        Some(Rejection::Token)
    } else if protocol != PROTOCOL {
        hub.mark_outdated();
        Some(Rejection::Protocol)
    } else if !hub.claim(&link) {
        Some(Rejection::Busy)
    } else {
        None
    };
    let answer = refusal.map_or(ConnectAnswer::Welcome, |reason| ConnectAnswer::Rejected {
        reason,
    });
    let answered = write_message(&mut writer, &answer).await;
    if refusal.is_some() {
        return None;
    }
    if !answered {
        hub.release(link.id);
        return None;
    }
    Some(Connection {
        link,
        commands,
        reader,
        writer,
    })
}

async fn read_hello(reader: &mut (impl AsyncBufReadExt + Unpin)) -> Option<Hello> {
    let mut line = Vec::new();
    let limit = u64::try_from(Hello::MAX_BYTES).ok()?.checked_add(1)?;
    reader.take(limit).read_until(b'\n', &mut line).await.ok()?;
    if line.pop() != Some(b'\n') {
        return None;
    }
    Hello::parse(&line).ok()
}

impl Connection {
    /// Passes messages until either side ends. The commands of a released link still go out.
    async fn run(self, hub: &Hub, events: &mpsc::Sender<LinkEvent>) {
        let Self {
            link,
            commands,
            reader,
            writer,
        } = self;
        let id = link.id;
        // The link moves on here, so the last command can end the connection.
        if events.send(LinkEvent::Connected(link)).await.is_ok() {
            tokio::select! {
                () = pass_reports(id, reader, hub, events) => {}
                () = pass_commands(commands, writer) => {}
            }
        }
        hub.release(id);
        let _ = events.send(LinkEvent::Disconnected { link: id }).await;
    }
}

async fn pass_reports(
    link: u64,
    mut reader: impl AsyncRead + Unpin,
    hub: &Hub,
    events: &mpsc::Sender<LinkEvent>,
) {
    let mut lines = LineBuffer::for_message::<Report>();
    let mut bytes = vec![0_u8; READ_BYTES];
    loop {
        let length = match reader.read(&mut bytes).await {
            Ok(length) if length > 0 => length,
            _ => return,
        };
        lines.extend(&bytes[..length]);
        loop {
            let report = match lines
                .next_line()
                .and_then(|line| line.map(|line| Report::parse(&line)).transpose())
            {
                Ok(Some(report)) => report,
                Ok(None) => break,
                Err(error) => {
                    eprintln!("YouTube tab player: refuse a report: {error}");
                    return;
                }
            };
            match report {
                Report::Playlist {
                    request_id,
                    title,
                    total,
                    videos,
                } => hub.answer_playlist(
                    request_id,
                    Ok(PlaylistRead {
                        title: title.map(String::from),
                        total,
                        videos,
                    }),
                ),
                Report::PlaylistFailed { request_id, reason } => {
                    let error = match reason {
                        PlaylistFailure::Access => PlaylistError::Access,
                        PlaylistFailure::NotFound => PlaylistError::NotFound,
                        PlaylistFailure::Timeout => PlaylistError::Timeout,
                        PlaylistFailure::Failed => PlaylistError::Failed,
                    };
                    hub.answer_playlist(request_id, Err(error));
                }
                report => {
                    if events
                        .send(LinkEvent::Report { link, report })
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
        }
    }
}

/// Ends when a write fails, or after the last command once every copy of the link is gone.
async fn pass_commands(mut commands: mpsc::Receiver<Command>, mut writer: impl AsyncWrite + Unpin) {
    while let Some(command) = commands.recv().await {
        if !write_message(&mut writer, &command).await {
            return;
        }
    }
}

async fn write_message(writer: &mut (impl AsyncWrite + Unpin), message: &impl Message) -> bool {
    let line = match message.to_line() {
        Ok(line) => line,
        Err(error) => {
            eprintln!("YouTube tab player: write a message: {error}");
            return false;
        }
    };
    matches!(
        timeout(WRITE_LIMIT, writer.write_all(&line)).await,
        Ok(Ok(()))
    )
}
