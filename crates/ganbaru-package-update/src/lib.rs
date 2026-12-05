//! Upgrade of the installed Ganbaru package by the root-run `ganbaru-package-update` helper.
//!
//! Packaged Linux builds run the helper through `pkexec` under the polkit action that names
//! its installed path and [`HELPER_ARGUMENT`]. The helper accepts only that argument and one
//! [`PackageManager`] name, so the authorization prompt can never be turned into an arbitrary
//! command: it checks that the named manager is installed at a fixed root-owned path and that
//! the `ganbaru` package is registered in its database, then runs fixed non-interactive commands
//! with a cleared environment. The crate uses only the standard library, so no GUI or network
//! library code runs as root.

use std::ffi::OsString;
use std::fmt;

/// Installed path of the helper, which the polkit policy names.
pub const HELPER_PATH: &str = "/usr/lib/ganbaru/ganbaru-package-update";
/// First helper argument, which the polkit policy requires.
pub const HELPER_ARGUMENT: &str = "--upgrade-ganbaru-package";
/// Name of the package the helper upgrades.
pub const PACKAGE_NAME: &str = "ganbaru";

/// Exit status when the arguments are not exactly [`HELPER_ARGUMENT`] and a manager name.
pub const EXIT_USAGE: u8 = 2;
/// Exit status when the helper does not run as root.
pub const EXIT_NOT_ROOT: u8 = 3;
/// Exit status when the named package manager is not installed at a trusted path.
pub const EXIT_MANAGER_UNAVAILABLE: u8 = 4;
/// Exit status when the package manager does not list the `ganbaru` package as installed.
pub const EXIT_PACKAGE_NOT_INSTALLED: u8 = 5;
/// Exit status when a package manager command could not start or failed.
pub const EXIT_COMMAND_FAILED: u8 = 6;

/// Most stderr lines a failure message carries, counted from the end.
const MAX_DETAIL_LINES: usize = 12;
/// Most bytes a failure message carries, counted from the end.
const MAX_DETAIL_BYTES: usize = 2000;

/// A system package manager the helper can upgrade Ganbaru with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    /// Debian, Ubuntu, and derivatives, through `apt-get` and `dpkg-query`.
    Apt,
    /// Fedora, RHEL, and derivatives, through `dnf` and `rpm`.
    Dnf,
    /// openSUSE and SUSE, through `zypper` and `rpm`.
    Zypper,
}

