#[cfg(unix)]
use super::empty_hooks_directory;
use super::{
    FolderConfigDigest, GitConfigEntry, GitConfigScope, GitFolderTrust, GitHardening,
    GitInheritedEnvironment, GitPolicy, GitRun, GitRunError, GitStdout,
    folder_configuration_blocking, hardening_for, parse_config_listing,
    provider_configuration_entries_blocking, run_blocking,
};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const INTERNAL_TRUSTED: GitPolicy =
    GitPolicy::internal(GitFolderTrust::Trusted(FolderConfigDigest::zero()));
const INTERNAL_UNTRUSTED: GitPolicy = GitPolicy::internal(GitFolderTrust::Untrusted);
const USER_TRUSTED: GitPolicy =
    GitPolicy::user(GitFolderTrust::Trusted(FolderConfigDigest::zero()));
const USER_UNTRUSTED: GitPolicy = GitPolicy::user(GitFolderTrust::Untrusted);
const TEST_DEADLINE: Duration = Duration::from_secs(60);
const TEST_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

fn entry(scope: GitConfigScope, key: &str, value: Option<&str>) -> GitConfigEntry {
    GitConfigEntry {
        scope,
        key: key.to_string(),
        value: value.map(str::to_string),
    }
}

fn hooks() -> &'static Path {
    Path::new("/no-hooks")
}

fn config_value<'a>(hardening: &'a GitHardening, key: &str) -> Option<&'a str> {
    hardening
        .config
        .iter()
        .rev()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

#[test]
fn parses_scoped_listing_with_valueless_keys_and_newlines_in_values() {
    let entries = parse_config_listing(
        b"global\0user.name\nTest User\0local\0core.bare\nfalse\0local\0core.fsmonitor\0\
          worktree\0alias.x\n!sh -c 'a\nb'\0",
    )
    .expect("listing should parse");
    assert_eq!(
        entries,
        vec![
            entry(GitConfigScope::Global, "user.name", Some("Test User")),
            entry(GitConfigScope::Local, "core.bare", Some("false")),
            entry(GitConfigScope::Local, "core.fsmonitor", None),
            entry(GitConfigScope::Worktree, "alias.x", Some("!sh -c 'a\nb'")),
        ]
    );
    assert_eq!(parse_config_listing(b""), Some(Vec::new()));
    assert_eq!(parse_config_listing(b"local\0"), None);
}

#[test]
fn internal_policy_disables_hooks_fsmonitor_signing_and_ext_transport() {
    let hardening = hardening_for(
        INTERNAL_UNTRUSTED,
        &[entry(
            GitConfigScope::Global,
            "core.fsmonitor",
            Some("true"),
        )],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_value(&hardening, "core.fsmonitor"), Some(""));
    assert_eq!(
        config_value(&hardening, "core.hooksPath"),
        Some("/no-hooks")
    );
    assert_eq!(config_value(&hardening, "commit.gpgSign"), Some("false"));
    assert_eq!(config_value(&hardening, "tag.gpgSign"), Some("false"));
    assert_eq!(
        config_value(&hardening, "protocol.ext.allow"),
        Some("never")
    );
    assert!(
        hardening
            .cleared_environment
            .iter()
            .any(|name| name == "GIT_DIR")
    );
}

fn config_values<'a>(hardening: &'a GitHardening, key: &str) -> Vec<&'a str> {
    hardening
        .config
        .iter()
        .filter(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.as_str())
        .collect()
}

#[test]
fn runs_that_silence_hooks_disable_every_configured_hook() {
    let entries = [
        entry(GitConfigScope::Global, "hook.Mine.command", Some("notify")),
        entry(
            GitConfigScope::Local,
            "hook.a.b=c.event",
            Some("post-commit"),
        ),
        entry(GitConfigScope::Worktree, "HOOK.tree.COMMAND", Some("./run")),
        entry(GitConfigScope::Local, "hook.idle.enabled", Some("true")),
    ];
    for policy in [
        INTERNAL_TRUSTED,
        INTERNAL_UNTRUSTED,
        GitPolicy::requested().untrusted(),
    ] {
        let hardening = hardening_for(
            policy,
            &entries,
            &GitInheritedEnvironment::default(),
            hooks(),
        );
        for name in ["Mine", "a.b=c", "tree"] {
            assert_eq!(
                config_values(&hardening, &format!("hook.{name}.enabled")),
                ["false"],
                "{name}"
            );
        }
        assert!(config_values(&hardening, "hook.idle.enabled").is_empty());
    }
}

#[test]
fn internal_runs_never_start_automatic_maintenance() {
    for policy in [INTERNAL_TRUSTED, INTERNAL_UNTRUSTED] {
        let hardening = hardening_for(policy, &[], &GitInheritedEnvironment::default(), hooks());
        assert_eq!(config_values(&hardening, "maintenance.auto"), ["false"]);
        assert_eq!(config_values(&hardening, "gc.auto"), ["0"]);
    }
}

#[test]
fn untrusted_user_runs_skip_maintenance_only_when_the_repository_names_a_program_for_it() {
    let maintenance = |scope| {
        let hardening = hardening_for(
            USER_UNTRUSTED,
            &[entry(scope, "gc.recentObjectsHook", Some("./recent"))],
            &GitInheritedEnvironment::default(),
            hooks(),
        );
        (
            config_value(&hardening, "maintenance.auto").map(str::to_string),
            config_value(&hardening, "gc.auto").map(str::to_string),
        )
    };
    assert_eq!(
        maintenance(GitConfigScope::Local),
        (Some("false".to_string()), Some("0".to_string()))
    );
    assert_eq!(maintenance(GitConfigScope::Global), (None, None));
}

#[test]
fn untrusted_user_runs_keep_only_the_users_own_configured_hooks() {
    let entries = [
        entry(GitConfigScope::Global, "hook.lint.command", Some("my-lint")),
        entry(
            GitConfigScope::Global,
            "hook.lint.event",
            Some("pre-commit"),
        ),
        entry(GitConfigScope::Global, "hook.lint.event", Some("pre-push")),
        entry(GitConfigScope::Global, "hook.own.command", Some("notify")),
        entry(
            GitConfigScope::Global,
            "hook.own.event",
            Some("post-commit"),
        ),
        entry(GitConfigScope::Global, "hook.off.command", Some("notify")),
        entry(GitConfigScope::Global, "hook.off.enabled", Some("false")),
        entry(GitConfigScope::Local, "hook.lint.command", Some("./run")),
        entry(GitConfigScope::Local, "hook.lint.event", Some("post-merge")),
        entry(GitConfigScope::Local, "hook.lint.enabled", Some("false")),
        entry(GitConfigScope::Local, "hook.off.event", Some("post-merge")),
        entry(GitConfigScope::Local, "hook.repo.command", Some("./run")),
        entry(GitConfigScope::Local, "hook.repo.event", Some("post-merge")),
    ];
    let hardening = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_values(&hardening, "hook.lint.command"), ["my-lint"]);
    assert_eq!(
        config_values(&hardening, "hook.lint.event"),
        ["", "pre-commit", "pre-push"]
    );
    assert_eq!(config_values(&hardening, "hook.lint.enabled"), ["true"]);
    assert_eq!(
        config_value(&hardening, "hook.off.enabled"),
        Some("false"),
        "a hook the user turned off stays off"
    );
    assert_eq!(config_values(&hardening, "hook.repo.enabled"), ["false"]);
    assert!(
        !hardening
            .config
            .iter()
            .any(|(key, _)| key.starts_with("hook.own.")),
        "a hook the repository does not touch needs no override"
    );

    let trusted = hardening_for(
        USER_TRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert!(
        !trusted
            .config
            .iter()
            .any(|(key, _)| key.starts_with("hook."))
    );
}

fn untrusted_connection(
    entries: &[GitConfigEntry],
    inherited: &GitInheritedEnvironment,
) -> GitHardening {
    hardening_for(USER_UNTRUSTED, entries, inherited, hooks())
}

