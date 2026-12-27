//! The authenticated connection of one browser, from the loopback socket to the Music owner.

use ganbaru_youtube_tab::protocol::{
    Command, ConnectAnswer, Hello, LineBuffer, MediaId, Message, PROTOCOL, PageItem, PlaylistId,
    ReadEnd, ReadFailure, Rejection, Report, Service, Token,
};
use serde::Serialize;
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

/// A page that the browser reads for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PageRequest {
    Playlist(PlaylistId),
    Song(MediaId),
}

impl PageRequest {
    fn command(self, service: Service, request_id: u64) -> Command {
        match self {
            Self::Playlist(playlist_id) => Command::ReadPlaylist {
                service,
                request_id,
                playlist_id,
            },
            Self::Song(media_id) => Command::ReadSong {
                service,
                request_id,
                media_id,
            },
        }
    }
}

/// What a page says. The page of a song has one item.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PageRead {
    pub title: Option<String>,
    /// The cover of a playlist, when the service names one.
    pub image_id: Option<String>,
    pub total: Option<u64>,
    pub items: Vec<PageItem>,
    /// Why the read ended, from a service whose page is read in steps.
    pub end: Option<ReadEnd>,
}

/// How far a read is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub(crate) enum ReadProgress {
    /// No browser is connected yet.
    Connecting,
    Reading {
        read: u64,
        /// Unknown until the page has loaded.
        total: Option<u64>,
        /// The page is out of sight, so the read waits.
        hidden: bool,
    },
}

impl ReadProgress {
    const OPENING: Self = Self::Reading {
        read: 0,
        total: None,
        hidden: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Unavailable,
    Outdated,
    /// The browser has no access to the service yet, and now asks the user for it.
    Access,
    /// The service plays music now, and reading would interrupt it.
    Busy,
    SignIn,
    NotFound,
    Timeout,
    /// The page stayed out of sight until the read gave up.
    Hidden,
    /// The user closed the page before it showed any item.
    Closed,
    Failed,
    /// The user stopped the read in the app.
    Cancelled,
}

impl ReadError {
    /// Returns the code that the frontend turns into a message about the service.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "player-unavailable",
            Self::Outdated => "extension-outdated",
            Self::Access => "access-needed",
            Self::Busy => "busy",
            Self::SignIn => "sign-in",
            Self::NotFound => "not-found",
            Self::Timeout => "timeout",
            Self::Hidden => "hidden",
            Self::Closed => "closed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl From<ReadFailure> for ReadError {
    fn from(failure: ReadFailure) -> Self {
        match failure {
            ReadFailure::Access => Self::Access,
            ReadFailure::Busy => Self::Busy,
            ReadFailure::SignIn => Self::SignIn,
            ReadFailure::NotFound => Self::NotFound,
            ReadFailure::Timeout => Self::Timeout,
            ReadFailure::Hidden => Self::Hidden,
            ReadFailure::Closed => Self::Closed,
            ReadFailure::Failed => Self::Failed,
        }
    }
}

/// How long each step of a read may take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadLimits {
    /// The wait for a browser to connect.
    pub connect: Duration,
    /// The wait for the next sign of the browser. A long playlist reports its progress.
    pub silence: Duration,
}

type ReadAnswer = Result<PageRead, ReadError>;

struct PendingRead {
    service: Service,
    reply: oneshot::Sender<ReadAnswer>,
    progress: watch::Sender<ReadProgress>,
}

/// The entry of a running read. A read that ends without an answer stops the browser too.
struct ReadEntry<'a> {
    hub: &'a Hub,
    link: LinkHandle,
    service: Service,
    request_id: u64,
}

impl Drop for ReadEntry<'_> {
    fn drop(&mut self) {
        if self.hub.reads().remove(&self.request_id).is_some() {
            self.link.send(Command::CancelRead {
                service: self.service,
                request_id: self.request_id,
            });
        }
    }
}

/// State shared by the listener, the Music owner, and the commands that read pages.
pub(crate) struct Hub {
    presence: watch::Sender<Presence>,
    next_link: AtomicU64,
    next_request: AtomicU64,
    reads: Mutex<HashMap<u64, PendingRead>>,
    handshakes: Arc<Semaphore>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            presence: watch::Sender::new(Presence::Waiting),
            next_link: AtomicU64::new(1),
            next_request: AtomicU64::new(1),
            reads: Mutex::default(),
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
            self.reads().clear();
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

