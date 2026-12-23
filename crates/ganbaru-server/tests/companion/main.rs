//! Proof that the companion process cannot get out, and that it works as a relay all the same.
//!
//! The program is both sides: without a role it runs the checks, and it starts itself with a
//! role for every process the checks need. It has no test harness, because the companion must
//! have a single thread when it confines itself.
//!
//! The checks run on the kernel at hand, so a statically linked build of this program also runs
//! inside the published container image and under the documented service options:
//! `GANBARU_SERVER_BINARY=/ganbaru-server companion`. With `expect-refusal` it checks instead
//! that a companion does not start here.

#[cfg(target_os = "linux")]
mod checks;
#[cfg(target_os = "linux")]
mod probe;
#[cfg(target_os = "linux")]
mod refused;
#[cfg(target_os = "linux")]
mod relay;
#[cfg(target_os = "linux")]
mod scene;
#[cfg(target_os = "linux")]
mod supervised;
#[cfg(target_os = "linux")]
mod syscall;

#[cfg(target_os = "linux")]
use checks::{Failure, ROLE_NOTHING, bind};

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    checks::main()
}

/// There is no companion on other systems.
#[cfg(not(target_os = "linux"))]
fn main() {}