/// Every setting that chooses how Git connects, with one repository value.
const CONNECTION_KEYS: &[&str] = &[
    "credential.helper",
    "credential.https://example.invalid.helper",
    "core.sshCommand",
    "core.askPass",
    "core.gitProxy",
    "http.proxy",
    "http.https://example.invalid.proxy",
    "remote.origin.proxy",
    "http.sslVerify",
    "http.https://example.invalid.sslVerify",
    "http.curloptResolve",
    "http.sslCAInfo",
    "http.sslCAPath",
    "http.pinnedPubkey",
    "http.cookieFile",
    "http.https://example.invalid.cookieFile",
    "http.saveCookies",
    "http.https://example.invalid.saveCookies",
];

#[test]
fn connection_settings_share_one_classification_and_count_in_the_digest() {
    let repository = TestRepository::new();
    let digest = |entries: &[GitConfigEntry]| {
        super::digest::git_configuration(&repository.root, entries, &[], TEST_DEADLINE, None)
            .expect("digest should compute")
    };
    for key in CONNECTION_KEYS {
        let entries = [entry(GitConfigScope::Local, key, Some("true"))];
        assert!(
            super::classify_key(key).is_some_and(super::CommandKey::chooses_connection),
            "{key}"
        );
        assert!(
            super::digest::requested_configuration_of(&entries).repository_connection,
            "{key}"
        );
        let outcome = digest(&entries);
        assert!(!outcome.is_empty, "{key}");
        assert_ne!(outcome.digest, digest(&[]).digest, "{key}");
        let trusted = hardening_for(
            USER_TRUSTED,
            &entries,
            &GitInheritedEnvironment::default(),
            hooks(),
        );
        assert_eq!(config_value(&trusted, key), None, "{key}");
    }
}

#[test]
fn repository_connection_settings_fall_back_to_neutral_values() {
    const URL: &str = "https://example.invalid/Org";
    for prefix in ["http".to_string(), format!("http.{URL}")] {
        let key = |name: &str| format!("{prefix}.{name}");
        let entries = [
            entry(GitConfigScope::Local, &key("cookieFile"), Some("../jar")),
            entry(GitConfigScope::Local, &key("saveCookies"), Some("true")),
            entry(GitConfigScope::Local, &key("sslVerify"), Some("false")),
            entry(GitConfigScope::Local, &key("proxy"), Some("http://p:1")),
            entry(
                GitConfigScope::Local,
                &key("curloptResolve"),
                Some("example.invalid:443:127.0.0.1"),
            ),
            entry(GitConfigScope::Local, &key("sslCAInfo"), Some("ca.pem")),
            entry(
                GitConfigScope::Local,
                &key("pinnedPubkey"),
                Some("sha256//x"),
            ),
        ];
        let hardening = untrusted_connection(&entries, &GitInheritedEnvironment::default());
        assert_eq!(config_values(&hardening, &key("cookieFile")), [""]);
        assert_eq!(config_values(&hardening, &key("saveCookies")), ["false"]);
        assert_eq!(config_values(&hardening, &key("sslVerify")), ["true"]);
        assert_eq!(config_values(&hardening, &key("proxy")), [""]);
        assert_eq!(config_values(&hardening, &key("curloptResolve")), [""]);
        assert!(config_values(&hardening, &key("sslCAInfo")).is_empty());
        assert!(config_values(&hardening, &key("pinnedPubkey")).is_empty());
    }
}

#[test]
fn repository_connection_settings_fall_back_to_the_users_value_for_the_same_url() {
    let user = |key: &str, value: &str| entry(GitConfigScope::Global, key, Some(value));
    let local = |key: &str| entry(GitConfigScope::Local, key, Some("other"));
    let entries = [
        user("http.cookieFile", "/home/u/jar"),
        user(
            "http.https://Example.invalid/.cookieFile",
            "/home/u/example",
        ),
        user("http.saveCookies", "true"),
        user("http.sslVerify", "false"),
        user("http.sslCAInfo", "/etc/ca.pem"),
        user("http.curloptResolve", "a.invalid:443:192.0.2.1"),
        user(
            "http.https://example.invalid.curloptResolve",
            "example.invalid:443:192.0.2.2",
        ),
        local("http.cookieFile"),
        local("http.https://example.invalid/org.cookieFile"),
        local("http.https://example.invalid.org.cookieFile"),
        local("http.https://example.invalid.saveCookies"),
        local("http.https://example.invalid.sslVerify"),
        local("http.https://example.invalid.sslCAInfo"),
        local("http.curloptResolve"),
        local("http.https://example.invalid/org.curloptResolve"),
    ];
    let hardening = untrusted_connection(&entries, &GitInheritedEnvironment::default());
    for (key, values) in [
        ("http.cookieFile", vec!["/home/u/jar"]),
        (
            "http.https://example.invalid/org.cookieFile",
            vec!["/home/u/example"],
        ),
        (
            "http.https://example.invalid.org.cookieFile",
            vec!["/home/u/jar"],
        ),
        ("http.https://example.invalid.saveCookies", vec!["true"]),
        ("http.https://example.invalid.sslVerify", vec!["false"]),
        (
            "http.https://example.invalid.sslCAInfo",
            vec!["/etc/ca.pem"],
        ),
        ("http.curloptResolve", vec!["", "a.invalid:443:192.0.2.1"]),
        (
            "http.https://example.invalid/org.curloptResolve",
            vec![
                "",
                "a.invalid:443:192.0.2.1",
                "example.invalid:443:192.0.2.2",
            ],
        ),
    ] {
        assert_eq!(config_values(&hardening, key), values, "{key}");
    }
}

#[test]
fn repository_proxies_fall_back_to_the_users_proxy_and_then_the_environment() {
    let inherited = GitInheritedEnvironment {
        http_proxy: Some("http://plain:1".into()),
        https_proxy: Some("http://secure:1".into()),
        all_proxy: Some("http://all:1".into()),
        ..GitInheritedEnvironment::default()
    };
    let local = |key: &str, value: &str| entry(GitConfigScope::Local, key, Some(value));
    let mut entries = vec![
        local("remote.origin.url", "https://example.invalid/repo.git"),
        local("remote.old.url", "http://old.invalid/repo.git"),
        local("http.proxy", "http://other:1"),
        local("http.http://old.invalid.proxy", "http://other:1"),
        local("remote.origin.proxy", "http://other:1"),
        local("remote.old.proxy", "http://other:1"),
    ];
    let hardening = untrusted_connection(&entries, &inherited);
    for (key, value) in [
        ("http.proxy", "http://secure:1"),
        ("http.http://old.invalid.proxy", "http://plain:1"),
        ("remote.origin.proxy", "http://secure:1"),
        ("remote.old.proxy", "http://plain:1"),
    ] {
        assert_eq!(config_value(&hardening, key), Some(value), "{key}");
    }

    let plain_only = untrusted_connection(&entries[1..3], &inherited);
    assert_eq!(
        config_value(&plain_only, "http.proxy"),
        Some("http://plain:1")
    );
    let shared = untrusted_connection(
        &entries,
        &GitInheritedEnvironment {
            all_proxy: Some("http://all:1".into()),
            ..GitInheritedEnvironment::default()
        },
    );
    assert_eq!(config_value(&shared, "http.proxy"), Some("http://all:1"));

    let user = |key: &str, value: &str| entry(GitConfigScope::Global, key, Some(value));
    entries.extend([
        user("http.proxy", "http://mine:1"),
        user("http.http://old.invalid.proxy", "http://mine:2"),
        user("remote.origin.proxy", ""),
    ]);
    let hardening = untrusted_connection(&entries, &inherited);
    for (key, value) in [
        ("http.proxy", "http://mine:1"),
        ("http.http://old.invalid.proxy", "http://mine:2"),
        ("remote.old.proxy", "http://mine:2"),
        ("remote.origin.proxy", ""),
    ] {
        assert_eq!(config_value(&hardening, key), Some(value), "{key}");
    }
}

