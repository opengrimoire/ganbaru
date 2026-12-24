//! The system calls a confined relay may make.
//!
//! The list holds what the relay uses, recorded from its tests, and every other call fails with
//! [`REFUSED_ERRNO`], including calls that future kernels add. The C libraries take that error as
//! "this kernel does not have it" and use an older call.
//!
//! Some calls on the list do both harmless and harmful things. Their arguments are checked, as
//! far as the filter can see them: it sees numbers and not what a pointer points to.

use seccompiler::{
    BackendError, BpfProgram, SeccompAction, SeccompCmpArgLen as Length, SeccompCmpOp as Op,
    SeccompCondition, SeccompFilter, SeccompRule,
};
use std::collections::BTreeMap;

/// The error a refused call returns.
pub(super) const REFUSED_ERRNO: i32 = libc::ENOSYS;

/// Calls that act on memory, time, or threads of the process, or on descriptors it holds.
const PLAIN: &[i64] = &[
    // Descriptors.
    libc::SYS_read,
    libc::SYS_write,
    libc::SYS_writev,
    libc::SYS_pread64,
    libc::SYS_pwrite64,
    libc::SYS_close,
    libc::SYS_fstat,
    libc::SYS_fsync,
    libc::SYS_ftruncate,
    libc::SYS_flock,
    // Paths, where Landlock decides. It does not cover asking for the state of a file.
    libc::SYS_newfstatat,
    libc::SYS_statx,
    libc::SYS_getcwd,
    // Connections that already exist, and waiting for them.
    libc::SYS_accept4,
    libc::SYS_recvfrom,
    libc::SYS_shutdown,
    libc::SYS_getsockopt,
    libc::SYS_epoll_create1,
    libc::SYS_epoll_ctl,
    libc::SYS_epoll_pwait,
    libc::SYS_eventfd2,
    // Memory.
    libc::SYS_brk,
    libc::SYS_munmap,
    libc::SYS_mremap,
    libc::SYS_madvise,
    // Threads, time, and signals of the process.
    libc::SYS_futex,
    libc::SYS_set_robust_list,
    libc::SYS_rseq,
    libc::SYS_sched_yield,
    libc::SYS_clock_gettime,
    libc::SYS_clock_nanosleep,
    libc::SYS_nanosleep,
    libc::SYS_getpid,
    libc::SYS_gettid,
    libc::SYS_geteuid,
    libc::SYS_getrandom,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_sigaltstack,
    libc::SYS_restart_syscall,
    libc::SYS_exit,
    libc::SYS_exit_group,
];

/// Calls that x86_64 makes in their older form, and other architectures in the newer one.
#[cfg(target_arch = "x86_64")]
const PLAIN_OF_ARCHITECTURE: &[i64] = &[
    libc::SYS_unlink,
    libc::SYS_rename,
    libc::SYS_stat,
    libc::SYS_lstat,
    libc::SYS_epoll_wait,
];
#[cfg(not(target_arch = "x86_64"))]
const PLAIN_OF_ARCHITECTURE: &[i64] = &[libc::SYS_unlinkat, libc::SYS_renameat];

/// What an open may ask for besides reading or writing.
const OPEN_MODIFIERS: i32 = libc::O_CREAT
    | libc::O_EXCL
    | libc::O_TRUNC
    | libc::O_APPEND
    | libc::O_NONBLOCK
    | libc::O_CLOEXEC
    | libc::O_NOFOLLOW
    | libc::O_DIRECTORY
    | KERNEL_O_LARGEFILE;

/// The flag as the kernel defines it. Some C libraries pass it although their constant is zero.
#[cfg(target_arch = "aarch64")]
const KERNEL_O_LARGEFILE: i32 = 0o400_000;
#[cfg(not(target_arch = "aarch64"))]
const KERNEL_O_LARGEFILE: i32 = 0o100_000;

/// What starting a thread always asks for.
const THREAD_FLAGS: i32 = libc::CLONE_VM | libc::CLONE_SIGHAND | libc::CLONE_THREAD;
/// What starting a thread never asks for: another namespace, or a process.
const PROCESS_FLAGS: i32 = libc::CLONE_NEWNS
    | libc::CLONE_NEWCGROUP
    | libc::CLONE_NEWUTS
    | libc::CLONE_NEWIPC
    | libc::CLONE_NEWUSER
    | libc::CLONE_NEWPID
    | libc::CLONE_NEWNET
    | libc::CLONE_VFORK
    | libc::CLONE_PARENT
    | libc::CLONE_PTRACE;

/// A 32-bit argument that must equal `value` in the bits of `mask`.
fn bits(index: u8, mask: i32, value: i32) -> Result<SeccompCondition, BackendError> {
    SeccompCondition::new(
        index,
        Length::Dword,
        Op::MaskedEq(u64::from(mask.cast_unsigned())),
        u64::from(value.cast_unsigned()),
    )
}

