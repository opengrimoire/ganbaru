#[cfg(target_os = "linux")]
use super::catalog::{last_desktop_catalog_index, store_games::StoreGames};
use super::*;
#[cfg(target_os = "linux")]
use ganbaru_distractions::app_categories::CategoryDesktopApp;
#[cfg(target_os = "linux")]
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub(super) fn read_linux_process_names(path: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(comm) = std::fs::read_to_string(path.join("comm")) {
        if let Some(name) = normalize_process_match_name(&comm) {
            names.push(name);
        }
    }
    if let Some(name) =
        linux_process_command(path).and_then(|command| normalize_process_match_name(&command))
    {
        names.push(name);
    }
    names
}

/// The command a process was started with, without its arguments.
#[cfg(target_os = "linux")]
fn linux_process_command(path: &Path) -> Option<String> {
    let cmdline = std::fs::read(path.join("cmdline")).ok()?;
    let command = cmdline.split(|byte| *byte == 0).next()?;
    (!command.is_empty()).then(|| String::from_utf8_lossy(command).into_owned())
}

/// Start of the file names of the Wine loaders, which every Windows program runs in.
#[cfg(target_os = "linux")]
const WINE_LOADER_PREFIX: &str = "wine";

/// The match name of the store game that a process belongs to, by the program it runs.
#[cfg(target_os = "linux")]
fn linux_store_game(path: &Path, executable: &str, games: &StoreGames) -> Option<String> {
    let runs_in_wine = executable
        .rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with(WINE_LOADER_PREFIX));
    if !executable.is_empty() && !runs_in_wine {
        return games.key_for_program(executable).map(ToOwned::to_owned);
    }
    // Wine shows the Windows path of the program as its command.
    let command = linux_process_command(path)?;
    let is_relative = !command.starts_with(['/', '\\']) && !command.contains(':');
    let program = if is_relative {
        let folder = std::fs::read_link(path.join("cwd")).ok()?;
        format!("{}/{command}", folder.to_string_lossy())
    } else {
        command
    };
    games.key_for_program(&program).map(ToOwned::to_owned)
}

/// Start time from `/proc/<pid>/stat`, in clock ticks since boot. Together with the process ID
/// it names one process, because a reused ID belongs to a process that started later.
#[cfg(target_os = "linux")]
pub(super) fn linux_process_start_time(path: &Path) -> Option<String> {
    linux_process_lineage(path).map(|(_, start_time)| start_time)
}

/// Parent process ID and start time from one read of `/proc/<pid>/stat`, so both describe the
/// same process.
#[cfg(target_os = "linux")]
pub(super) fn linux_process_lineage(path: &Path) -> Option<(u32, String)> {
    let stat = std::fs::read_to_string(path.join("stat")).ok()?;
    let command_end = stat.rfind(')')?;
    let mut fields = stat.get(command_end + 1..)?.split_whitespace();
    let parent_id = fields.nth(1)?.parse().ok()?;
    let start_time = fields.nth(17)?.to_owned();
    Some((parent_id, start_time))
}