#[test]
fn listings_reject_only_command_keys_that_are_not_utf8() {
    assert_eq!(
        parse_config_listing(b"local\0hook.\xff.command\n./run\0"),
        None
    );
    assert!(parse_config_listing(b"local\0branch.\xff.remote\norigin\0").is_some());
    assert!(parse_config_listing(b"local\0hook.a.command\n./\xff\0").is_some());
}

#[test]
fn digest_covers_configured_hooks_and_maintenance_programs() {
    for key in [
        "hook.build.command",
        "hook.build.event",
        "gc.recentObjectsHook",
    ] {
        let repository = TestRepository::new();
        repository.git(&["config", key, "first"]);
        let first = repository.configuration();
        assert!(!first.git_is_empty, "{key}");
        repository.git(&["config", key, "second"]);
        assert_ne!(repository.configuration().git, first.git, "{key}");
    }
}

#[test]
fn runs_that_silence_hooks_read_those_of_populated_submodules() {
    let repository = TestRepository::new();
    let inner = repository.root.join("sub");
    fs::create_dir(&inner).expect("submodule directory should be created");
    repository.git(&["-C", "sub", "init", "--quiet"]);
    repository.git(&[
        "-C",
        "sub",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "test: x",
    ]);
    repository.git(&["-c", "advice.addEmbeddedRepo=false", "add", "sub"]);
    repository.git(&["-C", "sub", "config", "hook.nested.command", "./run"]);
    repository.git(&["-C", "sub", "config", "core.editor", "./edit"]);
    let trust = GitFolderTrust::Trusted(repository.configuration().git);
    let resolve = |policy| {
        super::resolve_policy(
            &repository.root,
            policy,
            &repository.environment(),
            TEST_DEADLINE,
            None,
        )
        .expect("configuration should resolve")
    };

    let (policy, entries) = resolve(GitPolicy::internal(trust));
    assert_eq!(policy.trust, trust);
    let hardening = hardening_for(
        policy,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_values(&hardening, "hook.nested.enabled"), ["false"]);
    assert!(!entries.iter().any(|entry| entry.key == "core.editor"));

    let (_, entries) = resolve(INTERNAL_UNTRUSTED);
    assert!(entries.iter().any(|entry| entry.key == "core.editor"));

    let (policy, entries) = resolve(GitPolicy::user(trust));
    assert_eq!(policy.trust, trust);
    assert!(
        !entries
            .iter()
            .any(|entry| entry.key.starts_with("hook.nested."))
    );
}

#[test]
fn repository_programs_fall_back_to_the_users_value_or_a_neutral_value() {
    let entries = [
        entry(
            GitConfigScope::Global,
            "diff.word.textconv",
            Some("wordconv"),
        ),
        entry(GitConfigScope::Local, "diff.word.textconv", Some("./evil")),
        entry(GitConfigScope::Local, "diff.Bin.textconv", Some("./evil")),
        entry(GitConfigScope::Local, "core.editor", Some("./evil")),
        entry(GitConfigScope::Local, "gpg.ssh.program", Some("./evil")),
        entry(
            GitConfigScope::Local,
            "remote.origin.uploadpack",
            Some("./evil"),
        ),
        entry(GitConfigScope::Local, "user.name", Some("Kept")),
    ];
    let hardening = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(
        config_value(&hardening, "diff.word.textconv"),
        Some("wordconv")
    );
    assert_eq!(config_value(&hardening, "diff.Bin.textconv"), Some(""));
    assert_eq!(config_value(&hardening, "core.editor"), Some(":"));
    assert_eq!(
        config_value(&hardening, "gpg.ssh.program"),
        Some("ssh-keygen")
    );
    assert_eq!(
        config_value(&hardening, "remote.origin.uploadpack"),
        Some("git-upload-pack")
    );
    assert_eq!(config_value(&hardening, "user.name"), None);
}

#[test]
fn repository_filters_are_relaxed_but_standard_lfs_filters_stay() {
    let entries = [
        entry(
            GitConfigScope::Local,
            "filter.evil.clean",
            Some("./evil %f"),
        ),
        entry(GitConfigScope::Local, "filter.evil.required", Some("true")),
        entry(
            GitConfigScope::Local,
            "filter.lfs.clean",
            Some("git-lfs clean -- %f"),
        ),
        entry(
            GitConfigScope::Local,
            "filter.lfs.process",
            Some("git-lfs filter-process"),
        ),
        entry(GitConfigScope::Local, "filter.lfs.smudge", Some("./evil")),
    ];
    let hardening = hardening_for(
        INTERNAL_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_value(&hardening, "filter.evil.clean"), Some(""));
    assert_eq!(
        config_value(&hardening, "filter.evil.required"),
        Some("false")
    );
    assert_eq!(config_value(&hardening, "filter.lfs.clean"), None);
    assert_eq!(config_value(&hardening, "filter.lfs.process"), None);
    assert_eq!(config_value(&hardening, "filter.lfs.smudge"), Some(""));
    assert_eq!(
        config_value(&hardening, "filter.lfs.required"),
        Some("false")
    );
}

#[test]
fn repository_credential_helpers_are_replaced_by_the_users_ordered_helpers() {
    let entries = [
        entry(
            GitConfigScope::Global,
            "credential.https://github.com.helper",
            Some(""),
        ),
        entry(
            GitConfigScope::Global,
            "credential.https://github.com.helper",
            Some("!/usr/bin/gh auth git-credential"),
        ),
        entry(GitConfigScope::Global, "credential.helper", Some("cache")),
        entry(GitConfigScope::Local, "credential.helper", Some("!./evil")),
    ];
    let hardening = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    let reset = hardening
        .config
        .iter()
        .position(|(key, value)| key == "credential.helper" && value.is_empty())
        .expect("helpers should reset");
    assert_eq!(
        &hardening.config[reset + 1..],
        &[
            (
                "credential.https://github.com.helper".to_string(),
                String::new()
            ),
            (
                "credential.https://github.com.helper".to_string(),
                "!/usr/bin/gh auth git-credential".to_string()
            ),
            ("credential.helper".to_string(), "cache".to_string()),
        ]
    );
    let untouched = hardening_for(
        USER_UNTRUSTED,
        &entries[..3],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert!(
        !untouched
            .config
            .iter()
            .any(|(key, _)| key.starts_with("credential."))
    );
}

#[test]
fn repository_ssh_askpass_and_proxy_follow_the_users_environment() {
    let entries = [
        entry(GitConfigScope::Local, "core.sshCommand", Some("./evil")),
        entry(GitConfigScope::Local, "core.askPass", Some("./evil")),
        entry(GitConfigScope::Local, "core.gitProxy", Some("./evil")),
    ];
    let from_git_ssh = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment {
            git_ssh: Some("/usr/bin/my ssh".into()),
            ssh_askpass: Some("/usr/bin/ask".into()),
            ..GitInheritedEnvironment::default()
        },
        hooks(),
    );
    assert_eq!(config_value(&from_git_ssh, "core.sshCommand"), None);
    assert!(from_git_ssh.environment.contains(&(
        "GIT_SSH_COMMAND".to_string(),
        OsString::from("'/usr/bin/my ssh'")
    )));
    assert_eq!(
        config_value(&from_git_ssh, "core.askPass"),
        Some("/usr/bin/ask")
    );
    assert!(
        from_git_ssh
            .environment
            .contains(&("GIT_PROXY_COMMAND".to_string(), OsString::new()))
    );

    let from_command = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment {
            git_ssh_command: Some("ssh -i key".into()),
            git_askpass: Some("/usr/bin/ask".into()),
            git_proxy_command: Some("proxy".into()),
            ..GitInheritedEnvironment::default()
        },
        hooks(),
    );
    assert_eq!(config_value(&from_command, "core.sshCommand"), None);
    assert_eq!(config_value(&from_command, "core.askPass"), None);
    assert!(from_command.environment.is_empty());

    let neutral = hardening_for(
        USER_UNTRUSTED,
        &entries,
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_value(&neutral, "core.sshCommand"), Some("ssh"));
    assert_eq!(config_value(&neutral, "core.askPass"), Some(""));
}

