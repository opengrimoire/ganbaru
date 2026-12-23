//! What the companion gives up before it reads a byte.
//!
//! The order matters. The handed over sockets move away from the standard streams, the process
//! checks that it holds nothing else, takes its limits, and then asks the kernel for Landlock
//! and seccomp. Every step is required, and the last one checks from inside that both are in
//! force. A caller that gets an error reports it and exits.

use super::control::Refusal;
use super::syscalls;
use landlock::{
    ABI, Access, AccessFs, AccessNet, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd,
    Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
};
use rustix::process::{
    Resource, Rlimit, Signal, getpriority_process, set_parent_process_death_signal,
    setpriority_process, setrlimit,
};
use std::fmt::Display;
use std::io;
use std::net::{TcpListener, UdpSocket};
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

/// The Landlock ABI every companion needs, from Linux 5.13.
const FLOOR_ABI: ABI = ABI::V1;
/// The newest Landlock ABI whose rights and scopes are used where the kernel has them.
const NEWEST_ABI: ABI = ABI::V9;
/// Largest private writable memory, which holds the relay's 32 MiB of frames in flight, its
/// store cache, and the thread stacks several times over.
pub const DATA_LIMIT_BYTES: u64 = 256 * 1024 * 1024;
/// Most open descriptors: every admitted and pending connection, the store, and some room.
const DESCRIPTOR_LIMIT: u64 = 512;
/// Threads the companion may add to those its user already runs.
const THREAD_ROOM: u64 = 512;
/// Lowest scheduling priority the companion keeps for itself, on the `nice` scale.
const NICENESS: i32 = 10;
/// The score that makes the kernel end the companion first when memory runs out.
const OOM_SCORE: &str = "1000";

/// The directory that lists the open descriptors of this process.
const OWN_DESCRIPTORS: &str = "/proc/self/fd";

/// Which Landlock rights the companion asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rights {
    /// The rights of the first Landlock version, and every newer one the kernel has.
    Newest,
    /// Only the rights of the first Landlock version. The tests use it to show that the oldest
    /// supported kernel separates the processes too.
    FloorOnly,
}

/// Why confinement was not reached. The text goes to the companion's error output.
#[derive(Debug)]
pub struct ConfineError {
    pub refusal: Refusal,
    pub reason: String,
}

fn setup(step: &str) -> impl Fn(&dyn Display) -> ConfineError {
    let step = step.to_string();
    move |error| ConfineError {
        refusal: Refusal::Setup,
        reason: format!("{step}: {error}"),
    }
}

fn unsupported(step: &str, error: impl Display) -> ConfineError {
    ConfineError {
        refusal: Refusal::Unsupported,
        reason: format!("{step}: {error}"),
    }
}

/// The sockets the anchor handed over.
#[derive(Debug)]
pub struct Handles {
    pub listener: TcpListener,
    pub control: UnixStream,
}

impl Handles {
    /// Takes the sockets from the standard streams, and points both streams at the error output,
    /// so that nothing the process prints reaches the control socket.
    pub fn take() -> io::Result<Self> {
        let listener = TcpListener::from(io::stdin().as_fd().try_clone_to_owned()?);
        let control = UnixStream::from(io::stdout().as_fd().try_clone_to_owned()?);
        rustix::stdio::dup2_stdin(io::stderr())?;
        rustix::stdio::dup2_stdout(io::stderr())?;
        // Both calls fail on a descriptor of another kind.
        listener.local_addr()?;
        control.peer_addr()?;
        Ok(Self { listener, control })
    }
}

/// Confines the process to its working directory, the sockets in `handles`, and the system calls
/// of a relay. The process must have a single thread, because the kernel confines one thread
/// and the ones it starts afterwards.
pub fn enter(handles: &Handles, rights: Rights) -> Result<(), ConfineError> {
    require_only(&[
        0,
        1,
        2,
        handles.listener.as_raw_fd(),
        handles.control.as_raw_fd(),
    ])?;
    require_single_thread()?;
    set_limits()?;
    restrict_files(rights)?;
    let filter = syscalls::filter().map_err(|error| unsupported("seccomp filter", error))?;
    seccompiler::apply_filter(&filter).map_err(|error| unsupported("seccomp", error))?;
    require_confinement()
}

/// Refuses any descriptor besides `expected`. An inherited one could reach anything.
fn require_only(expected: &[RawFd]) -> Result<(), ConfineError> {
    let directory = Path::new(OWN_DESCRIPTORS);
    let failed = setup("list descriptors");
    let mut unexpected = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|error| failed(&error))? {
        let name = entry.map_err(|error| failed(&error))?.file_name();
        let descriptor: RawFd = name
            .to_str()
            .and_then(|name| name.parse().ok())
            .ok_or_else(|| failed(&"unexpected name"))?;
        if !expected.contains(&descriptor) {
            unexpected.push(descriptor);
        }
    }
    // The listing held a descriptor of its own, which is closed by now.
    for descriptor in unexpected {
        if let Ok(target) = std::fs::read_link(directory.join(descriptor.to_string())) {
            return Err(setup("inherited descriptor")(&format!(
                "{descriptor} is open on {}",
                target.display()
            )));
        }
    }
    Ok(())
}

