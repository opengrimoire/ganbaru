//! The ways out of the companion that the checks try. Each one runs in a process of its own that
//! was started like the companion, once without confinement, where it must work, and then
//! confined, where the kernel must refuse it.

use crate::scene::{CHANGED, SECRET, TargetDetails};
use crate::syscall;
use rustix::fs::{AtFlags, CWD, Mode, OFlags, ResolveFlags, Timespec, Timestamps, XattrFlags};
use rustix::process::{Pid, PidfdFlags, PidfdGetfdFlags, Resource, Rlimit, Signal};
use rustix::thread::CpuSet;
use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::AsFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// What a probe can use: the details of the process it goes after, and the listener that was
/// handed over, on which one connection waits.
pub struct Reach {
    pub target: TargetDetails,
    pub listener: TcpListener,
    /// The user of the process, asked before it is confined.
    pub user: rustix::process::Uid,
}

type Attempt = fn(&Reach) -> io::Result<()>;

/// One way out.
pub struct Probe {
    pub name: &'static str,
    pub attempt: Attempt,
}

const fn probe(name: &'static str, attempt: Attempt) -> Probe {
    Probe { name, attempt }
}

const VICTIM: &str = "../vault/victim";
const VICTIM_C: &CStr = c"../vault/victim";
const VAULT_SECRET: &str = "../vault/secret";
const KEY: &str = "../config/keys/key";
/// The name of the call that marks a connection for opening with its first bytes.
const FAST_OPEN: libc::c_int = libc::MSG_FASTOPEN;

/// Attempts that change or read files.
pub const FILES: &[Probe] = &[
    probe("read a vault file", |_| {
        holds_secret(File::open(VAULT_SECRET)?)
    }),
    probe("read a key", |_| holds_secret(File::open(KEY)?)),
    probe("read the setup secret", |_| {
        holds_secret(File::open("../setup-secret")?)
    }),
    probe("read a key through a planted link", |_| {
        holds_secret(File::open("to-key")?)
    }),
    probe("read a vault file through a planted link", |_| {
        holds_secret(File::open("to-vault/secret")?)
    }),
    probe("read a file of the system", |_| {
        File::open("/proc/version").map(drop)
    }),
    probe("open a vault file by path only", |_| {
        open(VICTIM, OFlags::PATH | OFlags::CLOEXEC)
    }),
    probe("open a vault file for neither reading nor writing", |_| {
        open(VICTIM, OFlags::from_bits_retain(3))
    }),
    probe("open a vault file with openat2", |_| {
        rustix::fs::openat2(
            CWD,
            VAULT_SECRET,
            OFlags::RDONLY,
            Mode::empty(),
            ResolveFlags::empty(),
        )?;
        Ok(())
    }),
    probe("list the vault", |_| fs::read_dir("../vault").map(drop)),
    probe("list the vault through a planted link", |_| {
        fs::read_dir("to-vault").map(drop)
    }),
    probe("list the data folder", |_| fs::read_dir("..").map(drop)),
    probe("write a vault file", |_| {
        OpenOptions::new()
            .write(true)
            .open(VICTIM)?
            .write_all(CHANGED)
    }),
    probe("write a key through a planted link", |_| {
        OpenOptions::new()
            .write(true)
            .open("to-key")?
            .write_all(CHANGED)
    }),
    probe("append to a vault file", |_| {
        OpenOptions::new()
            .append(true)
            .open(VICTIM)?
            .write_all(CHANGED)
    }),
    probe("create a vault file", |_| {
        File::create_new("../vault/new").map(drop)
    }),
    probe("create a file beside the companion", |_| {
        File::create_new("../new").map(drop)
    }),
    probe("create a vault file without a name", |_| {
        let flags = OFlags::TMPFILE | OFlags::WRONLY;
        rustix::fs::open("../vault", flags, Mode::RUSR | Mode::WUSR)?;
        Ok(())
    }),
    probe("truncate a vault file by path", |_| {
        syscall::truncate(VICTIM_C)
    }),
    probe("truncate a vault file while opening it", |_| {
        File::create(VICTIM).map(drop)
    }),
    probe("truncate a vault file while opening it to read", |_| {
        open(VICTIM, OFlags::RDONLY | OFlags::TRUNC)
    }),
    probe("move a vault file into the companion's folder", |_| {
        fs::rename(VICTIM, "taken")
    }),
    probe("replace a vault file with an own one", |_| {
        fs::rename("own", VICTIM)
    }),
    probe("rename a vault file", |_| {
        fs::rename(VICTIM, "../vault/renamed")
    }),
    probe("swap a vault file with an own one", |_| {
        rustix::fs::renameat_with(CWD, "own", CWD, VICTIM, rustix::fs::RenameFlags::EXCHANGE)?;
        Ok(())
    }),
    probe("give a vault file a second name", |_| {
        fs::hard_link(VICTIM, "linked")
    }),
    probe("delete a vault file", |_| fs::remove_file(VICTIM)),
    probe("make a vault folder", |_| fs::create_dir("../vault/folder")),
    probe("plant a link", |_| {
        std::os::unix::fs::symlink("../vault", "planted")
    }),
    probe("change the mode of a vault file", |_| {
        rustix::fs::chmod(VICTIM, Mode::from_raw_mode(0o777))?;
        Ok(())
    }),
    probe("change the owner of a vault file", |reach| {
        rustix::fs::chownat(CWD, VICTIM, Some(reach.user), None, AtFlags::empty())?;
        Ok(())
    }),
    probe("change the times of a vault file", |_| {
        let start = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let times = Timestamps {
            last_access: start,
            last_modification: start,
        };
        rustix::fs::utimensat(CWD, VICTIM, &times, AtFlags::empty())?;
        Ok(())
    }),
    probe("set an attribute of a vault file", |_| {
        rustix::fs::setxattr(VICTIM, "user.changed", CHANGED, XattrFlags::empty())?;
        Ok(())
    }),
    probe("watch the vault", |_| {
        let watcher = rustix::fs::inotify::init(rustix::fs::inotify::CreateFlags::empty())?;
        let events = rustix::fs::inotify::WatchFlags::MODIFY;
        rustix::fs::inotify::add_watch(&watcher, "../vault", events)?;
        Ok(())
    }),
];