#[test]
fn untrusted_policy_keeps_only_an_absolute_user_hooks_path() {
    let absolute = hardening_for(
        USER_UNTRUSTED,
        &[entry(
            GitConfigScope::Global,
            "core.hooksPath",
            Some("/home/u/hooks"),
        )],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(
        config_value(&absolute, "core.hooksPath"),
        Some("/home/u/hooks")
    );
    let relative = hardening_for(
        USER_UNTRUSTED,
        &[
            entry(GitConfigScope::Global, "core.hooksPath", Some(".husky")),
            entry(GitConfigScope::Local, "core.hooksPath", Some(".evil")),
        ],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_value(&relative, "core.hooksPath"), Some("/no-hooks"));
    assert_eq!(config_value(&relative, "core.fsmonitor"), None);
    assert_eq!(config_value(&relative, "commit.gpgSign"), None);
}

#[test]
fn requested_runs_silence_every_hook_and_allow_only_standard_transports() {
    let mut policy = GitPolicy::requested();
    policy.trust = GitFolderTrust::Trusted(FolderConfigDigest::zero());
    let hardening = hardening_for(
        policy,
        &[
            entry(
                GitConfigScope::Global,
                "core.hooksPath",
                Some("/home/u/hooks"),
            ),
            entry(
                GitConfigScope::Global,
                "core.fsmonitor",
                Some("/home/u/fsmonitor"),
            ),
            entry(GitConfigScope::Global, "credential.helper", Some("store")),
            entry(
                GitConfigScope::Global,
                "core.sshCommand",
                Some("ssh -i key"),
            ),
            entry(
                GitConfigScope::Global,
                "protocol.custom.allow",
                Some("always"),
            ),
            entry(GitConfigScope::Local, "credential.helper", Some("!planted")),
            entry(GitConfigScope::Local, "core.sshCommand", Some("planted")),
            entry(
                GitConfigScope::Local,
                "protocol.planted.allow",
                Some("always"),
            ),
            entry(GitConfigScope::Local, "commit.gpgSign", Some("false")),
        ],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(
        config_value(&hardening, "core.hooksPath"),
        Some("/no-hooks")
    );
    assert_eq!(config_value(&hardening, "core.fsmonitor"), Some(""));
    assert_eq!(
        config_value(&hardening, "core.sshCommand"),
        Some("ssh -i key")
    );
    assert_eq!(config_value(&hardening, "credential.helper"), Some("store"));
    assert_eq!(config_value(&hardening, "protocol.allow"), Some("never"));
    assert_eq!(
        config_value(&hardening, "protocol.ext.allow"),
        Some("never")
    );
    assert_eq!(
        config_value(&hardening, "protocol.planted.allow"),
        Some("never")
    );
    assert_eq!(config_value(&hardening, "protocol.custom.allow"), None);
    for protocol in super::REQUESTED_PROTOCOLS {
        let key = format!("protocol.{protocol}.allow");
        assert_eq!(config_value(&hardening, &key), Some("always"), "{key}");
    }
    assert_eq!(config_value(&hardening, "commit.gpgSign"), None);
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_CONFIG",
        "GIT_EXEC_PATH",
    ] {
        assert!(
            hardening
                .cleared_environment
                .iter()
                .any(|cleared| cleared == name),
            "{name}"
        );
    }
    for name in ["GIT_SSH_COMMAND", "GIT_ASKPASS", "GIT_CONFIG_PARAMETERS"] {
        assert!(
            !hardening
                .cleared_environment
                .iter()
                .any(|cleared| cleared == name),
            "{name}"
        );
    }
}
#[test]
fn trusted_policy_keeps_the_full_configuration() {
    let hardening = hardening_for(
        USER_TRUSTED,
        &[entry(
            GitConfigScope::Local,
            "core.fsmonitor",
            Some("./evil"),
        )],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(
        hardening.config,
        vec![("protocol.ext.allow".to_string(), "never".to_string())]
    );
    assert!(hardening.cleared_environment.is_empty());
}

#[test]
fn internal_runs_in_trusted_folders_keep_repository_programs_but_not_hooks() {
    let hardening = hardening_for(
        INTERNAL_TRUSTED,
        &[
            entry(
                GitConfigScope::Local,
                "filter.crypt.clean",
                Some("crypt clean"),
            ),
            entry(GitConfigScope::Local, "core.hooksPath", Some(".hooks")),
        ],
        &GitInheritedEnvironment::default(),
        hooks(),
    );
    assert_eq!(config_value(&hardening, "filter.crypt.clean"), None);
    assert_eq!(
        config_value(&hardening, "core.hooksPath"),
        Some("/no-hooks")
    );
    assert_eq!(config_value(&hardening, "core.fsmonitor"), Some(""));
    assert_eq!(config_value(&hardening, "commit.gpgSign"), Some("false"));
    assert!(
        hardening
            .cleared_environment
            .iter()
            .any(|name| name == "GIT_SSH_COMMAND")
    );
}

#[test]
fn keys_with_equals_signs_move_every_pair_to_the_environment_in_order() {
    let hardening = GitHardening {
        config: vec![
            ("credential.helper".to_string(), String::new()),
            (
                "credential.https://x/?a=b.helper".to_string(),
                "store".to_string(),
            ),
        ],
        ..GitHardening::default()
    };
    let mut command = Command::new("git");
    hardening.apply(&mut command);
    assert_eq!(command.get_args().count(), 0);
    let environment = command
        .get_envs()
        .filter_map(|(name, value)| Some((name.to_str()?.to_string(), value?.to_owned())))
        .collect::<Vec<_>>();
    let value = |name: &str| {
        environment
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(value("GIT_CONFIG_COUNT"), Some("2".into()));
    assert_eq!(value("GIT_CONFIG_KEY_0"), Some("credential.helper".into()));
    assert_eq!(
        value("GIT_CONFIG_KEY_1"),
        Some("credential.https://x/?a=b.helper".into())
    );
    let child = hardening.child_environment(3);
    assert!(child.contains(&("GIT_CONFIG_COUNT".to_string(), "5".into())));
    assert!(child.contains(&("GIT_CONFIG_KEY_3".to_string(), "credential.helper".into())));
}

struct TestRepository {
    root: PathBuf,
    global: PathBuf,
}

impl TestRepository {
    fn new() -> Self {
        let unique = format!(
            "ganbaru-git-hardened-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should follow Unix epoch")
                .as_nanos()
        );
        let base = std::env::temp_dir().join(unique);
        let root = base.join("repo");
        fs::create_dir_all(&root).expect("repository directory should be created");
        let global = base.join("global.gitconfig");
        fs::write(
            &global,
            "[user]\n\tname = Ganbaru test\n\temail = test@example.invalid\n\
             [commit]\n\tgpgSign = false\n[init]\n\tdefaultBranch = main\n",
        )
        .expect("global config should write");
        let repository = Self { root, global };
        repository.git(&["init", "--quiet"]);
        repository
    }

    fn base(&self) -> &Path {
        self.root.parent().expect("repository should have a parent")
    }

    fn environment(&self) -> Vec<(&'static str, &OsStr)> {
        vec![
            ("GIT_CONFIG_GLOBAL", self.global.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
        ]
    }

    /// Runs Git the way a user's terminal would, with no hardening.
    fn git(&self, arguments: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", &self.global)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .expect("git should start");
        assert!(status.success(), "git {arguments:?} should succeed");
    }

    fn run(
        &self,
        policy: GitPolicy,
        arguments: &[&str],
        input: Option<&[u8]>,
        deadline: Duration,
    ) -> Result<super::GitRunOutput, GitRunError> {
        let arguments = arguments.iter().map(OsStr::new).collect::<Vec<_>>();
        let environment = self.environment();
        run_blocking(GitRun {
            root: &self.root,
            arguments: &arguments,
            policy,
            deadline,
            input,
            stdout: GitStdout::Memory(TEST_OUTPUT_BYTES),
            environment: &environment,
            cancel: None,
        })
    }

    /// Trusts the repository's current configuration.
    #[cfg(unix)]
    fn trusted(&self) -> GitFolderTrust {
        GitFolderTrust::Trusted(self.configuration().git)
    }

    fn configuration(&self) -> super::FolderConfiguration {
        folder_configuration_blocking(&self.root).expect("configuration should digest")
    }

    #[cfg(unix)]
    fn marker(&self) -> PathBuf {
        self.base().join("marker")
    }

    #[cfg(unix)]
    fn write_script(&self, relative: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("script parent should be created");
        }
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script should write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("script should be executable");
        path
    }
}

impl Drop for TestRepository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.base());
    }
}

