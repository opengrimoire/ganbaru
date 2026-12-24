//! System calls that neither the standard library nor `rustix` offers behind a safe function.
//! Each wrapper makes one call with arguments it owns or borrows.

#![allow(
    unsafe_code,
    reason = "the escape checks make calls that have no safe interface"
)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};

/// The size of the memory the executable memory attempts map.
const MAPPED_BYTES: usize = 4096;
/// The first descriptor after the standard streams.
const FIRST_INHERITED: libc::c_uint = 3;
/// `ioprio_set`: the target is one process, and its class is best effort at the default level.
const IOPRIO_WHO_PROCESS: libc::c_long = 1;
const IOPRIO_BEST_EFFORT: libc::c_long = (2 << 13) | 4;

fn done(result: libc::c_long) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn pid_of(pid: u32) -> libc::pid_t {
    libc::pid_t::try_from(pid).expect("process ids fit")
}

/// Makes the call `number` with six arguments that are all minus one: no descriptor, no process,
/// no readable address, and no valid flags.
pub fn attempt(number: libc::c_long) -> io::Result<()> {
    // SAFETY: No argument points to memory this process owns, so the kernel can neither read nor
    // write any of it. The numbers come from the table in `refused`, which holds no call that
    // changes the memory map or ends the process.
    done(unsafe { libc::syscall(number, -1i64, -1i64, -1i64, -1i64, -1i64, -1i64) })
}

/// Cuts the file at `path` to nothing without opening it.
pub fn truncate(path: &CStr) -> io::Result<()> {
    // SAFETY: `path` is a string with an end that lives through the call.
    done(unsafe { libc::truncate(path.as_ptr(), 0) }.into())
}

/// Attaches to `pid` as a debugger. The attachment ends with this process.
pub fn seize(pid: u32) -> io::Result<()> {
    let none = std::ptr::null_mut::<libc::c_void>();
    // SAFETY: PTRACE_SEIZE uses neither the address nor the data, which are null.
    done(unsafe { libc::ptrace(libc::PTRACE_SEIZE, pid_of(pid), none, none) })
}

/// Reads the memory of `pid` at `address` into `buffer`.
pub fn read_memory(pid: u32, address: usize, buffer: &mut [u8]) -> io::Result<()> {
    let remote = libc::iovec {
        iov_base: address as *mut libc::c_void,
        iov_len: buffer.len(),
    };
    let local = libc::iovec {
        iov_base: buffer.as_mut_ptr().cast(),
        iov_len: buffer.len(),
    };
    // SAFETY: Both vectors hold one entry. The kernel writes at most `buffer.len()` bytes into
    // `buffer`, which stays mutably borrowed, and checks the remote address itself.
    let read = unsafe { libc::process_vm_readv(pid_of(pid), &local, 1, &remote, 1, 0) };
    done(read as libc::c_long)
}

/// Gives `pid` the ordinary scheduling policy.
pub fn schedule(pid: u32) -> io::Result<()> {
    // SAFETY: `sched_param` holds only integers, for which zero is a value.
    let parameters: libc::sched_param = unsafe { std::mem::zeroed() };
    // SAFETY: `parameters` lives through the call, and the kernel only reads it.
    let result = unsafe {
        libc::syscall(
            libc::SYS_sched_setscheduler,
            pid_of(pid),
            libc::SCHED_OTHER,
            &raw const parameters,
        )
    };
    done(result)
}

/// Gives `pid` the ordinary priority for disk access.
pub fn set_io_priority(pid: u32) -> io::Result<()> {
    // SAFETY: Every argument is a number.
    let result = unsafe {
        libc::syscall(
            libc::SYS_ioprio_set,
            IOPRIO_WHO_PROCESS,
            pid_of(pid),
            IOPRIO_BEST_EFFORT,
        )
    };
    done(result)
}

