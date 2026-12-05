//! How the polkit policy and the installed helper admit a package update request.
#![cfg(target_os = "linux")]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::Command;

use ganbaru_package_update::{
    EXIT_NOT_ROOT, EXIT_USAGE, HELPER_ARGUMENT, HELPER_PATH, PackageManager,
};

const POLICY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../apps/client/src-tauri/packaging/linux/org.opengrimoire.ganbaru.policy"
));
const ACTION_ID: &str = "org.opengrimoire.ganbaru.upgrade-package";

/// The text of the policy action with `id`, from its opening tag to its closing tag.
fn action(id: &str) -> &'static str {
    let start = POLICY
        .find(&format!(r#"<action id="{id}">"#))
        .expect("the policy declares the action");
    let length = POLICY[start..]
        .find("</action>")
        .expect("the action is closed");
    &POLICY[start..start + length]
}

fn effective_user_is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("Uid:")?
                    .split_whitespace()
                    .nth(1)?
                    .parse::<u32>()
                    .ok()
            })
        })
        == Some(0)
}

fn run_helper(arguments: &[&OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ganbaru-package-update"))
        .args(arguments)
        .output()
        .expect("run the helper")
}

#[test]
fn the_policy_asks_for_the_administrator_password_for_only_the_helper() {
    let action = action(ACTION_ID);
    let defaults: Vec<&str> = action
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("<allow_"))
        .collect();
    assert_eq!(
        defaults,
        [
            "<allow_any>no</allow_any>",
            "<allow_inactive>no</allow_inactive>",
            "<allow_active>auth_admin</allow_active>",
        ]
    );
    assert!(!action.contains("_keep"));
    assert!(action.contains(&format!(
        r#"<annotate key="org.freedesktop.policykit.exec.path">{HELPER_PATH}</annotate>"#
    )));
    assert!(action.contains(&format!(
        r#"<annotate key="org.freedesktop.policykit.exec.argv1">{HELPER_ARGUMENT}</annotate>"#
    )));
    assert!(action.contains(r#"<description xml:lang="es">"#));
    assert!(action.contains(r#"<message xml:lang="es">"#));
}

#[test]
fn a_manager_that_is_not_utf8_is_refused_as_a_usage_error() {
    let output = run_helper(&[OsStr::new(HELPER_ARGUMENT), OsStr::from_bytes(b"ap\xfft")]);
    assert_eq!(output.status.code(), Some(i32::from(EXIT_USAGE)));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not supported"));
}

#[test]
fn extra_arguments_are_refused_before_anything_runs() {
    let output = run_helper(&[
        OsStr::new(HELPER_ARGUMENT),
        OsStr::new("apt"),
        OsStr::new("--option"),
    ]);
    assert_eq!(output.status.code(), Some(i32::from(EXIT_USAGE)));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected extra arguments"));
}

#[test]
fn a_valid_request_without_root_is_refused() {
    if effective_user_is_root() {
        return;
    }
    let output = run_helper(&[
        OsStr::new(HELPER_ARGUMENT),
        OsStr::new(PackageManager::Apt.argument()),
    ]);
    assert_eq!(output.status.code(), Some(i32::from(EXIT_NOT_ROOT)));
    assert!(String::from_utf8_lossy(&output.stderr).contains("must run as root"));
}