impl PackageManager {
    /// The argument that names this manager on the helper command line.
    pub const fn argument(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            Self::Dnf => "dnf",
            Self::Zypper => "zypper",
        }
    }

    /// Parses a manager argument; anything but an exact known name is refused.
    pub fn from_argument(argument: &str) -> Option<Self> {
        [Self::Apt, Self::Dnf, Self::Zypper]
            .into_iter()
            .find(|manager| manager.argument() == argument)
    }

    /// The query that tells whether the package database lists `ganbaru` as installed.
    pub fn installed_query(self) -> Step {
        match self {
            Self::Apt => Step {
                label: "dpkg-query",
                program: "/usr/bin/dpkg-query",
                arguments: &["--show", "--showformat=${Status}", PACKAGE_NAME],
                environment: &[],
                accepted_statuses: &[],
            },
            Self::Dnf | Self::Zypper => Step {
                label: "rpm query",
                program: "/usr/bin/rpm",
                arguments: &["--query", PACKAGE_NAME],
                environment: &[],
                accepted_statuses: &[],
            },
        }
    }

    /// The commands that refresh package metadata and upgrade `ganbaru`, in order. None of
    /// them installs the package when it is missing or prompts for input.
    pub fn upgrade_steps(self) -> &'static [Step] {
        match self {
            Self::Apt => &[
                Step {
                    label: "apt-get update",
                    program: "/usr/bin/apt-get",
                    arguments: &["--quiet", "--option", "DPkg::Lock::Timeout=120", "update"],
                    environment: &[("DEBIAN_FRONTEND", "noninteractive")],
                    accepted_statuses: &[],
                },
                Step {
                    label: "apt-get install",
                    program: "/usr/bin/apt-get",
                    arguments: &[
                        "--quiet",
                        "--assume-yes",
                        "--option",
                        "DPkg::Lock::Timeout=120",
                        "--option",
                        "Dpkg::Options::=--force-confdef",
                        "--option",
                        "Dpkg::Options::=--force-confold",
                        "install",
                        "--only-upgrade",
                        PACKAGE_NAME,
                    ],
                    environment: &[("DEBIAN_FRONTEND", "noninteractive")],
                    accepted_statuses: &[],
                },
            ],
            Self::Dnf => &[Step {
                label: "dnf upgrade",
                program: "/usr/bin/dnf",
                arguments: &["--assumeyes", "--refresh", "upgrade", PACKAGE_NAME],
                environment: &[],
                accepted_statuses: &[],
            }],
            Self::Zypper => &[
                // A repository that fails to refresh is skipped (status 106) so an unrelated
                // broken repository does not block the update; the Ganbaru repository refreshes
                // again during the update because its file sets `autorefresh=1`.
                Step {
                    label: "zypper refresh",
                    program: "/usr/bin/zypper",
                    arguments: &["--non-interactive", "refresh"],
                    environment: &[],
                    accepted_statuses: &[106],
                },
                // Statuses 102 and 103 report a successful update that asks for a reboot or a
                // zypper restart.
                Step {
                    label: "zypper update",
                    program: "/usr/bin/zypper",
                    arguments: &["--non-interactive", "update", PACKAGE_NAME],
                    environment: &[],
                    accepted_statuses: &[102, 103],
                },
            ],
        }
    }

    /// Whether the installed query output lists the package as installed. `rpm --query`
    /// reports through its exit status, so any successful output counts.
    pub fn query_reports_installed(self, stdout: &str) -> bool {
        match self {
            Self::Apt => stdout.trim() == "install ok installed",
            Self::Dnf | Self::Zypper => true,
        }
    }
}

impl fmt::Display for PackageManager {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.argument())
    }
}

/// One fixed command the helper runs as root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Name of the command in error messages.
    pub label: &'static str,
    /// Absolute path of the program; it must be a root-owned file in a root-owned folder.
    pub program: &'static str,
    /// Arguments, fixed at compile time.
    pub arguments: &'static [&'static str],
    /// Variables added to the cleared environment besides the fixed `PATH`, `HOME`, and locale.
    pub environment: &'static [(&'static str, &'static str)],
    /// Nonzero exit statuses that still mean the step succeeded.
    pub accepted_statuses: &'static [i32],
}

impl Step {
    /// Whether an exit with `status` (`None` for a signal) counts as success.
    pub fn succeeded(&self, status: Option<i32>) -> bool {
        status.is_some_and(|code| code == 0 || self.accepted_statuses.contains(&code))
    }
}

