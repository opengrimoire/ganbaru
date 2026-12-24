//! A server started from a built binary as its own process, and what `/proc` says about it. The
//! recorded measurements use it, because a server inside the test process has no memory of its own.
//!
//! A server with a full copy hides its details from other processes, so every reading that is
//! compared comes from the files `/proc` shows to everyone.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Environment variable that names the server binary to measure.
pub(crate) const BINARY_VARIABLE: &str = "GANBARU_SERVER_BINARY";
/// Longest a server may take to listen.
const START_LIMIT: Duration = Duration::from_secs(20);
/// The state `/proc/net/tcp` gives a listening socket.
const LISTENING: &str = "0A";

/// A running server process, ended when dropped.
pub(crate) struct ServerProcess {
    child: Child,
    /// The loopback address it listens on.
    pub(crate) endpoint: String,
    /// The ports of this machine that had a listener before the process started.
    listening_before: BTreeSet<u16>,
}

/// Process memory in KiB.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Memory {
    pub(crate) resident: u64,
    pub(crate) peak: u64,
    /// Absent for a process that hides its details.
    pub(crate) proportional: Option<u64>,
}

impl std::fmt::Display for Memory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mib = |kib: u64| kib as f64 / 1024.0;
        write!(
            formatter,
            "resident {:.1} MiB, peak {:.1} MiB",
            mib(self.resident),
            mib(self.peak)
        )?;
        match self.proportional {
            Some(proportional) => write!(formatter, ", proportional {:.1} MiB", mib(proportional)),
            None => Ok(()),
        }
    }
}

/// The binary [`BINARY_VARIABLE`] names.
pub(crate) fn binary() -> PathBuf {
    std::env::var_os(BINARY_VARIABLE)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {BINARY_VARIABLE} to a release ganbaru-server"))
}

/// A loopback port no socket holds at the time of the call.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn proc_kib(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(name))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|value| value.parse().ok())
}

/// The memory of the process `pid`.
pub(crate) fn memory_of(pid: u32) -> Memory {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let rollup = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"));
    Memory {
        resident: proc_kib(&status, "VmRSS:").unwrap(),
        peak: proc_kib(&status, "VmHWM:").unwrap(),
        proportional: rollup.ok().and_then(|rollup| proc_kib(&rollup, "Pss:")),
    }
}

/// The processes whose parent is `pid`.
pub(crate) fn children_of(pid: u32) -> Vec<u32> {
    let mut children: Vec<u32> = std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|candidate: &u32| {
            // The command name is in parentheses and may hold spaces, so fields count from its end.
            std::fs::read_to_string(format!("/proc/{candidate}/stat"))
                .ok()
                .and_then(|stat| {
                    let (_, rest) = stat.rsplit_once(") ")?;
                    rest.split(' ').nth(1)?.parse::<u32>().ok()
                })
                == Some(pid)
        })
        .collect();
    children.sort_unstable();
    children
}

/// Every TCP port of this machine with a listener.
fn listening_ports() -> BTreeSet<u16> {
    let mut ports = BTreeSet::new();
    for table in ["tcp", "tcp6"] {
        let text = std::fs::read_to_string(format!("/proc/net/{table}")).unwrap_or_default();
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields[3] == LISTENING {
                let port = fields[1].rsplit(':').next().unwrap();
                ports.insert(u16::from_str_radix(port, 16).unwrap());
            }
        }
    }
    ports
}

impl ServerProcess {
    /// Starts `mode` over `data_dir` and waits until it listens.
    pub(crate) async fn start(mode: &str, data_dir: &Path) -> Self {
        Self::start_with(mode, data_dir, &[]).await
    }

    /// The same, with `options` after the ones every server gets.
    pub(crate) async fn start_with(mode: &str, data_dir: &Path, options: &[&str]) -> Self {
        let endpoint = format!("127.0.0.1:{}", free_port());
        let listening_before = listening_ports();
        let child = Command::new(binary())
            .args([mode, "--listen", &endpoint, "--data-dir"])
            .arg(data_dir)
            .args(options)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut process = Self {
            child,
            endpoint,
            listening_before,
        };
        let deadline = Instant::now() + START_LIMIT;
        while tokio::net::TcpStream::connect(&process.endpoint)
            .await
            .is_err()
        {
            if let Some(status) = process.child.try_wait().unwrap() {
                let mut reason = String::new();
                let mut stderr = process.child.stderr.take().unwrap();
                stderr.read_to_string(&mut reason).unwrap();
                panic!("the server ended with {status}: {reason}");
            }
            assert!(Instant::now() < deadline, "the server never listened");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        process
    }

    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The ports that gained a listener since the server started. Run it on a machine where
    /// nothing else starts servers meanwhile.
    pub(crate) fn listeners(&self) -> Vec<u16> {
        listening_ports()
            .difference(&self.listening_before)
            .copied()
            .collect()
    }

    /// One line with the memory, child processes, and listeners of the server.
    pub(crate) fn describe(&self) -> String {
        format!(
            "{}; {} child processes; listening on {} ports",
            memory_of(self.pid()),
            children_of(self.pid()).len(),
            self.listeners().len()
        )
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
