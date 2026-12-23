//! The supervisor with real processes that behave as badly as one that was broken into. They are
//! shell scripts, because the server binary cannot misbehave on request. The confined companion
//! itself is checked by the `companion` test target.

use super::space::MAX_FOLDER_ENTRIES;
use super::*;
use crate::companion::control::{FromCompanion, Message};
use crate::tests::TempDir;
use ganbaru_sync_contracts::{AdminPublicKey, SpaceId};
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;

const FINGERPRINT: Fingerprint = [7; 32];
/// Longest anything here may take.
const PATIENCE: Duration = Duration::from_secs(20);

/// A script that says `message` on the control socket.
fn say(message: FromCompanion) -> String {
    let octal: String = message
        .encode()
        .iter()
        .map(|byte| format!("\\{byte:03o}"))
        .collect();
    format!("printf '{octal}'\n")
}

/// A script that notes its start and its process id, reports an honest start, and goes on with
/// `then`.
fn starts_and(then: &str) -> String {
    format!(
        "echo $$ >> starts\n{}{}{then}\n",
        say(FromCompanion::Confined),
        say(FromCompanion::Ready {
            fingerprint: FINGERPRINT
        })
    )
}

/// Waits until the server closes the control socket, whatever it says.
const IDLE: &str = "exec cat <&1 > /dev/null";

struct Bench {
    dir: TempDir,
    listen: SocketAddr,
}

impl Bench {
    fn new() -> Self {
        let free = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        Self {
            dir: TempDir::new(),
            listen: free.local_addr().unwrap(),
        }
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("companion")
    }

    fn supervise(&self, script: &str) -> (Supervisor, Supervision) {
        supervise(Settings {
            data_dir: self.dir.path().to_path_buf(),
            folder: self.folder(),
            listen: self.listen,
            program: PathBuf::from("/bin/sh"),
            arguments: vec!["-c".to_string(), script.to_string()],
        })
    }

    /// The process ids of every start so far.
    fn starts(&self) -> Vec<String> {
        let starts = std::fs::read_to_string(self.folder().join("starts")).unwrap_or_default();
        starts.lines().map(str::to_string).collect()
    }

    async fn wait_for_starts(&self, count: usize) -> Vec<String> {
        until(|| self.starts().len() >= count).await;
        self.starts()
    }
}

fn is_alive(pid: &str) -> bool {
    Path::new("/proc").join(pid).exists()
}

async fn until(done: impl Fn() -> bool) {
    let wait = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(PATIENCE, wait).await.unwrap();
}

fn followed(admins: &[u8], named: Option<Fingerprint>) -> Followed {
    let admins = admins
        .iter()
        .map(|admin| AdminPublicKey::from_bytes([*admin; 32]))
        .collect();
    Followed {
        claimant: VaultClaimant::new(SpaceId::from_bytes([9; 16]), admins).unwrap(),
        named,
    }
}

#[tokio::test]
async fn nothing_runs_until_somebody_asks_and_nothing_is_left_after() {
    let bench = Bench::new();
    let (supervisor, supervision) = bench.supervise(&starts_and(IDLE));
    // Before the vault is known nobody could use a companion.
    assert_eq!(supervisor.try_out().await, Err(Reason::Failed));
    supervisor.follow(followed(&[1], None)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!bench.folder().exists());
    assert!(TcpStream::connect(bench.listen).is_err());

    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    let starts = bench.wait_for_starts(1).await;
    assert_eq!(starts.len(), 1);
    assert!(TcpStream::connect(bench.listen).is_ok());

    // Naming it keeps the process, and no longer naming it ends it and closes the port.
    supervisor.follow(followed(&[1], Some(FINGERPRINT))).await;
    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    assert_eq!(bench.starts(), starts);
    supervisor.follow(followed(&[1], None)).await;
    until(|| !is_alive(&starts[0])).await;
    until(|| TcpStream::connect(bench.listen).is_err()).await;
    supervision.stop().await;
}

#[tokio::test]
async fn a_killed_companion_starts_again_and_ends_with_the_server() {
    let bench = Bench::new();
    let (supervisor, supervision) = bench.supervise(&starts_and(IDLE));
    supervisor.follow(followed(&[1], Some(FINGERPRINT))).await;
    let first = bench.wait_for_starts(1).await.remove(0);
    let pid = rustix::process::Pid::from_raw(first.parse().unwrap()).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).unwrap();
    let second = bench.wait_for_starts(2).await.remove(1);
    // The first one was collected, so not even its entry in the process table is left.
    assert!(!is_alive(&first));
    supervision.stop().await;
    assert!(!is_alive(&second));
    assert!(TcpStream::connect(bench.listen).is_err());
}

