//! Turns the validated index into what a person on this device can pick.

use super::index::{Launch, Package, PackageManager, RegistryEntry};
use crate::family::family_of_registry_agent;
use crate::models::{AcpRegistryAgentRead, AcpRegistryFamilyAgentRead, ProviderFamilyId};

/// A package named only for being a program, whose agent's id says more.
const GENERIC_PACKAGE_NAMES: [&str; 1] = ["cli"];

/// The index keys of downloads that run on this device, best match first. The static builds run
/// on any Linux, while a glibc build does not run on a musl system.
pub(super) fn platform_keys() -> &'static [&'static str] {
    if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "musl"
    )) {
        &["linux-x86_64-musl"]
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        &["linux-x86_64", "linux-x86_64-musl"]
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "aarch64",
        target_env = "musl"
    )) {
        &["linux-aarch64-musl"]
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        &["linux-aarch64", "linux-aarch64-musl"]
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        &["darwin-aarch64"]
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        &["darwin-x86_64"]
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        &["windows-aarch64"]
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        &["windows-x86_64"]
    } else {
        &[]
    }
}

/// The entries that run on `platforms`, split into agents a person adds here and agents with a
/// family of their own. `find_program` returns where this device has a program, by name.
pub(super) fn picker_agents(
    entries: &[RegistryEntry],
    platforms: &[&str],
    find_program: &dyn Fn(&str) -> Option<String>,
) -> (Vec<AcpRegistryAgentRead>, Vec<AcpRegistryFamilyAgentRead>) {
    let mut agents = Vec::new();
    let mut family_agents = Vec::new();
    for entry in entries {
        if let Some(family) = family_of_registry_agent(&entry.id) {
            family_agents.push(AcpRegistryFamilyAgentRead {
                id: entry.id.clone(),
                name: entry.name.clone(),
                family_id: ProviderFamilyId::new(family)
                    .expect("static provider family ID must be valid"),
            });
        } else if let Some(agent) = picker_agent(entry, platforms, find_program) {
            agents.push(agent);
        }
    }
    (agents, family_agents)
}

fn picker_agent(
    entry: &RegistryEntry,
    platforms: &[&str],
    find_program: &dyn Fn(&str) -> Option<String>,
) -> Option<AcpRegistryAgentRead> {
    let download = platforms
        .iter()
        .find_map(|platform| entry.downloads.get(*platform));
    let package = entry.package.as_ref();
    // The package comes first, because its install command names the exact version.
    let offers = [
        package.map(|package| (&package.launch, package_programs(entry, package))),
        download.map(|launch| (launch, download_programs(launch))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let installed = offers.iter().find_map(|(launch, programs)| {
        programs
            .iter()
            .find_map(|program| find_program(program).map(|path| (*launch, program, path)))
    });
    let (launch, program, installed_path) = match installed {
        Some((launch, program, path)) => (launch, program, Some(path)),
        None => {
            let (launch, programs) = offers.first()?;
            (*launch, programs.first()?, None)
        }
    };
    Some(AcpRegistryAgentRead {
        id: entry.id.clone(),
        name: entry.name.clone(),
        version: entry.version.clone(),
        description: entry.description.clone(),
        authors: entry.authors.clone(),
        license: entry.license.clone(),
        page_url: entry.website.clone().or_else(|| entry.repository.clone()),
        installed_path,
        program: program.clone(),
        launch_arguments: launch.arguments.clone(),
        environment: launch.environment.clone(),
        install_command: package.map(install_command),
    })
}

/// The command that installs exactly the listed version, for the person to run. npm runs no
/// install scripts, so nothing of the package runs before the person starts the agent.
fn install_command(package: &Package) -> String {
    let Package { name, version, .. } = package;
    match package.manager {
        PackageManager::Npm => {
            // The default PowerShell execution policy refuses npm's script shim.
            let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
            format!("{npm} install --global --ignore-scripts {name}@{version}")
        }
        PackageManager::Uv => format!("uv tool install {name}=={version}"),
    }
}

/// The program names a package probably installs. The index names only the package, and vendors
/// often drop a `-code` or `-cli` ending from the program.
fn package_programs(entry: &RegistryEntry, package: &Package) -> Vec<String> {
    let name = package.launch.program.as_str();
    if GENERIC_PACKAGE_NAMES.contains(&name) {
        return vec![entry.id.clone()];
    }
    let mut programs = vec![name.to_string()];
    programs.extend(
        ["-code", "-cli"]
            .into_iter()
            .find_map(|ending| name.strip_suffix(ending))
            .map(str::to_string),
    );
    programs
}

/// The names a download's program may have once the person put it on the search path, where a
/// file named for its platform usually loses that ending.
fn download_programs(launch: &Launch) -> Vec<String> {
    let file = launch.program.as_str();
    let name = [".exe", ".cmd", ".bat"]
        .into_iter()
        .find_map(|extension| file.strip_suffix(extension))
        .unwrap_or(file);
    let short = ["-linux", "-darwin", "-macos", "-windows", "-win32"]
        .into_iter()
        .find_map(|system| name.split_once(system))
        .map(|(short, _)| short)
        .filter(|short| !short.is_empty());
    short
        .into_iter()
        .chain([name])
        .map(str::to_string)
        .collect()
}