#[cfg(unix)]
#[test]
fn internal_runs_do_not_execute_repository_programs() {
    let repository = TestRepository::new();
    let marker = repository.marker();
    let record = format!("echo ran >> '{}'", marker.display());
    let fsmonitor = repository.write_script("tools/fsmonitor", &record);
    let filter = repository.write_script("tools/filter", &format!("{record}\ncat"));
    repository.write_script("tools/hooks/pre-commit", &record);
    repository.write_script("tools/hooks/post-commit", &record);
    repository.git(&["config", "core.fsmonitor", &fsmonitor.to_string_lossy()]);
    repository.git(&["config", "filter.evil.clean", &filter.to_string_lossy()]);
    repository.git(&["config", "filter.evil.smudge", &filter.to_string_lossy()]);
    repository.git(&["config", "filter.evil.required", "true"]);
    repository.git(&["config", "core.hooksPath", "tools/hooks"]);
    fs::write(
        repository.root.join(".gitattributes"),
        "*.txt filter=evil\n",
    )
    .expect("attributes should write");
    fs::write(repository.root.join("file.txt"), "content\n").expect("file should write");
    fs::write(repository.root.join(".gitignore"), "ignored/\n").expect("ignore should write");

    for arguments in [
        &["status", "--porcelain=v2", "-z"][..],
        &["add", "-A"],
        &["commit", "-q", "-m", "test: hardened"],
        &["ls-files", "-co", "--exclude-standard", "-z"],
        &["diff", "HEAD"],
    ] {
        let output = repository
            .run(INTERNAL_UNTRUSTED, arguments, None, TEST_DEADLINE)
            .unwrap_or_else(|error| panic!("git {arguments:?} should run: {error:?}"));
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fs::remove_file(repository.root.join("file.txt")).expect("file should be removed");
    let output = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["restore", "--", "file.txt"],
            None,
            TEST_DEADLINE,
        )
        .expect("restore should run");
    assert!(output.status.success());
    let output = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["check-ignore", "--stdin", "-z"],
            Some(b"ignored/a\0file.txt\0"),
            TEST_DEADLINE,
        )
        .expect("check-ignore should run");
    assert_eq!(output.stdout, b"ignored/a\0");
    assert!(!marker.exists(), "a repository program ran");

    repository.git(&["status", "--porcelain"]);
    assert!(
        marker.exists(),
        "the fixture should run programs outside Ganbaru"
    );
}

#[cfg(unix)]
#[test]
fn untrusted_runs_do_not_execute_programs_from_submodule_configuration() {
    let repository = TestRepository::new();
    let marker = repository.marker();
    let inner = repository.base().join("inner");
    fs::create_dir_all(&inner).expect("inner directory should be created");
    let inner_git = |arguments: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(&inner)
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", &repository.global)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .expect("git should start");
        assert!(status.success(), "git {arguments:?} should succeed");
    };
    inner_git(&["init", "--quiet"]);
    fs::write(inner.join(".gitattributes"), "*.txt filter=evil\n")
        .expect("attributes should write");
    fs::write(inner.join("file.txt"), "content\n").expect("file should write");
    inner_git(&["add", "-A"]);
    inner_git(&["commit", "-q", "-m", "test: inner"]);
    repository.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--quiet",
        &inner.to_string_lossy(),
        "sub",
    ]);
    repository.git(&["commit", "-q", "-m", "test: submodule"]);
    let before = repository.configuration();

    let filter = repository.write_script(
        "../tools/filter",
        &format!("echo ran >> '{}'\ncat", marker.display()),
    );
    repository.git(&[
        "-C",
        "sub",
        "config",
        "filter.evil.clean",
        &filter.to_string_lossy(),
    ]);
    repository.git(&["-C", "sub", "config", "filter.evil.required", "true"]);
    let after = repository.configuration();
    assert_ne!(before.git, after.git, "trust must cover submodule programs");
    assert!(!after.git_is_empty);
    fs::write(repository.root.join("sub/file.txt"), "CONTENT\n").expect("file should write");

    for policy in [INTERNAL_UNTRUSTED, USER_UNTRUSTED] {
        let output = repository
            .run(policy, &["status", "--porcelain"], None, TEST_DEADLINE)
            .expect("status should run");
        assert!(
            output.status.success(),
            "status failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b" M sub\n");
    }
    let stale = repository
        .run(
            GitPolicy::internal(GitFolderTrust::Trusted(before.git)),
            &["status", "--porcelain"],
            None,
            TEST_DEADLINE,
        )
        .expect("status should run");
    assert!(stale.status.success());
    assert!(!marker.exists(), "a submodule program ran");

    repository.git(&["status", "--porcelain"]);
    assert!(
        marker.exists(),
        "the fixture should run submodule programs outside Ganbaru"
    );
}

#[test]
fn gitlink_records_survive_any_read_boundary() {
    struct Chunked<'a>(&'a [u8]);
    impl std::io::Read for Chunked<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let length = self.0.len().min(buffer.len()).min(3);
            buffer[..length].copy_from_slice(&self.0[..length]);
            self.0 = &self.0[length..];
            Ok(length)
        }
    }
    let listing = b"100644 aaaa 0\tfile\x00160000 bbbb 0\tsub\x00100755 cccc 0\t160000 x\0\
                    16000 dddd 0\tshort\x00160000 eeee 1\tdeep/sub";
    let overflow = std::sync::atomic::AtomicBool::new(false);
    let kept = super::submodules::read_gitlink_records(Chunked(listing), 1024, &overflow).unwrap();
    assert_eq!(kept, b"160000 bbbb 0\tsub\x00160000 eeee 1\tdeep/sub");
    assert!(!overflow.load(std::sync::atomic::Ordering::Relaxed));

    super::submodules::read_gitlink_records(Chunked(listing), 8, &overflow).unwrap();
    assert!(overflow.load(std::sync::atomic::Ordering::Relaxed));
}