/// Parent process ID from `/proc/<pid>/stat`, read past the closing parenthesis because the name
/// before it can hold spaces and parentheses.
#[cfg(target_os = "linux")]
pub(super) fn linux_process_parent_id(path: &Path) -> Option<u32> {
    let stat = std::fs::read_to_string(path.join("stat")).ok()?;
    let command_end = stat.rfind(')')?;
    stat.get(command_end + 1..)?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

/// Real UID from the `Uid:` line of `/proc/<pid>/status`. The status file stays readable and
/// keeps the true owner even when a non-dumpable process makes its `/proc` directory root-owned.
#[cfg(target_os = "linux")]
pub(super) fn linux_status_real_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
pub(super) fn linux_process_real_uid(path: &Path) -> Option<u32> {
    linux_status_real_uid(&std::fs::read_to_string(path.join("status")).ok()?)
}

#[cfg(target_os = "linux")]
pub(super) fn current_real_uid() -> Option<u32> {
    static CURRENT_REAL_UID: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *CURRENT_REAL_UID.get_or_init(|| linux_process_real_uid(Path::new("/proc/self")))
}

/// Usage counting and enforcement only ever concern the signed-in user's own processes.
#[cfg(target_os = "linux")]
fn is_current_user_process(path: &Path) -> bool {
    current_real_uid().is_some_and(|uid| linux_process_real_uid(path) == Some(uid))
}

#[cfg(target_os = "linux")]
fn update_process_identity_hash(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

#[cfg(target_os = "linux")]
pub(super) fn observe_linux_process(
    path: &Path,
    process_id: u32,
    games: &StoreGames,
) -> Option<ObservedDesktopProcess> {
    if !is_current_user_process(path) {
        return None;
    }
    let start_time = linux_process_start_time(path)?;
    let mut match_names = read_linux_process_names(path);
    match_names.sort_by_key(|name| app_name_key(name));
    match_names.dedup_by(|left, right| app_name_key(left) == app_name_key(right));
    let process_name = match_names.first()?.clone();
    let executable = std::fs::read_link(path.join("exe"))
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    update_process_identity_hash(&mut hasher, &process_id.to_string());
    update_process_identity_hash(&mut hasher, &start_time);
    update_process_identity_hash(&mut hasher, &executable);
    for name in &match_names {
        update_process_identity_hash(&mut hasher, &app_name_key(name));
    }
    let process_identity = format!("{:x}", hasher.finalize());
    // Added after the identity, which must stay the same when the installed games change.
    match_names.extend(linux_store_game(
        path,
        strip_deleted_suffix(&executable),
        games,
    ));
    Some(ObservedDesktopProcess {
        process_name,
        match_names,
        process_identity,
        executable_name: linux_executable_name(&executable),
    })
}

/// Linux appends this marker to `/proc/<pid>/exe` when the executable was replaced or removed.
#[cfg(target_os = "linux")]
const DELETED_EXECUTABLE_SUFFIX: &str = " (deleted)";

#[cfg(target_os = "linux")]
fn strip_deleted_suffix(executable: &str) -> &str {
    executable
        .strip_suffix(DELETED_EXECUTABLE_SUFFIX)
        .unwrap_or(executable)
}

#[cfg(target_os = "linux")]
pub(super) fn linux_executable_name(executable: &str) -> Option<String> {
    normalize_process_match_name(strip_deleted_suffix(executable))
}

/// Whether a close rule covers its app through a category instead of naming it.
#[cfg(target_os = "linux")]
fn is_category_rule(identity: &DistractionsDesktopRuleIdentity) -> bool {
    match identity {
        DistractionsDesktopRuleIdentity::DesktopApp { rule_id } => {
            CategoryDesktopApp::is_identity(rule_id)
        }
        DistractionsDesktopRuleIdentity::UsageLimit { entry_id, .. } => {
            CategoryDesktopApp::is_identity(entry_id)
        }
    }
}

/// Lists the running apps that match `apps`. A process with a name key in `excepted` matches no
/// rule of a category.
#[cfg(target_os = "linux")]
pub(super) fn list_blocked_desktop_app_matches(
    apps: Vec<DistractionsDesktopAppRuleInput>,
    excepted: &HashSet<String>,
    is_cancelled: impl Fn() -> bool,
) -> Vec<DistractionsRunningDesktopAppMatch> {
    scan_blocked_desktop_app_matches(
        Path::new("/proc"),
        std::process::id(),
        apps,
        excepted,
        last_desktop_catalog_index().store_games(),
        |is_cancelled| current_session_anchors(is_cancelled),
        is_cancelled,
    )
}

/// Lists the same-user processes below `proc_root` that match `apps`, without
/// `current_process_id` and without the processes the anchors from `session_anchors` protect.
#[cfg(target_os = "linux")]
pub(super) fn scan_blocked_desktop_app_matches(
    proc_root: &Path,
    current_process_id: u32,
    apps: Vec<DistractionsDesktopAppRuleInput>,
    excepted: &HashSet<String>,
    games: &StoreGames,
    session_anchors: impl FnOnce(&dyn Fn() -> bool) -> Option<Arc<SessionAnchors>>,
    is_cancelled: impl Fn() -> bool,
) -> Vec<DistractionsRunningDesktopAppMatch> {
    let matchers = desktop_rule_matchers(apps);
    if matchers.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    let mut seen_processes = HashSet::new();
    for entry in entries.flatten() {
        if is_cancelled() {
            return Vec::new();
        }
        let file_name = entry.file_name();
        let Some(pid_text) = file_name.to_str() else {
            continue;
        };
        let Ok(process_id) = pid_text.parse::<u32>() else {
            continue;
        };
        if process_id <= 1 || process_id == current_process_id {
            continue;
        }
        let Some(observed) = observe_linux_process(&entry.path(), process_id, games) else {
            continue;
        };
        let is_excepted = observed
            .match_names
            .iter()
            .any(|name| excepted.contains(&app_name_key(name)));
        for process_name in &observed.match_names {
            let key = app_name_key(process_name);
            let Some(rule_matcher) = matchers.get(&key) else {
                continue;
            };
            if is_excepted && is_category_rule(&rule_matcher.rule_identity) {
                continue;
            }
            if !seen_processes.insert(process_id) {
                break;
            }
            matches.push(DistractionsRunningDesktopAppMatch {
                app_name: rule_matcher.app_name.clone(),
                process_name: process_name.clone(),
                process_id,
                process_identity: observed.process_identity.clone(),
                rule_identity: rule_matcher.rule_identity.clone(),
            });
            break;
        }
    }
    if matches.is_empty() {
        return matches;
    }
    let anchors = session_anchors(&is_cancelled);
    if is_cancelled() {
        return Vec::new();
    }
    drop_anchored_matches(&mut matches, anchors.as_deref());
    matches.sort_by(|a, b| {
        a.app_name
            .to_lowercase()
            .cmp(&b.app_name.to_lowercase())
            .then_with(|| a.process_id.cmp(&b.process_id))
    });
    matches
}

#[cfg(not(target_os = "linux"))]
pub(super) fn list_blocked_desktop_app_matches(
    apps: Vec<DistractionsDesktopAppRuleInput>,
    _excepted: &HashSet<String>,
    _is_cancelled: impl Fn() -> bool,
) -> Vec<DistractionsRunningDesktopAppMatch> {
    for app in apps {
        drop((app.rule_identity, app.name, app.match_names));
    }
    Vec::new()
}
