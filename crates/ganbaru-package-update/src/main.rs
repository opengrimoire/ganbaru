//! Root-run helper that upgrades the installed Ganbaru package with the system package manager.
//!
//! Packaged Linux builds run it through `pkexec` under the polkit policy that names its
//! installed path. See [`ganbaru_package_update`] for the accepted arguments, the fixed
//! commands, and the exit statuses. On success it prints nothing; on failure it prints one
//! message to stderr.

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    match ganbaru_package_update::run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(error.exit_status())
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("the package update helper is available only on Linux");
    ExitCode::FAILURE
}
