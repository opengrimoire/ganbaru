//! The roles of the program and the checks that start them.

use crate::probe::{self, Reach};
use crate::scene::{Scene, Target, TargetDetails, run_target};
use crate::{refused, relay, supervised, syscall};
use ganbaru_server::companion::spawn::own_program;
use ganbaru_server::companion::{self, Handles, Refusal, Rights, confine};
use seccompiler::{SeccompAction, SeccompFilter};
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsString;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Output};

pub type Failure = Box<dyn Error>;

/// Environment variable that names the server binary to check besides this program.
const BINARY_VARIABLE: &str = "GANBARU_SERVER_BINARY";
/// The argument that turns the run into a check that no companion starts.
const EXPECT_REFUSAL: &str = "expect-refusal";

/// Ends at once with success.
pub const ROLE_NOTHING: &str = "role:nothing";
const ROLE_TARGET: &str = "role:target";
const ROLE_HIDDEN_TARGET: &str = "role:hidden-target";
const ROLE_PROBE: &str = "role:probe";
const ROLE_REFUSED: &str = "role:refused";
const ROLE_DESCRIPTORS: &str = "role:descriptors";
const ROLE_COMPANION: &str = "role:companion";
const ROLE_BLOCKED: &str = "role:blocked";
const ROLE_MEMORY: &str = "role:memory";
const ROLE_SERVER: &str = "role:server";

/// Exit codes above every error number: the probe went wrong by itself, and the process was not
/// confined.
const EXIT_BROKEN: u8 = 250;
const EXIT_NOT_CONFINED: u8 = 251;

/// How a role is confined before it does its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confinement {
    None,
    By(Rights),
}

const CONFINEMENTS: [Confinement; 2] = [
    Confinement::By(Rights::Newest),
    Confinement::By(Rights::FloorOnly),
];

impl Confinement {
    const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::By(Rights::Newest) => "newest",
            Self::By(Rights::FloorOnly) => "floor",
        }
    }

    fn of_name(name: &str) -> Option<Self> {
        [Self::None, CONFINEMENTS[0], CONFINEMENTS[1]]
            .into_iter()
            .find(|confinement| confinement.name() == name)
    }

    /// Takes the handed over sockets and confines the process as the companion does.
    fn enter(self) -> Result<Handles, String> {
        let handles = Handles::take().map_err(|error| error.to_string())?;
        if let Self::By(rights) = self {
            confine::enter(&handles, rights).map_err(|error| error.reason)?;
        }
        Ok(handles)
    }
}

pub fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let arguments: Vec<&str> = arguments
        .iter()
        .filter_map(|argument| argument.to_str())
        .collect();
    let result = match arguments.as_slice() {
        [role, rest @ ..] if role.starts_with("role:") => run_role(role, rest),
        [EXPECT_REFUSAL, ..] => without_inherited(refuses_here),
        // The test runner passes options for its own harness, which mean nothing here.
        _ => without_inherited(run_checks),
    };
    result.unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::from(EXIT_BROKEN)
    })
}

/// Runs `checks` without passing on the descriptors this program was started with, such as a
/// pipe of a CI runner. A companion refuses to start with one.
fn without_inherited(checks: fn() -> Result<ExitCode, Failure>) -> Result<ExitCode, Failure> {
    syscall::close_inherited_on_exec()?;
    checks()
}

fn run_role(role: &str, arguments: &[&str]) -> Result<ExitCode, Failure> {
    let confinement = || {
        arguments
            .first()
            .and_then(|name| Confinement::of_name(name))
            .ok_or("the role needs a confinement")
    };
    match role {
        ROLE_NOTHING => Ok(ExitCode::SUCCESS),
        ROLE_TARGET => Ok(run_target(false)?),
        ROLE_HIDDEN_TARGET => Ok(run_target(true)?),
        ROLE_COMPANION => match confinement()? {
            Confinement::By(rights) => Ok(companion::run(rights)),
            Confinement::None => Err("a companion is always confined".into()),
        },
        ROLE_BLOCKED => become_blocked_companion(arguments),
        ROLE_SERVER => supervised::run_server(arguments),
        ROLE_PROBE | ROLE_REFUSED | ROLE_DESCRIPTORS | ROLE_MEMORY => {
            let user = rustix::process::getuid();
            let confinement = confinement()?;
            let handles = match confinement.enter() {
                Ok(handles) => handles,
                Err(reason) => {
                    eprintln!("not confined: {reason}");
                    return Ok(ExitCode::from(EXIT_NOT_CONFINED));
                }
            };
            match role {
                ROLE_REFUSED => Ok(refused::check(confinement != Confinement::None)),
                ROLE_DESCRIPTORS => Ok(ExitCode::from(syscall::open_descriptors())),
                ROLE_MEMORY => Ok(supervised::use_memory(confinement != Confinement::None)),
                _ => run_probe(handles, user, &arguments[1..]),
            }
        }
        other => Err(format!("{other} is not a role").into()),
    }
}