/// Why the helper did not upgrade the package. Each kind maps to its own exit status.
#[derive(Debug, PartialEq, Eq)]
pub enum HelperError {
    /// The arguments were not [`HELPER_ARGUMENT`] and one manager name.
    Usage(&'static str),
    /// The helper is not running as root.
    NotRoot,
    /// A program the manager needs is missing or another account could replace it.
    ManagerUnavailable {
        manager: PackageManager,
        program: &'static str,
    },
    /// The manager's database does not list `ganbaru` as installed.
    PackageNotInstalled { manager: PackageManager },
    /// A command could not be started.
    CommandNotStarted { label: &'static str, error: String },
    /// A command exited unsuccessfully; `status` is `None` when a signal ended it.
    CommandFailed {
        label: &'static str,
        status: Option<i32>,
        detail: String,
    },
}

impl HelperError {
    /// The process exit status for this error. It is never 126 or 127, which `pkexec` uses
    /// for a dismissed or failed authentication.
    pub fn exit_status(&self) -> u8 {
        match self {
            Self::Usage(_) => EXIT_USAGE,
            Self::NotRoot => EXIT_NOT_ROOT,
            Self::ManagerUnavailable { .. } => EXIT_MANAGER_UNAVAILABLE,
            Self::PackageNotInstalled { .. } => EXIT_PACKAGE_NOT_INSTALLED,
            Self::CommandNotStarted { .. } | Self::CommandFailed { .. } => EXIT_COMMAND_FAILED,
        }
    }
}

impl fmt::Display for HelperError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(reason) => write!(
                formatter,
                "{reason}; usage: ganbaru-package-update {HELPER_ARGUMENT} <apt|dnf|zypper>"
            ),
            Self::NotRoot => formatter.write_str("the package update helper must run as root"),
            Self::ManagerUnavailable { manager, program } => write!(
                formatter,
                "{manager} is unavailable: {program} is missing or not owned by root"
            ),
            Self::PackageNotInstalled { manager } => write!(
                formatter,
                "the {PACKAGE_NAME} package is not installed through {manager}"
            ),
            Self::CommandNotStarted { label, error } => {
                write!(formatter, "{label} could not start: {error}")
            }
            Self::CommandFailed {
                label,
                status,
                detail,
            } => {
                match status {
                    Some(code) => write!(formatter, "{label} failed with exit status {code}")?,
                    None => write!(formatter, "{label} was stopped by a signal")?,
                }
                if detail.is_empty() {
                    Ok(())
                } else {
                    write!(formatter, ": {detail}")
                }
            }
        }
    }
}

/// Parses the helper arguments after the program name: exactly [`HELPER_ARGUMENT`] followed
/// by one manager name.
pub fn parse_arguments(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<PackageManager, HelperError> {
    let mut arguments = arguments.into_iter();
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new(HELPER_ARGUMENT)) {
        return Err(HelperError::Usage(
            "the first argument is not the helper flag",
        ));
    }
    let manager = arguments
        .next()
        .ok_or(HelperError::Usage("the package manager is missing"))?;
    if arguments.next().is_some() {
        return Err(HelperError::Usage("unexpected extra arguments"));
    }
    manager
        .to_str()
        .and_then(PackageManager::from_argument)
        .ok_or(HelperError::Usage("the package manager is not supported"))
}

/// The last lines of a command's error output, or of its standard output when the error
/// output is empty, bounded so a failure message stays readable.
pub fn failure_detail(stderr: &[u8], stdout: &[u8]) -> String {
    let bytes = if stderr.iter().all(u8::is_ascii_whitespace) {
        stdout
    } else {
        stderr
    };
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let detail = lines[lines.len().saturating_sub(MAX_DETAIL_LINES)..].join("\n");
    if detail.len() <= MAX_DETAIL_BYTES {
        return detail;
    }
    let mut start = detail.len() - MAX_DETAIL_BYTES;
    while !detail.is_char_boundary(start) {
        start += 1;
    }
    detail[start..].to_string()
}