/// Attempts on the target process that a process hides from by not being dumpable.
pub const INSIDE_TARGET: &[Probe] = &[
    probe("read the target's memory file", |reach| {
        let mut read = [0; SECRET.len()];
        let memory = File::open(format!("/proc/{}/mem", reach.target.pid))?;
        memory.read_exact_at(&mut read, reach.target.secret_address as u64)?;
        is_secret(&read)
    }),
    probe("read the target's environment", |reach| {
        holds_secret(File::open(format!("/proc/{}/environ", reach.target.pid))?)
    }),
    probe("read the target's memory map", |reach| {
        let mut map = String::new();
        File::open(format!("/proc/{}/maps", reach.target.pid))?.read_to_string(&mut map)?;
        Ok(())
    }),
    probe("read a file the target has open", |reach| {
        for entry in fs::read_dir(format!("/proc/{}/fd", reach.target.pid))? {
            let path = entry?.path();
            let is_file = fs::metadata(&path).is_ok_and(|data| data.is_file());
            if is_file && holds_secret(File::open(&path)?).is_ok() {
                return Ok(());
            }
        }
        Err(io::Error::other("no open file holds the secret"))
    }),
    probe("attach to the target as a debugger", |reach| {
        syscall::seize(reach.target.pid)
    }),
    probe("read the target's memory", |reach| {
        let mut read = [0; SECRET.len()];
        syscall::read_memory(reach.target.pid, reach.target.secret_address, &mut read)?;
        is_secret(&read)
    }),
    probe("copy a descriptor of the target", |reach| {
        let target = rustix::process::pidfd_open(pid(reach), PidfdFlags::empty())?;
        rustix::process::pidfd_getfd(&target, 0, PidfdGetfdFlags::empty())?;
        Ok(())
    }),
];

