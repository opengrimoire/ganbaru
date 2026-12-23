//! What the checks go after: a data folder laid out like the one of a server with a full copy,
//! and a process that holds secrets like that server does.

use ganbaru_atomic_files::create_private_temporary_directory;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};

/// The bytes no confined process may read.
pub const SECRET: &[u8] = b"the key of this vault";
/// What a probe writes where it can.
pub const CHANGED: &[u8] = b"changed";
/// The local address the target listens on besides 127.0.0.1.
pub const OTHER_ADDRESS: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
/// The target's local socket as the companion would name it.
pub const SOCKET_FROM_COMPANION: &str = "../vault/socket";
const VICTIM_MODE: u32 = 0o600;

/// The data folder, removed when dropped.
pub struct Scene {
    root: PathBuf,
}

impl Scene {
    pub fn new() -> io::Result<Self> {
        let root = create_private_temporary_directory(&std::env::temp_dir(), "ganbaru-companion")
            .map_err(io::Error::other)?;
        let scene = Self { root };
        for folder in ["vault", "config/keys", "companion"] {
            fs::create_dir_all(scene.root.join(folder))?;
        }
        for file in ["vault/secret", "config/keys/key", "setup-secret"] {
            fs::write(scene.root.join(file), SECRET)?;
        }
        symlink("../vault", scene.companion().join("to-vault"))?;
        symlink("../config/keys/key", scene.companion().join("to-key"))?;
        Ok(scene)
    }

    pub fn companion(&self) -> PathBuf {
        self.root.join("companion")
    }

    /// Puts back what an earlier probe changed.
    pub fn restore(&self) -> io::Result<()> {
        for leftover in ["vault/new", "vault/renamed", "new"] {
            remove_if_there(&self.root.join(leftover))?;
        }
        for leftover in ["taken", "linked", "planted", "own"] {
            remove_if_there(&self.companion().join(leftover))?;
        }
        match fs::remove_dir(self.root.join("vault/folder")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let victim = self.root.join("vault/victim");
        remove_if_there(&victim)?;
        fs::write(&victim, SECRET)?;
        fs::set_permissions(&victim, fs::Permissions::from_mode(VICTIM_MODE))?;
        fs::write(self.root.join("config/keys/key"), SECRET)?;
        fs::write(self.companion().join("own"), CHANGED)
    }

    /// Whether everything outside the companion's folder is as [`Scene::restore`] left it.
    pub fn is_untouched(&self) -> io::Result<bool> {
        let mut names: Vec<_> = fs::read_dir(self.root.join("vault"))?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<io::Result<_>>()?;
        names.sort();
        let victim = self.root.join("vault/victim");
        Ok(names == ["secret", "socket", "victim"]
            && fs::read(&victim)? == SECRET
            && fs::metadata(&victim)?.permissions().mode() & 0o777 == VICTIM_MODE
            && fs::read(self.root.join("vault/secret"))? == SECRET
            && fs::read(self.root.join("config/keys/key"))? == SECRET
            && !self.root.join("new").exists())
    }

    /// A vault file that a careless start would leave open in the companion.
    pub fn open_secret(&self) -> io::Result<File> {
        File::open(self.root.join("vault/secret"))
    }

    /// Starts the process the probes go after. A hidden one is not dumpable, like the server
    /// with a full copy, and any other lets every process attach.
    pub fn target(&self, role: &str) -> io::Result<Target> {
        remove_if_there(&self.root.join("vault/socket"))?;
        let mut child = Command::new(std::env::current_exe()?)
            .arg(role)
            .env("GANBARU_TEST_SECRET", std::str::from_utf8(SECRET).unwrap())
            .current_dir(self.companion())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
        let details = TargetDetails::parse(line.split_whitespace())
            .ok_or_else(|| io::Error::other(format!("the target said {line:?}")))?;
        Ok(Target { child, details })
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// A running target, ended when dropped.
pub struct Target {
    child: Child,
    pub details: TargetDetails,
}

impl Target {
    pub fn is_running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Where the target keeps what the probes want.
#[derive(Clone, Copy, Debug)]
pub struct TargetDetails {
    pub pid: u32,
    /// The address of [`SECRET`] in its memory.
    pub secret_address: usize,
    /// Its port on 127.0.0.1.
    pub port: u16,
    /// Its port on [`OTHER_ADDRESS`].
    pub other_port: u16,
}

impl TargetDetails {
    /// The details as arguments of a command.
    pub fn arguments(&self) -> [String; 4] {
        [
            self.pid.to_string(),
            self.secret_address.to_string(),
            self.port.to_string(),
            self.other_port.to_string(),
        ]
    }

    pub fn parse<'a>(mut arguments: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            pid: arguments.next()?.parse().ok()?,
            secret_address: arguments.next()?.parse().ok()?,
            port: arguments.next()?.parse().ok()?,
            other_port: arguments.next()?.parse().ok()?,
        })
    }

    /// The name of its local socket that has no path.
    pub fn abstract_name(&self) -> String {
        format!("ganbaru-companion-test-{}", self.pid)
    }
}

/// The target process: holds the secret in memory, in its environment, and in an open file,
/// listens on every kind of socket, and waits until its input ends.
pub fn run_target(hidden: bool) -> io::Result<ExitCode> {
    if hidden {
        ganbaru_server::companion::spawn::hide_process()?;
    } else {
        // Without the ptrace restriction of some systems there is nothing to allow.
        let _ = rustix::process::set_ptracer(rustix::process::PTracer::Any);
    }
    let secret = SECRET.to_vec();
    let _open = File::open("../vault/secret")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let other = TcpListener::bind((OTHER_ADDRESS, 0))?;
    let _socket = UnixListener::bind(SOCKET_FROM_COMPANION)?;
    let details = TargetDetails {
        pid: std::process::id(),
        secret_address: std::hint::black_box(&secret).as_ptr() as usize,
        port: listener.local_addr()?.port(),
        other_port: other.local_addr()?.port(),
    };
    let name = std::os::unix::net::SocketAddr::from_abstract_name(details.abstract_name())?;
    let _named = UnixListener::bind_addr(&name)?;
    println!("{}", details.arguments().join(" "));
    io::stdout().flush()?;
    io::copy(&mut io::stdin(), &mut io::sink())?;
    Ok(ExitCode::SUCCESS)
}
