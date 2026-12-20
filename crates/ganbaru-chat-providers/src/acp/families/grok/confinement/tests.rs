use super::*;
use std::sync::OnceLock;

fn helper() -> &'static SandboxHelper {
    static HELPER: OnceLock<SandboxHelper> = OnceLock::new();
    HELPER.get_or_init(|| SandboxHelper::at("/usr/lib/ganbaru/ganbaru-sandbox"))
}

#[test]
fn folder_launches_fail_closed_without_an_enforcing_helper() {
    assert_eq!(grok_confinement(None, None).unwrap(), None);
    assert_eq!(grok_confinement(None, Some(helper())).unwrap(), None);
    assert_eq!(
        grok_confinement(Some(AcpFolderAccess::Conversation), None).unwrap(),
        None
    );
    for access in [
        AcpFolderAccess::Read,
        AcpFolderAccess::Edit,
        AcpFolderAccess::Commands,
    ] {
        let error = grok_confinement(Some(access), None).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission, "{access:?}");
        assert_eq!(
            grok_confinement(Some(access), Some(helper())).unwrap(),
            Some(helper())
        );
    }
    assert_eq!(
        grok_confinement(Some(AcpFolderAccess::Conversation), Some(helper())).unwrap(),
        Some(helper())
    );
}

#[test]
fn grok_claims_folder_boundaries_only_when_confined() {
    let unconfined = grok_authority_support(false);
    assert_eq!(
        unconfined,
        ProviderAuthoritySupport {
            isolated_conversation: true,
            internal_host_tools: true,
            ..ProviderAuthoritySupport::default()
        }
    );
    let confined = grok_authority_support(true);
    assert!(confined.deny_shell && confined.read_only_root && confined.writable_root);
    assert!(confined.confined_commands && confined.network_boundary);
    assert!(confined.classified_publish);
    assert!(!confined.person_approved_commands);
}

#[test]
fn the_grok_process_reads_its_home_and_folder_and_writes_only_its_own_state() {
    let paths = GrokPolicyPaths {
        home: Path::new("/home/person/.grok"),
        executable: Path::new("/home/person/.grok/downloads/grok"),
        workspace: Path::new("/home/person/Documents/Ganbaru/projects/site"),
        private_home: false,
    };
    let temporary = Path::new("/tmp/ganbaru-confined-a");
    let policy = grok_process_policy(&paths, temporary, Some(41234), |_| true).unwrap();
    assert!(policy.read.contains(&PathBuf::from("/home/person/.grok")));
    assert!(policy.read.contains(&PathBuf::from(paths.workspace)));
    for path in policy
        .read
        .iter()
        .chain(&policy.write)
        .chain(&policy.execute)
    {
        assert_ne!(path, Path::new("/home/person"));
        assert_ne!(path, Path::new("/home"));
        assert_ne!(path, Path::new("/"));
        assert!(!path.starts_with("/home/person/.ssh"));
        assert!(!path.starts_with("/home/person/Documents/Ganbaru/ganbaru.sqlite"));
    }
    assert_eq!(
        policy.write,
        vec![
            PathBuf::from("/home/person/.grok/sessions"),
            PathBuf::from("/home/person/.grok/logs"),
            PathBuf::from("/home/person/.grok/managed_config.lock"),
            PathBuf::from(temporary),
            PathBuf::from("/dev/null"),
        ]
    );
    assert!(
        !policy
            .write
            .iter()
            .any(|path| path.starts_with(paths.workspace))
    );
    assert_eq!(policy.execute, vec![PathBuf::from(paths.executable)]);
    assert_eq!(policy.network, NetworkAccess::TcpConnect(vec![443, 41234]));
}

#[test]
fn a_private_grok_home_is_written_whole_and_the_user_grok_home_stays_out_of_reach() {
    let paths = GrokPolicyPaths {
        home: Path::new("/home/person/.config/ganbaru/chat-provider-homes/v/i"),
        executable: Path::new("/home/person/.grok/downloads/grok-linux-x86_64"),
        workspace: Path::new("/home/person/Documents/Ganbaru/projects/site"),
        private_home: true,
    };
    let temporary = Path::new("/tmp/ganbaru-confined-b");
    let policy = grok_process_policy(&paths, temporary, None, |_| true).unwrap();
    assert!(policy.read.contains(&PathBuf::from(paths.home)));
    assert!(policy.read.contains(&PathBuf::from(paths.executable)));
    assert_eq!(
        policy.write,
        vec![
            PathBuf::from(paths.home),
            PathBuf::from(temporary),
            PathBuf::from("/dev/null"),
        ]
    );
    for path in policy.read.iter().chain(&policy.write) {
        assert!(
            path == paths.executable || !path.starts_with("/home/person/.grok"),
            "{path:?}"
        );
    }
    assert_eq!(policy.execute, vec![PathBuf::from(paths.executable)]);

    let around = GrokPolicyPaths {
        home: Path::new("/home/person/Documents"),
        ..paths
    };
    assert!(grok_process_policy(&around, temporary, None, |_| true).is_err());
}

#[test]
fn the_grok_process_policy_skips_missing_paths_and_refuses_folder_overlap() {
    let paths = GrokPolicyPaths {
        home: Path::new("/srv/grok"),
        executable: Path::new("/srv/grok/grok"),
        workspace: Path::new("/srv/work"),
        private_home: false,
    };
    let policy = grok_process_policy(&paths, Path::new("/tmp/t"), Some(443), |path| {
        !path.starts_with("/lib64") && path != Path::new("/srv/grok/managed_config.lock")
    })
    .unwrap();
    assert!(!policy.read.contains(&PathBuf::from("/lib64")));
    assert!(
        !policy
            .write
            .contains(&PathBuf::from("/srv/grok/managed_config.lock"))
    );
    assert_eq!(policy.network, NetworkAccess::TcpConnect(vec![443]));

    let inside = GrokPolicyPaths {
        home: Path::new("/srv/work/.grok"),
        ..paths
    };
    assert!(grok_process_policy(&inside, Path::new("/tmp/t"), None, |_| true).is_err());
    let around = GrokPolicyPaths {
        workspace: Path::new("/tmp/t/work"),
        ..paths
    };
    assert!(grok_process_policy(&around, Path::new("/tmp/t"), None, |_| true).is_err());
    let enclosing = GrokPolicyPaths {
        home: Path::new("/srv"),
        ..paths
    };
    assert!(grok_process_policy(&enclosing, Path::new("/tmp/t"), None, |_| true).is_err());
}

#[test]
fn a_grok_home_that_holds_the_home_directory_is_refused() {
    let user_home = crate::probe_directory::ProbeDirectory::create().unwrap();
    let environment = |grok: Option<&Path>| {
        let mut environment = std::collections::BTreeMap::new();
        environment.insert("HOME".to_string(), user_home.display().to_string());
        if let Some(grok) = grok {
            environment.insert("GROK_HOME".to_string(), grok.display().to_string());
        }
        environment
    };
    let canonical = std::fs::canonicalize(&*user_home).unwrap();
    assert_eq!(
        grok_home(&environment(None)).unwrap(),
        canonical.join(".grok")
    );
    let dedicated = user_home.join("tools/grok");
    assert_eq!(
        grok_home(&environment(Some(&dedicated))).unwrap(),
        canonical.join("tools/grok")
    );
    for enclosing in [user_home.to_path_buf(), user_home.join("..")] {
        assert!(grok_home(&environment(Some(&enclosing))).is_err());
    }
}
