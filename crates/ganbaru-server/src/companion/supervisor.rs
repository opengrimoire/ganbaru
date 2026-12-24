//! Starts, watches, limits, and stops the companion, so that its failures stay its own.
//!
//! One task owns the process and the [`State`]. It hears what the vault's log says, what admin
//! devices ask, and what the process does, and after each it makes the process match the state.
//! While the state is off the task waits for a message and nothing else exists: no process, no
//! listener, and no timer.

mod process;
mod space;
mod state;
#[cfg(test)]
mod tests;

pub use state::{Fingerprint, Reason, TRIAL};

use super::control::{ToCompanion, VaultClaimant};
use super::spawn;
use process::Process;
use space::{Usage, Verdict};
use state::{Event, State};
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// How often the disk is checked while a companion runs.
const SPACE_INTERVAL: Duration = Duration::from_secs(10);
/// Orders that wait for the task. Senders wait beyond that.
const WAITING_ORDERS: usize = 8;

/// How the server runs its companion.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The server's data directory, which must exist.
    pub data_dir: PathBuf,
    /// The companion's own directory below it, made when the first one starts.
    pub folder: PathBuf,
    /// Where people outside the vault connect. Bound only while a companion runs.
    pub listen: SocketAddr,
    /// The program that becomes the companion, and its arguments.
    pub program: PathBuf,
    pub arguments: Vec<String>,
}

/// What the vault's authorization log says about the companion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    pub claimant: VaultClaimant,
    /// The certificate of the companion the log names, or `None` when it names none.
    pub named: Option<Fingerprint>,
}

#[derive(Debug)]
enum Order {
    Follow(Followed),
    Trial(oneshot::Sender<Result<Fingerprint, Reason>>),
    Stop,
}

/// Gives orders to the task that owns the companion.
#[derive(Clone, Debug)]
pub struct Supervisor {
    orders: mpsc::Sender<Order>,
}

/// The task that owns the companion. Dropping it leaves the task running until every
/// [`Supervisor`] is gone.
#[derive(Debug)]
pub struct Supervision {
    orders: mpsc::Sender<Order>,
    task: JoinHandle<()>,
}

/// Starts the task, with the companion off. It must run on the thread that lives as long as the
/// server, because the kernel ends a companion with the thread that started it.
pub fn supervise(settings: Settings) -> (Supervisor, Supervision) {
    let (orders, heard) = mpsc::channel(WAITING_ORDERS);
    let runner = Runner {
        settings,
        state: State::Off,
        claimant: None,
        askers: Vec::new(),
        running: None,
    };
    let supervision = Supervision {
        orders: orders.clone(),
        task: tokio::spawn(runner.run(heard)),
    };
    (Supervisor { orders }, supervision)
}

impl Supervisor {
    /// Makes the companion match what the vault's log says now.
    pub async fn follow(&self, followed: Followed) {
        // The task ends only with the server.
        let _ = self.orders.send(Order::Follow(followed)).await;
    }

    /// Runs a companion for [`TRIAL`] unless the log names it before. Answers with its
    /// certificate once it serves, or with why it does not.
    pub async fn try_out(&self) -> Result<Fingerprint, Reason> {
        let (reply, answer) = oneshot::channel();
        if self.orders.send(Order::Trial(reply)).await.is_err() {
            return Err(Reason::Failed);
        }
        answer.await.unwrap_or(Err(Reason::Failed))
    }
}

impl Supervision {
    /// Ends the companion and the task.
    pub async fn stop(self) {
        let _ = self.orders.send(Order::Stop).await;
        if let Err(error) = self.task.await {
            eprintln!("supervise the companion: {error}");
        }
    }
}

/// A started process with what was last told and measured.
struct Running {
    process: Process,
    /// The claimant the companion has, once it is confined.
    told: Option<VaultClaimant>,
    /// Bytes its folder held at the last check.
    held: u64,
    next_check: Instant,
}

