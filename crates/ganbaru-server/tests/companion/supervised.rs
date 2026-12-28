//! The confined companion under the supervisor of the server: what floods and kills do, and what
//! is left when the server is gone.

use crate::scene::Scene;
use crate::{Failure, bind};
use ganbaru_server::companion::supervisor::Fingerprint;
use ganbaru_server::companion::{
    Followed, Settings, Supervision, Supervisor, VaultClaimant, confine, supervise,
};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_replica::relay::{Connection, RelayTarget};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// Longest any step here may take.
const PATIENCE: Duration = Duration::from_secs(30);
/// Connections of the flood, more than the relay serves at once.
const FLOOD: usize = 1_000;
const MIB: usize = 1024 * 1024;

/// A supervisor of a companion that is `program` with `arguments`, over the folder of `scene`.
fn supervised(
    scene: &Scene,
    program: &Path,
    arguments: &[&str],
) -> Result<(Supervisor, Supervision, SocketAddr), Failure> {
    let (free, endpoint) = bind()?;
    let listen: SocketAddr = endpoint.parse()?;
    drop(free);
    let folder = scene.companion();
    let (supervisor, supervision) = supervise(Settings {
        data_dir: folder.parent().ok_or("no data folder")?.to_path_buf(),
        folder,
        listen,
        program: program.to_path_buf(),
        arguments: arguments
            .iter()
            .map(|argument| (*argument).to_string())
            .collect(),
    });
    Ok((supervisor, supervision, listen))
}

async fn begin(supervisor: &Supervisor) -> Result<Fingerprint, Failure> {
    let claimant =
        VaultClaimant::new(SpaceId::from_bytes([9; 16]), Vec::new()).ok_or("claimant")?;
    let named = None;
    supervisor.follow(Followed { claimant, named }).await;
    try_out(supervisor).await
}

async fn try_out(supervisor: &Supervisor) -> Result<Fingerprint, Failure> {
    match tokio::time::timeout(PATIENCE, supervisor.try_out()).await? {
        Ok(fingerprint) => Ok(fingerprint),
        Err(reason) => Err(format!("no companion: {reason:?}").into()),
    }
}

/// The only process this thread started and did not collect.
fn only_child() -> Result<u32, Failure> {
    let children = std::fs::read_to_string("/proc/thread-self/children")?;
    let children: Vec<&str> = children.split_whitespace().collect();
    match children.as_slice() {
        [child] => Ok(child.parse()?),
        other => Err(format!("{} processes instead of one", other.len()).into()),
    }
}

/// Collects what earlier checks left behind. As the first process of a container, this program
/// inherits every process whose parent ended, such as the second program an unconfined probe
/// starts, and [`only_child`] would count it.
fn collect_inherited() -> Result<(), Failure> {
    use rustix::process::{WaitOptions, waitpid};
    loop {
        match waitpid(None, WaitOptions::NOHANG) {
            Ok(Some(_)) => {}
            Ok(None) | Err(rustix::io::Errno::CHILD) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}

fn is_running(pid: u32) -> bool {
    // A process that nobody collected yet has ended all the same.
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| !stat.rsplit(") ").next().unwrap_or("Z").starts_with('Z'))
}

fn wait_until(what: &str, done: impl Fn() -> bool) -> Result<(), Failure> {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        if Instant::now() > deadline {
            return Err(what.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Runs the companion of `program` under the supervisor, floods and kills it, and ends it.
pub fn withstands(program: &Path, arguments: &[&str]) -> Result<(), Failure> {
    collect_inherited()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let scene = Scene::new()?;
        let (supervisor, supervision, listen) = supervised(&scene, program, arguments)?;
        let fingerprint = begin(&supervisor).await?;
        let pid = only_child()?;
        let target = RelayTarget {
            endpoints: vec![listen.to_string()],
            certificate_fingerprint: fingerprint,
        };

        // Connections that say nothing, then ones that send garbage, on one port.
        let mut flood = Vec::new();
        for index in 0..FLOOD {
            let connecting = tokio::net::TcpStream::connect(listen);
            match tokio::time::timeout(Duration::from_millis(200), connecting).await {
                Ok(Ok(stream)) => {
                    if index % 2 == 0 {
                        let _ = stream.try_write(&[0xff; 4096]);
                    }
                    flood.push(stream);
                }
                // The queue of the port is full, which is a flood too.
                Ok(Err(_)) | Err(_) => break,
            }
        }
        try_out(&supervisor).await?;
        if only_child()? != pid {
            return Err("the flood ended the companion".into());
        }
        drop(flood);
        let served = async {
            loop {
                let id = SpaceId::from_bytes([1; 16]);
                match Connection::open(&target, id, LoopbackPolicy::Allow).await {
                    Ok(_) => return,
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        };
        tokio::time::timeout(PATIENCE, served)
            .await
            .map_err(|_| "after the flood it serves nobody")?;

        let killed = rustix::process::Pid::from_raw(i32::try_from(pid)?).ok_or("no process id")?;
        rustix::process::kill_process(killed, rustix::process::Signal::KILL)?;
        tokio::time::timeout(PATIENCE, async {
            // Until the supervisor collects it, it still answers for the companion that ended.
            while only_child().is_ok_and(|child| child == pid) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await?;
        if begin(&supervisor).await? != fingerprint || only_child()? == pid {
            return Err("it did not come back as itself".into());
        }

        supervision.stop().await;
        if only_child().is_ok() || TcpStream::connect(listen).is_ok() {
            return Err("something is left of a stopped companion".into());
        }
        Ok(())
    })
}

/// Kills a server that runs a companion of `program`, and expects that the companion ends.
pub fn ends_with_its_server(role: &str, program: &Path, command: &str) -> Result<(), Failure> {
    let mut server = Command::new(std::env::current_exe()?)
        .arg(role)
        .arg(program)
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut line = String::new();
    let output = server.stdout.take().ok_or("no output")?;
    let read = BufReader::new(output).read_line(&mut line);
    server.kill()?;
    server.wait()?;
    read?;
    let companion: u32 = line.trim().parse()?;
    wait_until("the companion outlived its server", || {
        !is_running(companion)
    })
}

/// The server of [`ends_with_its_server`]: prints the process id of its companion and waits.
pub fn run_server(arguments: &[&str]) -> Result<ExitCode, Failure> {
    let [program, command] = arguments else {
        return Err("a program and its command are missing".into());
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let scene = Scene::new()?;
        let (supervisor, _supervision, _) =
            supervised(&scene, &PathBuf::from(program), &[command])?;
        begin(&supervisor).await?;
        println!("{}", only_child()?);
        std::io::stdout().flush()?;
        // The folder goes here, because the kill leaves no chance to.
        drop(scene);
        std::future::pending().await
    })
}

/// Uses memory until the kernel refuses more, and expects that before the documented limit.
pub fn use_memory(confined: bool) -> ExitCode {
    let limit = usize::try_from(confine::DATA_LIMIT_BYTES).unwrap_or(usize::MAX);
    let mut held: Vec<Vec<u8>> = Vec::with_capacity(4 * limit / MIB);
    while held.len() < 2 * limit / MIB {
        let mut block = Vec::new();
        if block.try_reserve_exact(MIB).is_err() {
            break;
        }
        block.resize(MIB, 1);
        held.push(block);
    }
    let refused = held.len() * MIB < limit;
    let blocks = held.len();
    drop(held);
    eprintln!("{blocks} MiB were given");
    if refused == confined {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