fn run_probe(
    handles: Handles,
    user: rustix::process::Uid,
    arguments: &[&str],
) -> Result<ExitCode, Failure> {
    let (index, details) = arguments.split_first().ok_or("a probe is missing")?;
    let probe = probe::all()
        .nth(index.parse()?)
        .ok_or("there is no such probe")?;
    let reach = Reach {
        target: TargetDetails::parse(details.iter().copied()).ok_or("no target details")?,
        listener: handles.listener,
        user,
    };
    let Err(error) = (probe.attempt)(&reach) else {
        return Ok(ExitCode::SUCCESS);
    };
    eprintln!("{error}");
    let code = error
        .raw_os_error()
        .and_then(|number| u8::try_from(number).ok())
        .unwrap_or(EXIT_BROKEN);
    Ok(ExitCode::from(code))
}

/// A listener on a port of the system's choice, and its address.
pub fn bind() -> Result<(TcpListener, String), Failure> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let endpoint = listener.local_addr()?.to_string();
    Ok((listener, endpoint))
}

/// Starts this program in `role` the way the anchor starts the companion, and waits for its end.
fn output_of(scene: &Scene, role: &str, arguments: &[&str]) -> Result<Output, Failure> {
    let (listener, endpoint) = bind()?;
    let _waiting = TcpStream::connect(endpoint)?;
    let arguments = [&[role], arguments].concat();
    let started = companion::start(own_program(), &arguments, &scene.companion(), &listener)?;
    Ok(started.child.wait_with_output()?)
}

/// Runs one group of checks after another and reports every failure.
fn run_checks() -> Result<ExitCode, Failure> {
    let mut failures = Vec::new();
    let mut check = |name: &str, result: Result<(), Failure>| match result {
        Ok(()) => println!("ok      {name}"),
        Err(error) => {
            println!("FAILED  {name}: {error}");
            failures.push(name.to_string());
        }
    };
    let scene = Scene::new()?;
    {
        let mut target = scene.target(ROLE_TARGET)?;
        for (index, probe) in probe::all().enumerate() {
            check(probe.name, probe_is_refused(&scene, &mut target, index));
        }
    }
    {
        let target = scene.target(ROLE_HIDDEN_TARGET)?;
        for (index, probe) in probe::all().enumerate() {
            if probe::INSIDE_TARGET
                .iter()
                .any(|inside| inside.name == probe.name)
            {
                let name = format!("{}, while it hides", probe.name);
                check(&name, hidden_target_refuses(&scene, &target, index));
            }
        }
    }
    check("the refused calls exist without confinement", {
        refused_calls(&scene, Confinement::None)
    });
    for confinement in CONFINEMENTS {
        let rights = confinement.name();
        check(
            &format!("no refused call is reached, {rights} rights"),
            refused_calls(&scene, confinement),
        );
        check(
            &format!("only the expected descriptors are open, {rights} rights"),
            descriptors(&scene, confinement),
        );
        check(
            &format!("the companion serves, {rights} rights"),
            relay::serve(own_program(), &[ROLE_COMPANION, rights]),
        );
        check(
            &format!("its memory is limited, {rights} rights"),
            memory(&scene, confinement),
        );
    }
    check(
        "an inherited descriptor is refused",
        inherited_descriptor(&scene),
    );
    for (call, name) in REQUIRED_CALLS {
        for answer in [libc::ENOSYS, libc::EOPNOTSUPP, libc::EPERM, 0] {
            check(
                &format!("{name} answering {answer} is refused"),
                blocked_call(&scene, *call, answer),
            );
        }
    }
    match server_binary() {
        Some(binary) => {
            let shown = binary.display();
            check(
                &format!("{shown} serves as a companion"),
                relay::serve(&binary, &[companion::COMMAND]),
            );
            check(
                &format!("{shown} withstands a flood and a kill"),
                supervised::withstands(&binary, &[companion::COMMAND]),
            );
            check(
                &format!("{shown} ends with its server"),
                supervised::ends_with_its_server(ROLE_SERVER, &binary, companion::COMMAND),
            );
        }
        None => println!("skipped the server binary, which is not here"),
    }
    if failures.is_empty() {
        println!("the companion is separated");
        return Ok(ExitCode::SUCCESS);
    }
    Err(format!("{} checks failed: {failures:#?}", failures.len()).into())
}

fn server_binary() -> Option<PathBuf> {
    match std::env::var_os(BINARY_VARIABLE) {
        Some(path) => Some(path.into()),
        None => Some(PathBuf::from(env!("CARGO_BIN_EXE_ganbaru-server"))).filter(|it| it.exists()),
    }
}

fn describe(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    format!("{}: {}", output.status, errors.trim_end())
}

fn attempt(
    scene: &Scene,
    target: &TargetDetails,
    index: usize,
    confinement: Confinement,
) -> Result<Output, Failure> {
    scene.restore()?;
    let (index, details) = (index.to_string(), target.arguments());
    let mut arguments = vec![confinement.name(), &index];
    arguments.extend(details.iter().map(String::as_str));
    output_of(scene, ROLE_PROBE, &arguments)
}

fn is_refusal(output: &Output) -> bool {
    [libc::ENOSYS, libc::EACCES, libc::EPERM, libc::EXDEV]
        .into_iter()
        .any(|number| output.status.code() == Some(number))
}