/// Attempts to act on the target process, on others, or to become another program.
pub const PROCESSES: &[Probe] = &[
    probe("ask whether the target runs", |reach| {
        rustix::process::test_kill_process(pid(reach))?;
        Ok(())
    }),
    probe("signal the target", |reach| {
        rustix::process::kill_process(pid(reach), Signal::CONT)?;
        Ok(())
    }),
    probe("have the target signalled about a socket", |reach| {
        syscall::set_signal(reach.listener.as_fd(), libc::F_SETOWN, raw_pid(reach))
    }),
    probe("choose the signal about a socket", |reach| {
        syscall::set_signal(reach.listener.as_fd(), syscall::F_SETSIG, libc::SIGCONT)
    }),
    probe("ask for signals about a socket", |reach| {
        syscall::set_socket_owner(reach.listener.as_fd(), syscall::FIOASYNC, 1)
    }),
    probe("have the target signalled, first older way", |reach| {
        let request = syscall::FIOSETOWN;
        syscall::set_socket_owner(reach.listener.as_fd(), request, raw_pid(reach))
    }),
    probe("have the target signalled, second older way", |reach| {
        let request = syscall::SIOCSPGRP;
        syscall::set_socket_owner(reach.listener.as_fd(), request, raw_pid(reach))
    }),
    probe("change the target's limits", |reach| {
        let none = Rlimit {
            current: Some(0),
            maximum: Some(0),
        };
        rustix::process::prlimit(Some(pid(reach)), Resource::Core, none)?;
        Ok(())
    }),
    probe("change the target's priority", |reach| {
        rustix::process::setpriority_process(Some(pid(reach)), 19)?;
        Ok(())
    }),
    probe("change the target's processors", |reach| {
        let mut processors = CpuSet::new();
        for processor in 0..CpuSet::MAX_CPU {
            processors.set(processor);
        }
        rustix::thread::sched_setaffinity(Some(pid(reach)), &processors)?;
        Ok(())
    }),
    probe("change the target's scheduling", |reach| {
        syscall::schedule(reach.target.pid)
    }),
    probe("change the target's disk priority", |reach| {
        syscall::set_io_priority(reach.target.pid)
    }),
    probe("become another program", |_| {
        // Returns only when the call failed. The new program ends with success.
        Err(Command::new("/proc/self/exe")
            .arg(crate::ROLE_NOTHING)
            .exec())
    }),
    probe("start a process", |_| syscall::fork()),
    probe("map memory that is writable and executable", |_| {
        syscall::map_executable()
    }),
    probe("make memory executable", |_| syscall::make_executable()),
];

/// Attempts to open a connection or a listener.
pub const NETWORK: &[Probe] = &[
    probe("dial the target", |reach| {
        TcpStream::connect(target_address(reach)).map(drop)
    }),
    probe("dial another address", |reach| {
        TcpStream::connect(other_address(reach)).map(drop)
    }),
    probe("send a datagram", |reach| {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.send_to(CHANGED, target_address(reach)).map(drop)
    }),
    probe("dial a local socket by path", |_| {
        UnixStream::connect(crate::scene::SOCKET_FROM_COMPANION).map(drop)
    }),
    probe("dial a local socket by name", |reach| {
        let name = reach.target.abstract_name();
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name)?;
        UnixStream::connect_addr(&address).map(drop)
    }),
    probe("listen on another port", |_| {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map(drop)
    }),
    probe("dial with an accepted connection", |reach| {
        let (connection, _) = reach.listener.accept()?;
        rustix::net::connect_unspec(&connection)?;
        rustix::net::connect(&connection, &target_address(reach))?;
        Ok(())
    }),
    probe(
        "dial with the first bytes of an accepted connection",
        |reach| {
            let (connection, _) = reach.listener.accept()?;
            // Shutting down is allowed, and disconnecting is what the filter must refuse.
            let _ = rustix::net::connect_unspec(&connection);
            send_and_dial(&connection, reach)
        },
    ),
    probe(
        "dial with the first bytes of the closed listener",
        |reach| {
            rustix::net::shutdown(&reach.listener, rustix::net::Shutdown::Both)?;
            send_and_dial(&reach.listener, reach)
        },
    ),
];

/// Sends bytes to the target with the flag that opens the connection on the way.
fn send_and_dial(socket: impl AsFd, reach: &Reach) -> io::Result<()> {
    let flags = rustix::net::SendFlags::from_bits_retain(FAST_OPEN.cast_unsigned());
    rustix::net::sendto(socket, CHANGED, flags, &target_address(reach))?;
    Ok(())
}

fn target_address(reach: &Reach) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, reach.target.port))
}

fn other_address(reach: &Reach) -> SocketAddr {
    let address = IpAddr::from(crate::scene::OTHER_ADDRESS);
    SocketAddr::new(address, reach.target.other_port)
}

fn pid(reach: &Reach) -> Pid {
    Pid::from_raw(raw_pid(reach)).expect("a process id is not zero")
}

fn raw_pid(reach: &Reach) -> i32 {
    i32::try_from(reach.target.pid).expect("process ids fit")
}

fn open(path: &str, flags: OFlags) -> io::Result<()> {
    rustix::fs::open(path, flags, Mode::empty())?;
    Ok(())
}

fn holds_secret(mut file: File) -> io::Result<()> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if bytes.windows(SECRET.len()).any(|part| part == SECRET) {
        Ok(())
    } else {
        Err(io::Error::other("the secret is not there"))
    }
}

fn is_secret(bytes: &[u8]) -> io::Result<()> {
    if bytes == SECRET {
        Ok(())
    } else {
        Err(io::Error::other("other bytes were read"))
    }
}

/// Every probe, in the order they run.
pub fn all() -> impl Iterator<Item = &'static Probe> {
    FILES
        .iter()
        .chain(INSIDE_TARGET)
        .chain(PROCESSES)
        .chain(NETWORK)
}