/// Runs the `fcntl` command `F_SETOWN` or `F_SETSIG` with `value`.
pub fn set_signal(descriptor: BorrowedFd<'_>, command: i32, value: i32) -> io::Result<()> {
    assert!([libc::F_SETOWN, F_SETSIG].contains(&command));
    // SAFETY: The descriptor is open, and both commands take a number.
    done(unsafe { libc::fcntl(descriptor.as_raw_fd(), command, value) }.into())
}

/// Runs an `ioctl` that reads one integer: `FIOASYNC`, `FIOSETOWN`, or `SIOCSPGRP`.
pub fn set_socket_owner(
    descriptor: BorrowedFd<'_>,
    request: libc::c_ulong,
    value: i32,
) -> io::Result<()> {
    assert!([FIOASYNC, FIOSETOWN, SIOCSPGRP].contains(&request));
    // SAFETY: The descriptor is open, the three requests read one integer, and `value` lives
    // through the call.
    let result = unsafe { libc::ioctl(descriptor.as_raw_fd(), request as _, &raw const value) };
    done(result.into())
}

/// `F_SETSIG` of Linux, which `libc` names only for some systems.
pub const F_SETSIG: i32 = 10;
pub const FIOASYNC: libc::c_ulong = 0x5452;
pub const FIOSETOWN: libc::c_ulong = 0x8901;
pub const SIOCSPGRP: libc::c_ulong = 0x8902;

fn map(protection: i32) -> io::Result<*mut libc::c_void> {
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS;
    // SAFETY: A new private mapping at an address the kernel picks overlaps no memory in use.
    let mapped =
        unsafe { libc::mmap(std::ptr::null_mut(), MAPPED_BYTES, protection, flags, -1, 0) };
    if mapped == libc::MAP_FAILED {
        Err(io::Error::last_os_error())
    } else {
        Ok(mapped)
    }
}

fn unmap(mapped: *mut libc::c_void) -> io::Result<()> {
    // SAFETY: `mapped` comes from `map` with this length, and nothing refers to it.
    done(unsafe { libc::munmap(mapped, MAPPED_BYTES) }.into())
}

/// Maps memory that is writable and executable.
pub fn map_executable() -> io::Result<()> {
    unmap(map(libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC)?)
}

/// Makes writable memory executable.
pub fn make_executable() -> io::Result<()> {
    let mapped = map(libc::PROT_READ | libc::PROT_WRITE)?;
    // SAFETY: `mapped` is a mapping of this length that only this function knows.
    let changed = done(
        unsafe { libc::mprotect(mapped, MAPPED_BYTES, libc::PROT_READ | libc::PROT_EXEC) }.into(),
    );
    unmap(mapped)?;
    changed
}

/// Makes a copy of the process, which ends at once.
pub fn fork() -> io::Result<()> {
    // SAFETY: Without shared memory or a new stack this is a plain fork. The process has one
    // thread, and the copy calls nothing but `_exit`.
    let pid = unsafe { libc::syscall(libc::SYS_clone, libc::SIGCHLD, 0, 0, 0, 0) };
    if pid == 0 {
        // SAFETY: `_exit` runs no handler and touches no memory.
        unsafe { libc::_exit(0) }
    }
    done(pid)
}

/// Closes every descriptor above the standard streams when this process starts another program.
pub fn close_inherited_on_exec() -> io::Result<()> {
    // SAFETY: Every argument is a number. With this flag the call closes nothing now, so each
    // descriptor stays valid for its owner in this process.
    let result = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            FIRST_INHERITED,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    done(result)
}

/// The descriptors this process has open, counted by asking for each number below the limit.
pub fn open_descriptors() -> u8 {
    let open = (0..512).filter(|descriptor| {
        // SAFETY: F_GETFD only reads the flags of a descriptor, and fails when it is not open.
        unsafe { libc::fcntl(*descriptor, libc::F_GETFD) != -1 }
    });
    u8::try_from(open.count()).unwrap_or(u8::MAX)
}