struct Runner {
    settings: Settings,
    state: State,
    claimant: Option<VaultClaimant>,
    askers: Vec<oneshot::Sender<Result<Fingerprint, Reason>>>,
    running: Option<Running>,
}

/// What woke the task up.
enum Woken {
    Order(Order),
    State(Event),
    CheckSpace,
}

impl Runner {
    async fn run(mut self, mut orders: mpsc::Receiver<Order>) {
        loop {
            self.reconcile().await;
            self.answer();
            match self.wake(&mut orders).await {
                Woken::Order(Order::Follow(followed)) => {
                    self.claimant = Some(followed.claimant);
                    self.step(Event::Followed(followed.named));
                }
                Woken::Order(Order::Trial(reply)) => {
                    // Without a vault nobody could use it.
                    if self.claimant.is_none() {
                        let _ = reply.send(Err(Reason::Failed));
                        continue;
                    }
                    self.askers.push(reply);
                    self.step(Event::TrialAsked);
                }
                Woken::Order(Order::Stop) => break,
                Woken::State(event) => self.step(event),
                Woken::CheckSpace => self.check_space().await,
            }
        }
        self.end_process(true).await;
    }

    /// Waits for the next thing to do. Orders come first, so a companion that talks without
    /// end cannot keep the server from stopping it.
    async fn wake(&mut self, orders: &mut mpsc::Receiver<Order>) -> Woken {
        let deadline = self.state.deadline();
        let next_check = self.running.as_ref().map(|running| running.next_check);
        tokio::select! {
            biased;
            order = orders.recv() => Woken::Order(order.unwrap_or(Order::Stop)),
            () = at(deadline) => Woken::State(Event::Due),
            () = at(next_check) => Woken::CheckSpace,
            said = said_by(self.running.as_mut()) => {
                Woken::State(said.map_or(Event::Down(Reason::Failed), Event::Said))
            }
        }
    }

    fn step(&mut self, event: Event) {
        let before = self.state.answer();
        self.state = self.state.step(event, Instant::now());
        if let Some(Err(reason)) = self.state.answer()
            && before != Some(Err(reason))
            && self.state != State::Off
        {
            eprintln!("the companion does not run: {}", describe(reason));
        }
    }

    /// Starts, ends, and informs the process until it matches the state.
    async fn reconcile(&mut self) {
        loop {
            let started = match (self.state.has_process(), self.running.is_some()) {
                (true, false) => self.launch().await,
                (false, true) => {
                    // One that is not wanted closes its store. One that failed gets no more say.
                    self.end_process(self.state == State::Off).await;
                    Ok(())
                }
                (true, true) if !self.tell_claimant().await => Err(Reason::Failed),
                _ => return,
            };
            if let Err(reason) = started {
                self.step(Event::Down(reason));
            }
        }
    }

    /// Tells a confined companion who may claim, when it does not know yet. Returns whether it
    /// is up to date.
    async fn tell_claimant(&mut self) -> bool {
        let (Some(running), Some(claimant)) = (&mut self.running, &self.claimant) else {
            return true;
        };
        if !self.state.is_confined() || running.told.as_ref() == Some(claimant) {
            return true;
        }
        let message = ToCompanion::Claimant(claimant.clone());
        running.told = Some(claimant.clone());
        running.process.tell(&message).await
    }

    fn answer(&mut self) {
        if let Some(answer) = self.state.answer() {
            for asker in self.askers.drain(..) {
                // The device may be gone by now.
                let _ = asker.send(answer);
            }
        }
    }