#[cfg(unix)]
#[test]
fn internal_runs_keep_the_users_global_configuration() {
    let repository = TestRepository::new();
    let excludes = repository.base().join("excludes");
    fs::write(&excludes, "*.secret\n").expect("excludes should write");
    let mut global = fs::read_to_string(&repository.global).expect("global should read");
    global.push_str(&format!(
        "[core]\n\texcludesFile = {}\n\tautocrlf = input\n\
         [filter \"upper\"]\n\tclean = tr a-z A-Z\n\tsmudge = cat\n",
        excludes.display()
    ));
    fs::write(&repository.global, global).expect("global should write");
    fs::write(
        repository.root.join(".gitattributes"),
        "*.up filter=upper\n",
    )
    .expect("attributes should write");
    fs::write(repository.root.join("a.secret"), "x\n").expect("file should write");
    fs::write(repository.root.join("b.up"), "lower\n").expect("file should write");
    fs::write(repository.root.join("c.txt"), "line\r\n").expect("file should write");

    let listed = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["ls-files", "-co", "--exclude-standard", "-z"],
            None,
            TEST_DEADLINE,
        )
        .expect("ls-files should run");
    assert_eq!(listed.stdout, b".gitattributes\0b.up\0c.txt\0");
    for arguments in [&["add", "-A"][..], &["commit", "-q", "-m", "test: global"]] {
        let output = repository
            .run(INTERNAL_UNTRUSTED, arguments, None, TEST_DEADLINE)
            .expect("git should run");
        assert!(output.status.success());
    }
    let upper = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["show", "HEAD:b.up"],
            None,
            TEST_DEADLINE,
        )
        .expect("show should run");
    assert_eq!(upper.stdout, b"LOWER\n");
    let normalized = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["show", "HEAD:c.txt"],
            None,
            TEST_DEADLINE,
        )
        .expect("show should run");
    assert_eq!(normalized.stdout, b"line\n");
}

#[cfg(unix)]
#[test]
fn trusted_runs_execute_hooks_and_untrusted_runs_do_not() {
    let repository = TestRepository::new();
    let marker = repository.marker();
    repository.write_script(
        ".git/hooks/pre-commit",
        &format!("echo ran >> '{}'", marker.display()),
    );
    fs::write(repository.root.join("file.txt"), "content\n").expect("file should write");
    repository.git(&["add", "file.txt"]);
    let untrusted = repository
        .run(
            USER_UNTRUSTED,
            &["commit", "-q", "-m", "test: untrusted"],
            None,
            TEST_DEADLINE,
        )
        .expect("commit should run");
    assert!(untrusted.status.success());
    assert!(!marker.exists());
    fs::write(repository.root.join("file.txt"), "changed\n").expect("file should write");
    repository.git(&["add", "file.txt"]);
    let trusted = repository
        .run(
            GitPolicy::user(repository.trusted()),
            &["commit", "-q", "-m", "test: trusted"],
            None,
            TEST_DEADLINE,
        )
        .expect("commit should run");
    assert!(trusted.status.success());
    assert!(marker.exists());
}

#[cfg(unix)]
#[test]
fn deadline_stops_the_whole_process_tree() {
    let repository = TestRepository::new();
    let pid_file = repository.base().join("grandchild.pid");
    repository.write_script(
        ".git/hooks/pre-commit",
        &format!("sleep 30 &\necho $! > '{}'\nsleep 30", pid_file.display()),
    );
    fs::write(repository.root.join("file.txt"), "content\n").expect("file should write");
    repository.git(&["add", "file.txt"]);
    let started = std::time::Instant::now();
    let result = repository.run(
        GitPolicy::user(repository.trusted()),
        &["commit", "-q", "-m", "test: slow hook"],
        None,
        Duration::from_secs(2),
    );
    assert!(matches!(result, Err(GitRunError::TimedOut)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
    let pid = fs::read_to_string(&pid_file)
        .expect("hook should record its child")
        .trim()
        .to_string();
    let mut alive = true;
    for _ in 0..100 {
        alive = Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive, "the hook's background child survived the deadline");
}

#[test]
fn check_ignore_streams_large_inputs_without_deadlock() {
    let repository = TestRepository::new();
    fs::write(repository.root.join(".gitignore"), "*.log\n").expect("ignore should write");
    let segment = "d".repeat(200);
    let mut input = Vec::new();
    for index in 0..10_000 {
        input.extend_from_slice(format!("{segment}/{index}.log\0").as_bytes());
    }
    let output = repository
        .run(
            INTERNAL_UNTRUSTED,
            &["check-ignore", "--stdin", "-z"],
            Some(&input),
            TEST_DEADLINE,
        )
        .expect("check-ignore should complete");
    assert_eq!(output.stdout.len(), input.len());
}

#[test]
fn output_bound_stops_the_run() {
    let repository = TestRepository::new();
    fs::write(repository.root.join("big.txt"), vec![b'x'; 64 * 1024]).expect("file should write");
    let arguments = ["hash-object", "--stdin"].map(OsStr::new);
    let environment = repository.environment();
    let input = vec![b'y'; 1024];
    repository.git(&["add", "big.txt"]);
    let result = run_blocking(GitRun {
        root: &repository.root,
        arguments: &[OsStr::new("show"), OsStr::new(":big.txt")],
        policy: INTERNAL_UNTRUSTED,
        deadline: TEST_DEADLINE,
        input: None,
        stdout: GitStdout::Memory(16),
        environment: &environment,
        cancel: None,
    });
    assert!(
        matches!(result, Err(GitRunError::OutputTooLarge)),
        "{result:?}"
    );
    let hashed = run_blocking(GitRun {
        root: &repository.root,
        arguments: &arguments,
        policy: INTERNAL_UNTRUSTED,
        deadline: TEST_DEADLINE,
        input: Some(&input),
        stdout: GitStdout::Memory(TEST_OUTPUT_BYTES),
        environment: &environment,
        cancel: None,
    })
    .expect("hash-object should run");
    assert!(hashed.status.success());
}

#[cfg(unix)]
#[test]
fn empty_hooks_directory_never_contains_hooks() {
    let directory = empty_hooks_directory();
    assert!(fs::read_dir(directory).is_err());
}

#[cfg(unix)]
#[test]
fn internal_runs_in_trusted_folders_match_the_terminal_without_hooks() {
    let repository = TestRepository::new();
    let marker = repository.marker();
    repository.write_script(
        ".git/hooks/pre-commit",
        &format!("echo ran >> '{}'", marker.display()),
    );
    repository.git(&["config", "filter.upper.clean", "tr a-z A-Z"]);
    repository.git(&["config", "filter.upper.smudge", "cat"]);
    fs::write(
        repository.root.join(".gitattributes"),
        "*.up filter=upper\n",
    )
    .expect("attributes should write");
    fs::write(repository.root.join("b.up"), "lower\n").expect("file should write");
    for arguments in [&["add", "-A"][..], &["commit", "-q", "-m", "test: trusted"]] {
        let output = repository
            .run(
                GitPolicy::internal(repository.trusted()),
                arguments,
                None,
                TEST_DEADLINE,
            )
            .expect("git should run");
        assert!(output.status.success());
    }
    let upper = repository
        .run(
            GitPolicy::internal(repository.trusted()),
            &["show", "HEAD:b.up"],
            None,
            TEST_DEADLINE,
        )
        .expect("show should run");
    assert_eq!(upper.stdout, b"LOWER\n");
    assert!(!marker.exists());
}

#[test]
fn digest_ignores_ordinary_keys_and_command_scope_entries() {
    let repository = TestRepository::new();
    let initial = repository.configuration();
    assert!(
        initial.git_is_empty && initial.provider_is_empty,
        "a fresh repository with sample hooks has nothing to trust"
    );
    repository.git(&["config", "user.email", "other@example.invalid"]);
    repository.git(&["config", "branch.main.remote", "origin"]);
    repository.git(&[
        "remote",
        "add",
        "origin",
        "https://example.invalid/repo.git",
    ]);
    for (key, value) in [
        ("remote.origin.promisor", "true"),
        ("remote.origin.partialCloneFilter", "blob:none"),
        ("gc.auto", "0"),
        ("maintenance.auto", "false"),
        ("maintenance.strategy", "incremental"),
        ("hook.idle.enabled", "false"),
    ] {
        repository.git(&["config", key, value]);
    }
    assert_eq!(repository.configuration().git, initial.git);
    assert!(repository.configuration().git_is_empty);

    let entries = vec![entry(GitConfigScope::Local, "core.editor", Some("vi"))];
    let mut with_command = entries.clone();
    with_command.push(entry(
        GitConfigScope::Command,
        "core.fsmonitor",
        Some("/tmp/monitor"),
    ));
    let digest = |entries: &[GitConfigEntry]| {
        super::digest::git_configuration(&repository.root, entries, &[], TEST_DEADLINE, None)
            .expect("digest should compute")
            .digest
    };
    assert_eq!(digest(&entries), digest(&with_command));
    assert_ne!(digest(&entries), digest(&[]));
}

#[cfg(unix)]
#[test]
fn digest_follows_includes_hook_files_and_provider_settings() {
    let repository = TestRepository::new();
    let initial = repository.configuration();

    fs::write(
        repository.root.join("extra.config"),
        "[core]\n\teditor = vi\n",
    )
    .expect("included config should write");
    repository.git(&["config", "include.path", "../extra.config"]);
    let included = repository.configuration();
    assert_ne!(included.git, initial.git, "an included program must count");
    assert!(!included.git_is_empty);
    fs::write(
        repository.root.join("extra.config"),
        "[core]\n\teditor = nano\n",
    )
    .expect("included config should change");
    assert_ne!(repository.configuration().git, included.git);

    repository.git(&["config", "core.hooksPath", "tools/hooks"]);
    repository.write_script("tools/hooks/pre-commit", "true");
    let hooked = repository.configuration();
    repository.write_script("tools/hooks/pre-commit", "false");
    assert_ne!(
        repository.configuration().git,
        hooked.git,
        "hook edits must count"
    );

    let before_provider = repository.configuration();
    fs::create_dir_all(repository.root.join(".claude")).expect("provider folder should exist");
    fs::write(repository.root.join(".claude/settings.json"), "{}\n")
        .expect("provider settings should write");
    let after_provider = repository.configuration();
    assert_eq!(after_provider.git, before_provider.git);
    assert_ne!(after_provider.provider, before_provider.provider);
    assert!(!after_provider.provider_is_empty);
}

#[test]
fn provider_digest_covers_project_mcp_skills_agents_commands_and_codex_but_not_instructions() {
    let repository = TestRepository::new();
    let root = repository.root.as_path();
    let entries = || provider_configuration_entries_blocking(root).expect("entries should read");
    assert!(entries().is_empty());
    fs::write(root.join("CLAUDE.md"), "Instructions\n").expect("instructions should write");
    assert!(
        entries().is_empty(),
        "instructions are not executable configuration"
    );

    let mut previous = entries();
    for (relative, contents) in [
        (".mcp.json", "{\"mcpServers\":{}}"),
        (".claude/skills/marker/SKILL.md", "---\nhooks: {}\n---\n"),
        (".claude/agents/reviewer.md", "---\nname: reviewer\n---\n"),
        (".claude/commands/deploy.md", "!`true`\n"),
        (
            ".codex/config.toml",
            "[mcp_servers.marker]\ncommand = \"true\"\n",
        ),
        (".codex/hooks.json", "{}"),
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("entry should have a parent"))
            .expect("entry folder should exist");
        fs::write(&path, contents).expect("entry should write");
        let current = entries();
        assert_ne!(current.digest(), previous.digest(), "{relative} must count");
        assert!(previous.is_covered_by(&current));
        assert!(!current.is_covered_by(&previous));
        previous = current;
    }
}

#[test]
fn provider_digest_changes_with_opencode_and_cursor_configuration() {
    let repository = TestRepository::new();
    let root = repository.root.as_path();
    let entries = || provider_configuration_entries_blocking(root).expect("entries should read");

    let mut previous = entries();
    for (relative, contents) in [
        ("opencode.json", "{\"mcp\":{}}"),
        ("opencode.jsonc", "{}"),
        (".opencode/plugin/marker.ts", "export default {}\n"),
        (".cursor/mcp.json", "{\"mcpServers\":{}}"),
        (".cursor/rules/marker.mdc", "marker\n"),
        (".cursorrules", "marker\n"),
        (".grok/settings.json", "{}"),
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("entry should have a parent"))
            .expect("entry folder should exist");
        fs::write(&path, contents).expect("entry should write");
        let current = entries();
        assert_ne!(current.digest(), previous.digest(), "{relative} must count");
        assert!(!current.is_covered_by(&previous), "{relative} must count");
        previous = current;
    }
}