    fn reads(&self) -> MutexGuard<'_, HashMap<u64, PendingRead>> {
        self.reads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn progress(&self, service: Service, request_id: u64, progress: ReadProgress) {
        if let Some(read) = self.reads().get(&request_id)
            && read.service == service
        {
            read.progress.send_replace(progress);
        }
    }

    fn answer(&self, service: Service, request_id: u64, answer: ReadAnswer) {
        let mut reads = self.reads();
        // A request that gave up has no entry, and one that is gone needs no answer.
        if reads
            .get(&request_id)
            .is_some_and(|read| read.service == service)
            && let Some(read) = reads.remove(&request_id)
        {
            let _ = read.reply.send(answer);
        }
    }

    async fn wait_for_link(&self, limit: Duration) -> Result<LinkHandle, ReadError> {
        let mut presence = self.subscribe();
        timeout(limit, async {
            loop {
                match &*presence.borrow_and_update() {
                    Presence::Linked(link) => return Ok(link.clone()),
                    Presence::Outdated => return Err(ReadError::Outdated),
                    Presence::Waiting => {}
                }
                if presence.changed().await.is_err() {
                    return Err(ReadError::Unavailable);
                }
            }
        })
        .await
        .unwrap_or(Err(ReadError::Unavailable))
    }

    /// Reads a page of a service through the browser, after waiting for one to connect. Dropping the
    /// future stops the browser.
    pub(crate) async fn read_page(
        &self,
        service: Service,
        request: PageRequest,
        limits: ReadLimits,
        mut on_progress: impl FnMut(ReadProgress) + Send,
    ) -> ReadAnswer {
        if !matches!(&*self.presence.borrow(), Presence::Linked(_)) {
            on_progress(ReadProgress::Connecting);
        }
        let link = self.wait_for_link(limits.connect).await?;
        let request_id = self.next_request.fetch_add(1, Ordering::Relaxed);
        let (reply, mut answer) = oneshot::channel();
        let (progress, mut latest) = watch::channel(ReadProgress::OPENING);
        self.reads().insert(
            request_id,
            PendingRead {
                service,
                reply,
                progress,
            },
        );
        let entry = ReadEntry {
            hub: self,
            link,
            service,
            request_id,
        };
        let still_linked = matches!(&*self.presence.borrow(), Presence::Linked(current) if current.id == entry.link.id);
        if !still_linked || !entry.link.send(request.command(service, request_id)) {
            return Err(ReadError::Unavailable);
        }
        on_progress(ReadProgress::OPENING);
        loop {
            tokio::select! {
                biased;
                answer = &mut answer => return answer.unwrap_or(Err(ReadError::Unavailable)),
                Ok(()) = latest.changed() => on_progress(*latest.borrow_and_update()),
                () = tokio::time::sleep(limits.silence) => return Err(ReadError::Timeout),
            }
        }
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
                eprintln!("Music tab player: accept a connection: {error}");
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
                    eprintln!("Music tab player: refuse a report: {error}");
                    return;
                }
            };
            match report {
                Report::ReadProgress {
                    service,
                    request_id,
                    read,
                    total,
                    hidden,
                } => hub.progress(
                    service,
                    request_id,
                    ReadProgress::Reading {
                        read,
                        total,
                        hidden,
                    },
                ),
                Report::Playlist {
                    service,
                    request_id,
                    title,
                    image_id,
                    total,
                    items,
                    end,
                } => hub.answer(
                    service,
                    request_id,
                    Ok(PageRead {
                        title: title.map(String::from),
                        image_id: image_id.map(String::from),
                        total,
                        items,
                        end,
                    }),
                ),
                Report::Song {
                    service,
                    request_id,
                    item,
                } => hub.answer(
                    service,
                    request_id,
                    Ok(PageRead {
                        title: None,
                        image_id: None,
                        total: Some(1),
                        items: vec![item],
                        end: None,
                    }),
                ),
                Report::ReadFailed {
                    service,
                    request_id,
                    reason,
                } => hub.answer(service, request_id, Err(reason.into())),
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
            eprintln!("Music tab player: write a message: {error}");
            return false;
        }
    };
    matches!(
        timeout(WRITE_LIMIT, writer.write_all(&line)).await,
        Ok(Ok(()))
    )
}