#[tokio::test]
async fn a_companion_that_ends_at_once_is_started_ever_more_slowly() {
    let bench = Bench::new();
    let (supervisor, supervision) = bench.supervise("echo $$ >> starts");
    supervisor.follow(followed(&[1], Some(FINGERPRINT))).await;
    // Starts follow after one, two, and four seconds.
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    assert_eq!(bench.starts().len(), 3);
    supervision.stop().await;
}

#[tokio::test]
async fn a_trial_says_why_nothing_runs() {
    let bench = Bench::new();
    let (supervisor, supervision) = bench.supervise(&say(FromCompanion::Refused(
        super::super::Refusal::Unsupported,
    )));
    supervisor.follow(followed(&[1], None)).await;
    assert_eq!(supervisor.try_out().await, Err(Reason::Unsupported));
    supervision.stop().await;

    let (supervisor, supervision) = bench.supervise("printf 'not a message'; exec sleep 60");
    supervisor.follow(followed(&[1], None)).await;
    assert_eq!(supervisor.try_out().await, Err(Reason::Failed));
    supervision.stop().await;

    let taken = std::net::TcpListener::bind(bench.listen).unwrap();
    let (supervisor, supervision) = bench.supervise(&starts_and(IDLE));
    supervisor.follow(followed(&[1], None)).await;
    assert_eq!(supervisor.try_out().await, Err(Reason::PortTaken));
    drop(taken);
    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    supervision.stop().await;
}

#[tokio::test]
async fn another_identity_than_the_named_one_is_ended() {
    let bench = Bench::new();
    let (supervisor, supervision) = bench.supervise(&starts_and(IDLE));
    supervisor.follow(followed(&[1], Some([8; 32]))).await;
    let pid = bench.wait_for_starts(1).await.remove(0);
    until(|| !is_alive(&pid)).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(bench.starts().len(), 1);
    supervision.stop().await;
}

#[tokio::test]
async fn a_companion_that_floods_its_errors_or_ignores_the_end_is_stopped() {
    let bench = Bench::new();
    let flood = starts_and("trap '' TERM PIPE; while :; do echo no >&2; done 2>&2");
    let (supervisor, supervision) = bench.supervise(&flood);
    supervisor.follow(followed(&[1], None)).await;
    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    // The supervisor answers while the companion prints.
    for _ in 0..50 {
        let answer = tokio::time::timeout(Duration::from_secs(1), supervisor.try_out());
        assert_eq!(answer.await.unwrap(), Ok(FINGERPRINT));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let pid = bench.starts().remove(0);
    supervision.stop().await;
    assert!(!is_alive(&pid));
}

#[tokio::test]
async fn a_companion_that_speaks_out_of_turn_is_ended() {
    let bench = Bench::new();
    let again = say(FromCompanion::Confined);
    let (supervisor, supervision) =
        bench.supervise(&starts_and(&format!("while :; do {again} done")));
    supervisor.follow(followed(&[1], Some(FINGERPRINT))).await;
    let pid = bench.wait_for_starts(1).await.remove(0);
    until(|| !is_alive(&pid)).await;
    supervision.stop().await;
}

#[tokio::test]
async fn a_companion_that_fills_its_folder_loses_it() {
    let bench = Bench::new();
    let fill = format!(
        "i=0; while [ $i -le {MAX_FOLDER_ENTRIES} ]; do : > file$i; i=$((i + 1)); done; {IDLE}"
    );
    let (supervisor, supervision) = bench.supervise(&starts_and(&fill));
    supervisor.follow(followed(&[1], None)).await;
    std::fs::write(bench.dir.path().join("vault"), b"kept").unwrap();
    assert_eq!(supervisor.try_out().await, Ok(FINGERPRINT));
    let pid = bench.wait_for_starts(1).await.remove(0);
    until(|| !bench.folder().exists()).await;
    assert!(!is_alive(&pid));
    assert!(bench.dir.path().join("vault").exists());
    supervision.stop().await;
}