/// Runs the request in the process arguments: checks root, the manager, and the installed
/// package, then runs each upgrade step and stops at the first failure.
#[cfg(target_os = "linux")]
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), HelperError> {
    let manager = parse_arguments(arguments)?;
    if !linux::effective_user_is_root() {
        return Err(HelperError::NotRoot);
    }
    let query = manager.installed_query();
    let steps = manager.upgrade_steps();
    for program in std::iter::once(query.program).chain(steps.iter().map(|step| step.program)) {
        if !linux::root_controlled_program(program) {
            return Err(HelperError::ManagerUnavailable { manager, program });
        }
    }
    let installed = linux::output(&query)?;
    if !installed.status.success()
        || !manager.query_reports_installed(&String::from_utf8_lossy(&installed.stdout))
    {
        return Err(HelperError::PackageNotInstalled { manager });
    }
    for step in steps {
        let output = linux::output(step)?;
        if !step.succeeded(output.status.code()) {
            return Err(HelperError::CommandFailed {
                label: step.label,
                status: output.status.code(),
                detail: failure_detail(&output.stderr, &output.stdout),
            });
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};

    use super::{HelperError, Step};

    /// Fixed `PATH` for every command the helper runs.
    const SYSTEM_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

    /// Whether the effective user is root, read from `/proc` so the crate needs no libc.
    pub(super) fn effective_user_is_root() -> bool {
        let Ok(status) = fs::read_to_string("/proc/self/status") else {
            return false;
        };
        status.lines().find_map(|line| {
            line.strip_prefix("Uid:")?
                .split_whitespace()
                .nth(1)?
                .parse::<u32>()
                .ok()
        }) == Some(0)
    }

    /// Whether `path` resolves to a regular file in a folder, both owned by root and not
    /// writable by group or others, so the helper never runs a binary another account planted.
    pub(super) fn root_controlled_program(path: &str) -> bool {
        let Ok(resolved) = Path::new(path).canonicalize() else {
            return false;
        };
        let (Ok(file), Some(Ok(folder))) = (
            resolved.symlink_metadata(),
            resolved.parent().map(Path::symlink_metadata),
        ) else {
            return false;
        };
        file.is_file() && root_controlled(&file) && folder.is_dir() && root_controlled(&folder)
    }

    fn root_controlled(metadata: &fs::Metadata) -> bool {
        metadata.uid() == 0 && metadata.mode() & 0o022 == 0
    }

    /// Runs `step` with no input and a cleared environment, and collects its output.
    pub(super) fn output(step: &Step) -> Result<Output, HelperError> {
        Command::new(step.program)
            .args(step.arguments)
            .env_clear()
            .env("PATH", SYSTEM_PATH)
            .env("HOME", "/root")
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .envs(step.environment.iter().copied())
            .current_dir("/")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| HelperError::CommandNotStarted {
                label: step.label,
                error: error.to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn each_supported_manager_is_accepted_after_the_helper_flag() {
        for manager in [
            PackageManager::Apt,
            PackageManager::Dnf,
            PackageManager::Zypper,
        ] {
            assert_eq!(
                parse_arguments(arguments(&[HELPER_ARGUMENT, manager.argument()])),
                Ok(manager)
            );
        }
    }

    #[test]
    fn requests_without_the_flag_or_with_other_values_are_refused() {
        for request in [
            &[][..],
            &["apt"],
            &["--manage-linking-firewall", "apt"],
            &[HELPER_ARGUMENT],
            &[HELPER_ARGUMENT, "pacman"],
            &[HELPER_ARGUMENT, "APT"],
            &[HELPER_ARGUMENT, "apt "],
            &[HELPER_ARGUMENT, ""],
            &[HELPER_ARGUMENT, "apt", "ganbaru"],
            &[
                HELPER_ARGUMENT,
                "apt",
                "--",
                "-o",
                "APT::Update::Pre-Invoke::=sh",
            ],
        ] {
            let error = parse_arguments(arguments(request)).expect_err("request is refused");
            assert_eq!(error.exit_status(), EXIT_USAGE, "{request:?}");
        }
    }

    #[test]
    fn no_error_uses_the_statuses_pkexec_reserves() {
        let errors = [
            HelperError::Usage("x"),
            HelperError::NotRoot,
            HelperError::ManagerUnavailable {
                manager: PackageManager::Apt,
                program: "/usr/bin/apt-get",
            },
            HelperError::PackageNotInstalled {
                manager: PackageManager::Dnf,
            },
            HelperError::CommandNotStarted {
                label: "dnf upgrade",
                error: "x".to_string(),
            },
            HelperError::CommandFailed {
                label: "dnf upgrade",
                status: Some(1),
                detail: String::new(),
            },
        ];
        for error in errors {
            assert!(!matches!(error.exit_status(), 0 | 126 | 127), "{error}");
        }
    }

    #[test]
    fn every_command_is_absolute_fixed_and_names_only_the_ganbaru_package() {
        for manager in [
            PackageManager::Apt,
            PackageManager::Dnf,
            PackageManager::Zypper,
        ] {
            let query = manager.installed_query();
            for step in std::iter::once(&query).chain(manager.upgrade_steps()) {
                assert!(step.program.starts_with("/usr/bin/"), "{step:?}");
                let operands: Vec<&&str> = step
                    .arguments
                    .iter()
                    .filter(|argument| !argument.starts_with('-'))
                    .filter(|argument| !argument.contains("::"))
                    .collect();
                assert!(
                    operands.iter().all(|operand| matches!(
                        **operand,
                        "update" | "install" | "upgrade" | "refresh" | PACKAGE_NAME
                    )),
                    "{step:?}"
                );
            }
        }
    }

    #[test]
    fn upgrades_are_non_interactive_and_never_install_a_missing_package() {
        let apt = PackageManager::Apt.upgrade_steps();
        assert_eq!(apt.len(), 2);
        assert!(apt[0].arguments.ends_with(&["update"]));
        assert!(
            apt[1]
                .arguments
                .ends_with(&["install", "--only-upgrade", PACKAGE_NAME])
        );
        assert!(apt[1].arguments.contains(&"--assume-yes"));
        assert!(
            apt.iter()
                .all(|step| step.environment == [("DEBIAN_FRONTEND", "noninteractive")])
        );

        let dnf = PackageManager::Dnf.upgrade_steps();
        assert_eq!(dnf.len(), 1);
        assert!(dnf[0].arguments.contains(&"--assumeyes"));
        assert!(dnf[0].arguments.ends_with(&["upgrade", PACKAGE_NAME]));

        let zypper = PackageManager::Zypper.upgrade_steps();
        assert_eq!(zypper.len(), 2);
        assert_eq!(zypper[0].arguments, ["--non-interactive", "refresh"]);
        assert_eq!(
            zypper[1].arguments,
            ["--non-interactive", "update", PACKAGE_NAME]
        );
    }

    #[test]
    fn only_listed_statuses_count_as_success_besides_zero() {
        let zypper = PackageManager::Zypper.upgrade_steps();
        assert!(zypper[0].succeeded(Some(106)));
        assert!(!zypper[1].succeeded(Some(106)));
        assert!(zypper[1].succeeded(Some(102)));
        assert!(!zypper[1].succeeded(Some(104)));
        for step in PackageManager::Apt
            .upgrade_steps()
            .iter()
            .chain(PackageManager::Dnf.upgrade_steps())
        {
            assert!(step.succeeded(Some(0)));
            assert!(!step.succeeded(Some(1)));
            assert!(!step.succeeded(Some(100)));
            assert!(!step.succeeded(None));
        }
    }

    #[test]
    fn apt_counts_only_a_fully_installed_package() {
        assert!(PackageManager::Apt.query_reports_installed("install ok installed"));
        for status in [
            "deinstall ok config-files",
            "install ok half-configured",
            "",
        ] {
            assert!(!PackageManager::Apt.query_reports_installed(status));
        }
    }

    #[test]
    fn failure_detail_keeps_the_last_lines_of_the_error_output() {
        let stderr = (1..=20)
            .map(|line| format!("line {line}\n"))
            .collect::<String>();
        let detail = failure_detail(stderr.as_bytes(), b"ignored");
        assert!(detail.starts_with("line 9\n"));
        assert!(detail.ends_with("line 20"));

        assert_eq!(failure_detail(b"  \n", b"only stdout\n\n"), "only stdout");
        assert_eq!(failure_detail(b"", b""), "");
    }

    #[test]
    fn failure_detail_is_bounded_on_a_character_boundary() {
        let long = "é".repeat(MAX_DETAIL_BYTES);
        let detail = failure_detail(long.as_bytes(), b"");
        assert!(detail.len() <= MAX_DETAIL_BYTES);
        assert!(detail.chars().all(|character| character == 'é'));
    }

    #[test]
    fn a_failed_command_names_its_step_status_and_output() {
        let error = HelperError::CommandFailed {
            label: "apt-get install",
            status: Some(100),
            detail: "E: Could not get lock".to_string(),
        };
        assert_eq!(
            error.to_string(),
            "apt-get install failed with exit status 100: E: Could not get lock"
        );
        let signalled = HelperError::CommandFailed {
            label: "zypper update",
            status: None,
            detail: String::new(),
        };
        assert_eq!(
            signalled.to_string(),
            "zypper update was stopped by a signal"
        );
    }
}
