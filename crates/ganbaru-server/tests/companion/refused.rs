//! Calls that a confined companion must not reach at all. A call the filter refuses says that it
//! does not exist, whatever its arguments are.

use crate::syscall;
use std::process::ExitCode;

/// The bit that marks the x32 form of a call on x86_64.
#[cfg(target_arch = "x86_64")]
const X32: libc::c_long = 0x4000_0000;

macro_rules! calls {
    ($($name:ident),* $(,)?) => {
        &[$((stringify!($name), libc::$name)),*]
    };
}

const REFUSED: &[(&str, libc::c_long)] = calls![
    // New sockets, and messages that carry an address or descriptors.
    SYS_socket,
    SYS_connect,
    SYS_bind,
    SYS_listen,
    SYS_accept,
    SYS_sendmsg,
    SYS_sendmmsg,
    SYS_recvmsg,
    SYS_recvmmsg,
    SYS_setsockopt,
    SYS_io_uring_setup,
    SYS_io_uring_enter,
    SYS_io_uring_register,
    // Programs and processes.
    SYS_execve,
    SYS_execveat,
    SYS_clone3,
    SYS_wait4,
    SYS_waitid,
    SYS_unshare,
    SYS_setns,
    SYS_personality,
    // Other processes.
    SYS_ptrace,
    SYS_process_vm_readv,
    SYS_process_vm_writev,
    SYS_process_madvise,
    SYS_pidfd_open,
    SYS_pidfd_getfd,
    SYS_pidfd_send_signal,
    SYS_kcmp,
    SYS_kill,
    SYS_tkill,
    SYS_rt_sigqueueinfo,
    SYS_rt_tgsigqueueinfo,
    SYS_setpriority,
    SYS_sched_setaffinity,
    SYS_sched_setattr,
    SYS_sched_setparam,
    SYS_sched_setscheduler,
    SYS_ioprio_set,
    // Files by path, beyond what Landlock decides.
    SYS_openat2,
    SYS_truncate,
    SYS_fchmod,
    SYS_fchmodat,
    SYS_fchownat,
    SYS_fchown,
    SYS_utimensat,
    SYS_setxattr,
    SYS_lsetxattr,
    SYS_fsetxattr,
    SYS_removexattr,
    SYS_renameat2,
    SYS_linkat,
    SYS_symlinkat,
    SYS_mkdirat,
    SYS_mknodat,
    SYS_name_to_handle_at,
    SYS_open_by_handle_at,
    SYS_inotify_init1,
    SYS_inotify_add_watch,
    SYS_fanotify_init,
    SYS_fanotify_mark,
    SYS_memfd_create,
    SYS_chdir,
    SYS_fchdir,
    SYS_chroot,
    SYS_pivot_root,
    SYS_mount,
    SYS_umount2,
    // The kernel itself.
    SYS_bpf,
    SYS_perf_event_open,
    SYS_userfaultfd,
    SYS_add_key,
    SYS_request_key,
    SYS_keyctl,
    SYS_init_module,
    SYS_finit_module,
    SYS_kexec_load,
    SYS_reboot,
    SYS_acct,
    SYS_quotactl,
    SYS_syslog,
    SYS_seccomp,
    SYS_landlock_create_ruleset,
    SYS_shmget,
    SYS_shmat,
    SYS_msgget,
    SYS_semget,
    SYS_mq_open,
    SYS_setrlimit,
    SYS_setuid,
    SYS_setgid,
    SYS_setresuid,
    SYS_setsid,
    SYS_capset,
];

#[cfg(target_arch = "x86_64")]
const REFUSED_LEGACY: &[(&str, libc::c_long)] = calls![
    SYS_creat,
    SYS_link,
    SYS_symlink,
    SYS_mkdir,
    SYS_mknod,
    SYS_chmod,
    SYS_chown,
    SYS_lchown,
    SYS_utime,
    SYS_utimes,
    SYS_futimesat,
    SYS_inotify_init,
    SYS_uselib,
    SYS_modify_ldt,
    SYS_arch_prctl,
    SYS_ioperm,
    SYS_iopl,
];
#[cfg(not(target_arch = "x86_64"))]
const REFUSED_LEGACY: &[(&str, libc::c_long)] = &[];

fn is_missing(number: libc::c_long) -> bool {
    syscall::attempt(number).is_err_and(|error| error.raw_os_error() == Some(libc::ENOSYS))
}

/// Tries every call in this process. With `confined` each must be missing. Without it, a call
/// that is missing anyway is named, because its refusal proves nothing.
pub fn check(confined: bool) -> ExitCode {
    let calls: Vec<_> = REFUSED.iter().chain(REFUSED_LEGACY).collect();
    let mut wrong = Vec::new();
    for (name, number) in &calls {
        if is_missing(*number) != confined {
            wrong.push(*name);
        }
    }
    #[cfg(target_arch = "x86_64")]
    if confined {
        for call in [libc::SYS_read, libc::SYS_openat, libc::SYS_execve] {
            if !is_missing(X32 | call) {
                wrong.push("the x32 form of an allowed call");
            }
        }
    }
    if !confined {
        // Not every kernel is built with every call.
        eprintln!("calls this system does not have: {wrong:?}");
        return ExitCode::SUCCESS;
    }
    eprintln!("{} calls tried, answered: {wrong:?}", calls.len());
    if wrong.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