/// A 32-bit argument that must equal `value`.
fn number(index: u8, value: i32) -> Result<SeccompCondition, BackendError> {
    bits(index, -1, value)
}

/// A pointer that must be null.
fn null(index: u8) -> Result<SeccompCondition, BackendError> {
    SeccompCondition::new(index, Length::Qword, Op::Eq, 0)
}

/// Rules that allow a call when argument `index` is one of `values`.
fn one_of(index: u8, values: &[i32]) -> Result<Vec<SeccompRule>, BackendError> {
    values
        .iter()
        .map(|value| SeccompRule::new(vec![number(index, *value)?]))
        .collect()
}

/// Rules for an open whose flags are argument `index`: reading, writing, or both, and none of
/// the flags left out of [`OPEN_MODIFIERS`]. The fourth access mode asks for neither, so
/// Landlock lets it pass anywhere, and the descriptor it gives still changes a file's mode.
fn open_flags(index: u8) -> Result<Vec<SeccompRule>, BackendError> {
    [libc::O_RDONLY, libc::O_WRONLY, libc::O_RDWR]
        .into_iter()
        .map(|access| SeccompRule::new(vec![bits(index, !OPEN_MODIFIERS, access)?]))
        .collect()
}

/// The calls allowed only with some arguments, and the rules, one of which must hold.
fn checked() -> Result<Vec<(i64, Vec<SeccompRule>)>, BackendError> {
    let not_executable = |index| -> Result<Vec<SeccompRule>, BackendError> {
        Ok(vec![SeccompRule::new(vec![bits(
            index,
            libc::PROT_EXEC,
            0,
        )?])?])
    };
    let own_pid = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    #[allow(unused_mut, reason = "only x86_64 has the older form")]
    let mut calls = vec![
        (libc::SYS_openat, open_flags(2)?),
        (libc::SYS_mmap, not_executable(2)?),
        (libc::SYS_mprotect, not_executable(2)?),
        (
            libc::SYS_clone,
            vec![SeccompRule::new(vec![bits(
                0,
                THREAD_FLAGS | PROCESS_FLAGS,
                THREAD_FLAGS,
            )?])?],
        ),
        // Sending without an address, and without the flag that opens a connection.
        (
            libc::SYS_sendto,
            vec![SeccompRule::new(vec![
                bits(3, !libc::MSG_NOSIGNAL, 0)?,
                null(4)?,
            ])?],
        ),
        // Without the commands that choose who gets a signal when a descriptor is ready.
        (
            libc::SYS_fcntl,
            one_of(
                1,
                &[
                    libc::F_GETFD,
                    libc::F_SETFD,
                    libc::F_GETFL,
                    libc::F_DUPFD_CLOEXEC,
                    libc::F_GETLK,
                    libc::F_SETLK,
                ],
            )?,
        ),
        (
            libc::SYS_ioctl,
            vec![SeccompRule::new(vec![SeccompCondition::new(
                1,
                Length::Dword,
                Op::Eq,
                FIONBIO,
            )?])?],
        ),
        (libc::SYS_prctl, one_of(0, &[libc::PR_SET_NAME])?),
        // Reading an own limit, not setting one.
        (
            libc::SYS_prlimit64,
            vec![SeccompRule::new(vec![number(0, 0)?, null(2)?])?],
        ),
        (libc::SYS_tgkill, one_of(0, &[own_pid])?),
        // The async runtime makes itself a pair. A stream pair reaches nothing else.
        (
            libc::SYS_socketpair,
            vec![SeccompRule::new(vec![
                number(0, libc::AF_UNIX)?,
                bits(
                    1,
                    !(libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK),
                    libc::SOCK_STREAM,
                )?,
            ])?],
        ),
        // Sending small packets at once, the one setting a connection gets.
        (
            libc::SYS_setsockopt,
            vec![SeccompRule::new(vec![
                number(1, libc::IPPROTO_TCP)?,
                number(2, libc::TCP_NODELAY)?,
            ])?],
        ),
    ];
    #[cfg(target_arch = "x86_64")]
    calls.push((libc::SYS_open, open_flags(1)?));
    Ok(calls)
}

/// The request that makes a descriptor blocking or not, as the kernel compares it.
const FIONBIO: u64 = 0x5421;

/// The filter for the running architecture and process. It fails on an architecture the filter
/// library does not know.
pub(super) fn filter() -> Result<BpfProgram, BackendError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = PLAIN
        .iter()
        .chain(PLAIN_OF_ARCHITECTURE)
        .map(|call| (*call, Vec::new()))
        .collect();
    rules.extend(checked()?);
    SeccompFilter::new(
        rules,
        SeccompAction::Errno(REFUSED_ERRNO.cast_unsigned()),
        SeccompAction::Allow,
        std::env::consts::ARCH.try_into()?,
    )?
    .try_into()
}