    async fn launch(&mut self) -> Result<(), Reason> {
        let held = self.prepare_folder().await?;
        let listener = std::net::TcpListener::bind(self.settings.listen).map_err(|error| {
            eprintln!("listen on {}: {error}", self.settings.listen);
            match error.kind() {
                ErrorKind::AddrInUse => Reason::PortTaken,
                _ => Reason::Failed,
            }
        })?;
        let arguments: Vec<&str> = self.settings.arguments.iter().map(String::as_str).collect();
        // The server's copy of the listener closes here, so the port closes with the process.
        let process = spawn::start(
            &self.settings.program,
            &arguments,
            &self.settings.folder,
            &listener,
        )
        .and_then(Process::adopt)
        .map_err(failed("start the companion"))?;
        self.running = Some(Running {
            process,
            told: None,
            held,
            next_check: Instant::now() + SPACE_INTERVAL,
        });
        Ok(())
    }

    /// Makes the folder when there is room for a companion. Returns the bytes it holds.
    async fn prepare_folder(&self) -> Result<u64, Reason> {
        let mut usage = self.usage().await?;
        if usage.before_start() == Verdict::Discard {
            self.discard_folder().await?;
            usage = self.usage().await?;
        }
        match usage.before_start() {
            Verdict::Fine => {}
            Verdict::Low => return Err(Reason::NoSpace),
            Verdict::Discard => return Err(Reason::Failed),
        }
        ganbaru_atomic_files::create_private_directories(&self.settings.folder)
            .map_err(failed("create the companion's folder"))?;
        Ok(usage.held)
    }

    async fn usage(&self) -> Result<Usage, Reason> {
        let (parent, folder) = (self.settings.data_dir.clone(), self.settings.folder.clone());
        blocking(move || Usage::read(&parent, &folder))
            .await
            .map_err(failed("check the companion's disk use"))
    }

    /// Deletes the folder with everything in it and follows no link. No companion runs.
    async fn discard_folder(&self) -> Result<(), Reason> {
        eprintln!("the companion's folder is larger than a working one, so it is deleted");
        let folder = self.settings.folder.clone();
        blocking(move || match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        })
        .await
        .map_err(failed("delete the companion's folder"))
    }

    async fn check_space(&mut self) {
        let verdict = self.usage().await;
        let Some(running) = &mut self.running else {
            return;
        };
        running.next_check = Instant::now() + SPACE_INTERVAL;
        let verdict = verdict.map(|usage| {
            let before = std::mem::replace(&mut running.held, usage.held);
            usage.while_running(before)
        });
        match verdict {
            Ok(Verdict::Fine) => {}
            Ok(Verdict::Low) => self.step(Event::Down(Reason::NoSpace)),
            Ok(Verdict::Discard) => {
                self.step(Event::Discarded);
                self.end_process(false).await;
                // The next start tries again when this fails.
                let _ = self.discard_folder().await;
            }
            Err(reason) => self.step(Event::Down(reason)),
        }
    }

    async fn end_process(&mut self, asked: bool) {
        if let Some(running) = self.running.take() {
            running.process.end(asked).await;
        }
    }
}

/// Completes at `moment`, and never without one.
async fn at(moment: Option<Instant>) {
    match moment {
        Some(moment) => tokio::time::sleep_until(moment).await,
        None => std::future::pending().await,
    }
}

/// What the companion says next, `None` once it ended. Never completes without a companion.
async fn said_by(running: Option<&mut Running>) -> Option<super::FromCompanion> {
    match running {
        Some(running) => running.process.next().await,
        None => std::future::pending().await,
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(io::Error::other)?
}

fn failed(step: &'static str) -> impl FnOnce(io::Error) -> Reason {
    move |error| {
        eprintln!("{step}: {error}");
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Reason::NoSpace,
            _ => Reason::Failed,
        }
    }
}

fn describe(reason: Reason) -> &'static str {
    match reason {
        Reason::Unsupported => {
            "this system does not support the confinement it needs, so only the vault's own devices are served"
        }
        Reason::PortTaken => "another program has its port",
        Reason::NoSpace => "the disk is too full",
        Reason::WrongIdentity => {
            "its certificate is not the one the vault knows, turn it on again in the app"
        }
        Reason::Failed => "it ended or did not start",
    }
}