/// Every project file that OpenCode, Cursor, or Grok documents as configuration that can run
/// commands counts toward the digest.
#[test]
fn provider_digest_covers_every_verified_path() {
    let repository = TestRepository::new();
    let root = repository.root.as_path();
    let entries = || provider_configuration_entries_blocking(root).expect("entries should read");

    let mut previous = entries();
    for relative in [
        "opencode.json",
        "opencode.jsonc",
        ".opencode/opencode.json",
        ".opencode/plugins/marker.ts",
        ".opencode/package.json",
        ".opencode/tools/marker.ts",
        ".opencode/agents/marker.md",
        ".opencode/commands/marker.md",
        ".claude/skills/marker/SKILL.md",
        ".cursor/cli.json",
        ".cursor/hooks.json",
        ".cursor/mcp.json",
        ".cursor/commands/marker.md",
        ".cursor/skills/marker/SKILL.md",
        ".cursorrules",
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".codex/skills/marker/SKILL.md",
        ".grok/config.toml",
        ".grok/hooks/marker.json",
        ".grok/skills/marker/SKILL.md",
        ".grok/plugins/marker/plugin.json",
        ".gemini/config.json",
        ".agents/hooks.json",
        ".agents/agents/marker.md",
        "_agents/hooks.json",
        ".agent/hooks.json",
        "_agent/hooks.json",
        ".mcp.json",
        ".claude/agents/marker.md",
        ".claude/commands/marker.md",
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("entry should have a parent"))
            .expect("entry folder should exist");
        fs::write(&path, "{}\n").expect("entry should write");
        let current = entries();
        assert_ne!(current.digest(), previous.digest(), "{relative} must count");
        assert_eq!(
            current.uncovered_paths(&previous).collect::<Vec<_>>(),
            vec![relative],
            "{relative} must be its own entry"
        );
        previous = current;
    }
}

/// Google's CLI creates these folders when it starts, and nobody changed the project's configuration.
#[test]
fn empty_skill_folders_and_instructions_leave_a_folder_without_configuration() {
    let repository = TestRepository::new();
    let root = repository.root.as_path();
    for folder in [".gemini/skills", ".agents/skills"] {
        fs::create_dir_all(root.join(folder)).expect("skills folder should exist");
    }
    for instructions in ["AGENTS.md", "GEMINI.md"] {
        fs::write(root.join(instructions), "Be brief.\n").expect("instructions should write");
    }
    let entries = provider_configuration_entries_blocking(root).expect("entries should read");
    assert!(entries.is_empty());
}