fn require_single_thread() -> Result<(), ConfineError> {
    let failed = setup("count threads");
    match std::fs::read_dir("/proc/self/task")
        .map_err(|error| failed(&error))?
        .count()
    {
        1 => Ok(()),
        count => Err(failed(&format!("{count} threads are running"))),
    }
}

fn set_limits() -> Result<(), ConfineError> {
    // The companion ends with the anchor even when it stopped reading the control socket.
    set_parent_process_death_signal(Some(Signal::KILL))
        .map_err(|error| setup("parent death signal")(&error))?;
    let threads = threads_of_user().map_err(|error| setup("count user threads")(&error))?;
    for (name, resource, limit) in [
        ("memory limit", Resource::Data, DATA_LIMIT_BYTES),
        ("descriptor limit", Resource::Nofile, DESCRIPTOR_LIMIT),
        ("thread limit", Resource::Nproc, threads + THREAD_ROOM),
        ("core dump limit", Resource::Core, 0),
    ] {
        lower_limit(resource, limit).map_err(|error| setup(name)(&error))?;
    }
    let niceness = getpriority_process(None).map_err(|error| setup("priority")(&error))?;
    setpriority_process(None, niceness.max(NICENESS)).map_err(|error| setup("priority")(&error))?;
    std::fs::write("/proc/self/oom_score_adj", OOM_SCORE)
        .map_err(|error| setup("out of memory score")(&error))
}

/// Sets both the soft and the hard limit, keeping a hard limit that is already lower.
fn lower_limit(resource: Resource, limit: u64) -> io::Result<()> {
    let limit = rustix::process::getrlimit(resource)
        .maximum
        .map_or(limit, |hard| hard.min(limit));
    setrlimit(
        resource,
        Rlimit {
            current: Some(limit),
            maximum: Some(limit),
        },
    )?;
    Ok(())
}

/// The threads of every visible process of this user, which the kernel counts together.
fn threads_of_user() -> io::Result<u64> {
    let own = std::fs::metadata("/proc/self")?.uid();
    let mut threads = 0;
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        let is_process = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()));
        // A process that ends in between, or hides its details, adds nothing.
        if !is_process || entry.metadata().map(|data| data.uid()).ok() != Some(own) {
            continue;
        }
        if let Ok(tasks) = std::fs::read_dir(entry.path().join("task")) {
            threads += tasks.count() as u64;
        }
    }
    Ok(threads)
}

/// Lets the process reach regular files in its working directory and nothing else.
fn restrict_files(rights: Rights) -> Result<(), ConfineError> {
    let directory = PathFd::new(".").map_err(|error| setup("open own directory")(&error))?;
    let status = ruleset(rights)
        .and_then(|ruleset| ruleset.create())
        .and_then(|created| {
            created
                .set_compatibility(CompatLevel::BestEffort)
                .add_rule(PathBeneath::new(directory, file_rights(rights)))
        })
        .and_then(|created| created.restrict_self())
        .map_err(|error| unsupported("Landlock", error))?;
    if status.ruleset == RulesetStatus::NotEnforced || !status.no_new_privs {
        return Err(unsupported("Landlock", "the ruleset is not enforced"));
    }
    Ok(())
}

fn ruleset(rights: Rights) -> Result<Ruleset, landlock::RulesetError> {
    let ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(FLOOR_ABI))?;
    match rights {
        Rights::FloorOnly => Ok(ruleset),
        Rights::Newest => ruleset
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(NEWEST_ABI))?
            .handle_access(AccessNet::from_all(NEWEST_ABI))?
            .scope(Scope::from_all(NEWEST_ABI)),
    }
}

/// What the relay does with the files of its directory: the store with its journal, the
/// identity, and the lock. No links, directories, sockets, or programs.
fn file_rights(rights: Rights) -> BitFlags<AccessFs> {
    let floor = AccessFs::ReadFile
        | AccessFs::ReadDir
        | AccessFs::WriteFile
        | AccessFs::MakeReg
        | AccessFs::RemoveFile;
    match rights {
        Rights::FloorOnly => floor,
        Rights::Newest => floor | AccessFs::Truncate,
    }
}

/// Tries one thing each layer refuses. A container profile can answer a call without doing it.
fn require_confinement() -> Result<(), ConfineError> {
    // This process read the same directory a moment ago, so only its own rules refuse it now.
    // Any other path may be out of reach for a reason that proves nothing.
    match std::fs::read_dir(OWN_DESCRIPTORS) {
        Err(error) if error.raw_os_error() == Some(libc::EACCES) => {}
        _ => return Err(unsupported("Landlock", "the file rules have no effect")),
    }
    match UdpSocket::bind(("127.0.0.1", 0)) {
        Err(error) if error.raw_os_error() == Some(syscalls::REFUSED_ERRNO) => Ok(()),
        _ => Err(unsupported("seccomp", "the filter has no effect")),
    }
}
