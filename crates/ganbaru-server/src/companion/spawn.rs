//! Starting the companion process.

use std::io;
use std::net::TcpListener;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The name the process list shows, because [`own_program`] is a link in `/proc`.
const PROCESS_NAME: &str = "ganbaru-server";

/// A companion that was started and has not reported yet.
#[derive(Debug)]
pub struct Started {
    /// The process, with its error output piped.
    pub child: Child,
    /// The anchor's end of the control socket. The companion ends when it closes.
    pub control: UnixStream,
}

/// The running binary, also after an update replaced the file it was started from.
pub fn own_program() -> &'static Path {
    Path::new("/proc/self/exe")
}

/// Starts `program` with `arguments` as the companion that works in `directory` and accepts
/// connections on `listener`.
///
/// The child gets an empty environment and three descriptors: the listener as input, the control
/// socket as output, and a pipe for errors. The caller owns `listener` and closes its copy by
/// dropping it, because the port stays bound while any copy is open.
pub fn start(
    program: &Path,
    arguments: &[&str],
    directory: &Path,
    listener: &TcpListener,
) -> io::Result<Started> {
    let (control, companion_control) = UnixStream::pair()?;
    // The command owns the child's ends and closes them when this function returns, so the
    // socket reports its end as soon as the companion is gone.
    let child = Command::new(program)
        .arg0(PROCESS_NAME)
        .args(arguments)
        .env_clear()
        .current_dir(directory)
        .stdin(Stdio::from(OwnedFd::from(listener.try_clone()?)))
        .stdout(Stdio::from(OwnedFd::from(companion_control)))
        .stderr(Stdio::piped())
        .spawn()?;
    Ok(Started { child, control })
}

/// Keeps other processes of the same user, the companion included, from reading the memory,
/// environment, and descriptors of this one. A process this one starts is not hidden.
pub fn hide_process() -> io::Result<()> {
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    Ok(())
}