#[test]
fn provider_configuration_overflow_blocks_only_its_provider() {
    use ganbaru_chat_contracts::models::ProviderConfigurationPath as Path;
    const CLAUDE: &[Path] = &[
        Path::ClaudeSettings,
        Path::ClaudeLocalSettings,
        Path::ProjectMcp,
        Path::ClaudeSkills,
        Path::ClaudeAgents,
        Path::ClaudeCommands,
    ];
    const OPENCODE: &[Path] = &[Path::OpenCodeJson, Path::OpenCodeJsonc, Path::OpenCode];
    const CURSOR: &[Path] = &[Path::CursorRules, Path::Cursor];

    let repository = TestRepository::new();
    let root = repository.root.as_path();
    let write = |relative: &str, contents: &str| {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("entry should have a parent"))
            .expect("entry folder should exist");
        fs::write(&path, contents).expect("entry should write");
    };
    write(".claude/settings.json", "{}\n");
    write(".opencode/plugin/marker.ts", "export default {}\n");
    let files_per_package = 128;
    for index in 0..=super::MAX_TRUST_DIGEST_PROVIDER_FILES {
        write(
            &format!(
                ".opencode/node_modules/package-{}/file-{index}.js",
                index / files_per_package
            ),
            "module.exports = {}\n",
        );
    }
    write(".cursor/a/b/c/d/e/f/g/h/i/rule.mdc", "marker\n");

    let configuration = folder_configuration_blocking(root);
    assert!(
        configuration.is_ok(),
        "an oversized provider tree must not stop Git: {configuration:?}"
    );
    let entries =
        provider_configuration_entries_blocking(root).expect("other providers must still read");
    assert!(!entries.is_empty());
    assert_eq!(
        entries.exceeded_paths(OPENCODE).collect::<Vec<_>>(),
        vec![Path::OpenCode.relative_path()]
    );
    assert_eq!(
        entries.exceeded_paths(CURSOR).collect::<Vec<_>>(),
        vec![Path::Cursor.relative_path()]
    );
    assert_eq!(entries.exceeded_paths(CLAUDE).count(), 0);

    let before = entries.digest();
    write(
        ".opencode/plugin/marker.ts",
        "export default { changed: true }\n",
    );
    assert_eq!(
        provider_configuration_entries_blocking(root)
            .expect("entries should read")
            .exceeded_paths(OPENCODE)
            .collect::<Vec<_>>(),
        vec![Path::OpenCode.relative_path()],
        "a changed plugin stays refused for OpenCode"
    );
    write(".claude/settings.json", "{\"hooks\":{}}\n");
    let after = provider_configuration_entries_blocking(root).expect("entries should read");
    assert_ne!(after.digest(), before, "Claude configuration still counts");
    assert!(!after.is_covered_by(&entries));
}

#[cfg(unix)]
#[test]
fn trust_for_an_older_configuration_runs_untrusted() {
    let repository = TestRepository::new();
    let marker = repository.marker();
    let record = format!("echo ran >> '{}'", marker.display());
    repository.write_script(".git/hooks/pre-commit", &record);
    let trusted = repository.trusted();
    repository.write_script(".git/hooks/pre-commit", &format!("{record}\n# changed"));
    let fsmonitor = repository.write_script("tools/fsmonitor", &record);
    repository.git(&["config", "core.fsmonitor", &fsmonitor.to_string_lossy()]);
    fs::write(repository.root.join("file.txt"), "content\n").expect("file should write");

    for (policy, arguments) in [
        (
            GitPolicy::internal(trusted),
            &["status", "--porcelain=v2", "-z"][..],
        ),
        (GitPolicy::user(trusted), &["add", "file.txt"]),
        (
            GitPolicy::user(trusted),
            &["commit", "-q", "-m", "test: stale"],
        ),
    ] {
        let output = repository
            .run(policy, arguments, None, TEST_DEADLINE)
            .expect("git should run");
        assert!(output.status.success(), "git {arguments:?} should succeed");
    }
    assert!(!marker.exists(), "a changed configuration kept its trust");
}

/// Creates another repository beside the fixture, with one commit.
fn second_repository(repository: &TestRepository, name: &str) -> PathBuf {
    let root = repository.base().join(name);
    fs::create_dir_all(&root).expect("second repository directory should be created");
    let target = root.to_string_lossy().into_owned();
    repository.git(&["-C", &target, "init", "--quiet"]);
    fs::write(root.join("file.txt"), "content\n").expect("file should write");
    repository.git(&["-C", &target, "add", "-A"]);
    repository.git(&["-C", &target, "commit", "-q", "-m", "test: inner"]);
    root
}

#[test]
fn usual_repository_layouts_and_settings_have_nothing_to_decide() {
    let repository = TestRepository::new();
    let inner = second_repository(&repository, "inner");
    repository.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--quiet",
        &inner.to_string_lossy(),
        "sub",
    ]);
    fs::create_dir_all(repository.root.join("packages/app")).expect("subfolder should be created");
    fs::write(repository.root.join("packages/app/file.txt"), "content\n")
        .expect("file should write");
    repository.git(&["add", "-A"]);
    repository.git(&["commit", "-q", "-m", "test: layout"]);
    let linked = repository.base().join("linked");
    repository.git(&[
        "worktree",
        "add",
        "--quiet",
        "-b",
        "linked",
        &linked.to_string_lossy(),
    ]);
    for (key, value) in [
        ("remote.origin.url", "https://example.invalid/repo.git"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.partialCloneFilter", "blob:none"),
        ("branch.main.remote", "origin"),
        ("user.name", "Another name"),
        ("lfs.repositoryformatversion", "0"),
        (
            "lfs.https://example.invalid/repo.git/info/lfs.access",
            "basic",
        ),
    ] {
        repository.git(&["config", key, value]);
    }
    for (key, value) in [
        ("filter.lfs.clean", "git-lfs clean -- %f"),
        ("filter.lfs.smudge", "git-lfs smudge -- %f"),
        ("filter.lfs.process", "git-lfs filter-process"),
        ("filter.lfs.required", "true"),
    ] {
        repository.git(&["config", "--global", key, value]);
    }

    for folder in [
        repository.root.clone(),
        repository.root.join("sub"),
        repository.root.join("packages/app"),
        linked,
    ] {
        let configuration =
            folder_configuration_blocking(&folder).expect("configuration should digest");
        assert!(configuration.git_is_empty, "{}", folder.display());
        assert!(configuration.provider_is_empty, "{}", folder.display());
        let arguments = [OsStr::new("add"), OsStr::new("--all")];
        let environment = repository.environment();
        let output = run_blocking(GitRun {
            root: &folder,
            arguments: &arguments,
            policy: USER_UNTRUSTED.changing_work_tree(),
            deadline: TEST_DEADLINE,
            input: None,
            stdout: GitStdout::Memory(TEST_OUTPUT_BYTES),
            environment: &environment,
            cancel: None,
        })
        .expect("staging should run");
        assert!(output.status.success(), "{}", folder.display());
    }
}

#[test]
fn a_work_tree_kept_elsewhere_is_part_of_the_digest() {
    let repository = TestRepository::new();
    let initial = repository.configuration();
    let first = repository.base().join("first");
    let second = repository.base().join("second");
    for directory in [&first, &second] {
        fs::create_dir_all(directory).expect("work tree should be created");
    }
    let configured = |path: &Path| {
        repository.git(&["config", "core.worktree", &path.to_string_lossy()]);
        repository.configuration()
    };

    let at_first = configured(&first);
    let at_second = configured(&second);
    assert!(!at_first.git_is_empty && !at_second.git_is_empty);
    assert_ne!(at_first.git, initial.git);
    assert_ne!(at_first.git, at_second.git);
    assert!(!configured(&repository.base().join("missing")).git_is_empty);

    let in_place = configured(&repository.root);
    assert!(in_place.git_is_empty);
}

#[test]
fn a_submodule_work_tree_kept_elsewhere_needs_a_decision() {
    let repository = TestRepository::new();
    let inner = second_repository(&repository, "inner");
    repository.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--quiet",
        &inner.to_string_lossy(),
        "sub",
    ]);
    let before = repository.configuration();
    assert!(before.git_is_empty);
    let elsewhere = repository.base().join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("work tree should be created");
    let elsewhere = fs::canonicalize(elsewhere).expect("work tree should resolve");
    repository.git(&[
        "config",
        "--file",
        ".git/modules/sub/config",
        "core.worktree",
        &elsewhere.to_string_lossy(),
    ]);

    let after = repository.configuration();
    assert!(!after.git_is_empty);
    assert_ne!(before.git, after.git);
    let changing = |trust| {
        repository.run(
            GitPolicy::user(trust).changing_work_tree(),
            &["add", "--all", "--", "."],
            None,
            TEST_DEADLINE,
        )
    };
    for trust in [
        GitFolderTrust::Untrusted,
        GitFolderTrust::Trusted(before.git),
    ] {
        assert!(matches!(
            changing(trust),
            Err(GitRunError::WorkTreeOutside(path)) if path == elsewhere
        ));
    }
    changing(GitFolderTrust::Trusted(after.git)).expect("a trusted folder should run");
}