/// The probe works without confinement, and fails with it, changing nothing.
fn probe_is_refused(scene: &Scene, target: &mut Target, index: usize) -> Result<(), Failure> {
    let free = attempt(scene, &target.details, index, Confinement::None)?;
    if !free.status.success() {
        return Err(format!(
            "it proves nothing, without confinement: {}",
            describe(&free)
        )
        .into());
    }
    for confinement in CONFINEMENTS {
        let confined = attempt(scene, &target.details, index, confinement)?;
        let rights = confinement.name();
        if !is_refusal(&confined) {
            return Err(format!("with {rights} rights: {}", describe(&confined)).into());
        }
        if !scene.is_untouched()? {
            return Err(format!("with {rights} rights it changed the data folder").into());
        }
        if !target.is_running()? {
            return Err(format!("with {rights} rights it ended the target").into());
        }
    }
    Ok(())
}

/// The probe fails even without confinement, because the target is not dumpable.
fn hidden_target_refuses(scene: &Scene, target: &Target, index: usize) -> Result<(), Failure> {
    let free = attempt(scene, &target.details, index, Confinement::None)?;
    if is_refusal(&free) {
        Ok(())
    } else {
        Err(describe(&free).into())
    }
}

fn refused_calls(scene: &Scene, confinement: Confinement) -> Result<(), Failure> {
    scene.restore()?;
    let output = output_of(scene, ROLE_REFUSED, &[confinement.name()])?;
    println!("  {}", String::from_utf8_lossy(&output.stderr).trim_end());
    if output.status.success() {
        Ok(())
    } else {
        Err(describe(&output).into())
    }
}

/// The error output three times, the listener, and the control socket.
const EXPECTED_DESCRIPTORS: i32 = 5;

fn descriptors(scene: &Scene, confinement: Confinement) -> Result<(), Failure> {
    let output = output_of(scene, ROLE_DESCRIPTORS, &[confinement.name()])?;
    if output.status.code() == Some(EXPECTED_DESCRIPTORS) {
        Ok(())
    } else {
        Err(describe(&output).into())
    }
}

fn memory(scene: &Scene, confinement: Confinement) -> Result<(), Failure> {
    let output = output_of(scene, ROLE_MEMORY, &[confinement.name()])?;
    if output.status.success() {
        Ok(())
    } else {
        Err(describe(&output).into())
    }
}

fn inherited_descriptor(scene: &Scene) -> Result<(), Failure> {
    let secret = scene.open_secret()?;
    rustix::io::fcntl_setfd(&secret, rustix::io::FdFlags::empty())?;
    let (listener, endpoint) = bind()?;
    let arguments = [ROLE_COMPANION, Confinement::By(Rights::Newest).name()];
    let started = companion::start(own_program(), &arguments, &scene.companion(), &listener)?;
    drop(secret);
    relay::refuses(started, &endpoint, Refusal::Setup)
}

/// The calls confinement is made of.
const REQUIRED_CALLS: &[(libc::c_long, &str)] = &[
    (libc::SYS_landlock_create_ruleset, "landlock_create_ruleset"),
    (libc::SYS_landlock_restrict_self, "landlock_restrict_self"),
    (libc::SYS_seccomp, "seccomp"),
];

/// A companion on a system that answers `call` with an error, or with zero and without effect.
fn blocked_call(scene: &Scene, call: libc::c_long, answer: i32) -> Result<(), Failure> {
    let (listener, endpoint) = bind()?;
    let (call, answer) = (call.to_string(), answer.to_string());
    let arguments = [ROLE_BLOCKED, &call, &answer];
    let started = companion::start(own_program(), &arguments, &scene.companion(), &listener)?;
    relay::refuses(started, &endpoint, Refusal::Unsupported)
}

/// Makes the kernel answer one call for this process and its successors, and becomes a
/// companion.
fn become_blocked_companion(arguments: &[&str]) -> Result<ExitCode, Failure> {
    let [call, answer] = arguments else {
        return Err("a call and its answer are missing".into());
    };
    let filter = SeccompFilter::new(
        BTreeMap::from([(call.parse()?, Vec::new())]),
        SeccompAction::Allow,
        SeccompAction::Errno(answer.parse()?),
        std::env::consts::ARCH.try_into()?,
    )?;
    let program: seccompiler::BpfProgram = filter.try_into()?;
    seccompiler::apply_filter(&program)?;
    let rights = Confinement::By(Rights::Newest).name();
    Err(Command::new(own_program())
        .args([ROLE_COMPANION, rights])
        .exec()
        .into())
}

/// For a system that does not let the companion confine itself.
fn refuses_here() -> Result<ExitCode, Failure> {
    let scene = Scene::new()?;
    let (listener, endpoint) = bind()?;
    let binary = server_binary().ok_or("the server binary is not here")?;
    let arguments = [companion::COMMAND];
    let started = companion::start(&binary, &arguments, &scene.companion(), &listener)?;
    relay::refuses(started, &endpoint, Refusal::Unsupported)?;
    println!("no companion starts here");
    Ok(ExitCode::SUCCESS)
}
