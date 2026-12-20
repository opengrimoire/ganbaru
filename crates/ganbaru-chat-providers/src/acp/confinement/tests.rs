use super::super::families::generic::GENERIC_PROFILE;
use super::super::families::grok::GROK_PROFILE;
use super::super::profile::AcpProfile;
use super::*;
use std::sync::OnceLock;

fn internal_mcp(scope: Option<ProviderOrganizationalScope>) -> ProviderInternalMcpConfig {
    ProviderInternalMcpConfig {
        name: "ganbaru".to_string(),
        url: "http://127.0.0.1:41234/mcp".to_string(),
        bearer_token: "token".to_string(),
        organizational_authority: true,
        pre_approved_tools: Vec::new(),
        organizational_scope: scope,
    }
}

fn folder(capability: ProviderFolderCapability) -> ProviderOrganizationalScope {
    ProviderOrganizationalScope::Folder { capability }
}

fn helper() -> &'static SandboxHelper {
    static HELPER: OnceLock<SandboxHelper> = OnceLock::new();
    HELPER.get_or_init(|| SandboxHelper::at("/usr/lib/ganbaru/ganbaru-sandbox"))
}

#[test]
fn organizational_scopes_map_to_folder_access() {
    for (scope, access) in [
        (
            ProviderOrganizationalScope::Conversation,
            AcpFolderAccess::Conversation,
        ),
        (
            folder(ProviderFolderCapability::Read),
            AcpFolderAccess::Read,
        ),
        (
            folder(ProviderFolderCapability::Edit),
            AcpFolderAccess::Edit,
        ),
        (
            folder(ProviderFolderCapability::Execute),
            AcpFolderAccess::Commands,
        ),
        (
            folder(ProviderFolderCapability::Publish),
            AcpFolderAccess::Commands,
        ),
        (
            ProviderOrganizationalScope::Scratch,
            AcpFolderAccess::Commands,
        ),
    ] {
        assert_eq!(AcpFolderAccess::for_scope(scope), access);
        assert_eq!(
            AcpFolderAccess::for_launch(Some(&internal_mcp(Some(scope)))).unwrap(),
            Some(access)
        );
    }
    assert!(!AcpFolderAccess::Read.writes_files());
    assert!(AcpFolderAccess::Edit.writes_files());
    assert!(!AcpFolderAccess::Edit.runs_commands());
    assert!(AcpFolderAccess::Commands.runs_commands());
}

#[test]
fn direct_threads_hold_no_folder_access_and_unscoped_authority_is_refused() {
    assert_eq!(AcpFolderAccess::for_launch(None).unwrap(), None);
    let mut personal = internal_mcp(None);
    personal.organizational_authority = false;
    assert_eq!(AcpFolderAccess::for_launch(Some(&personal)).unwrap(), None);
    let error = AcpFolderAccess::for_launch(Some(&internal_mcp(None))).unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Permission);
}

fn session(
    profile: &AcpProfile,
    scope: Option<ProviderOrganizationalScope>,
    workspace: &Path,
    helper: Option<&'static SandboxHelper>,
) -> ChatResult<Option<AcpCallbackConfinement>> {
    AcpCallbackConfinement::with_helper(profile, Some(&internal_mcp(scope)), workspace, helper)
}

fn refusal_code(error: ChatError) -> String {
    assert_eq!(error.code, ChatErrorCode::Permission, "{}", error.message);
    error
        .message
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn unconfined_sessions_keep_the_plain_workspace_boundary() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    let commands = Some(folder(ProviderFolderCapability::Execute));
    assert!(
        session(&GENERIC_PROFILE, commands, &workspace, Some(helper()))
            .unwrap()
            .is_none()
    );
    assert!(
        AcpCallbackConfinement::with_helper(&GROK_PROFILE, None, &workspace, Some(helper()))
            .unwrap()
            .is_none()
    );
    assert!(
        session(
            &GROK_PROFILE,
            Some(ProviderOrganizationalScope::Conversation),
            &workspace,
            None
        )
        .unwrap()
        .is_none()
    );
    let Err(error) = session(&GROK_PROFILE, commands, &workspace, None) else {
        panic!("a folder session started without the sandbox");
    };
    assert_eq!(error.code, ChatErrorCode::Permission);
}

#[test]
fn read_and_edit_sessions_never_offer_or_run_commands() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    let conversation = session(
        &GROK_PROFILE,
        Some(ProviderOrganizationalScope::Conversation),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    let read = session(
        &GROK_PROFILE,
        Some(folder(ProviderFolderCapability::Read)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    let edit = session(
        &GROK_PROFILE,
        Some(folder(ProviderFolderCapability::Edit)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    for confinement in [&conversation, &read, &edit] {
        assert!(!confinement.offers_terminal());
        assert!(confinement.git_metadata_tripped().is_none());
        assert_eq!(
            refusal_code(confinement.terminal_sandbox().err().unwrap()),
            "acp_command_outside_scope"
        );
    }
    for confinement in [&conversation, &read] {
        assert_eq!(
            refusal_code(confinement.verify_write().unwrap_err()),
            "acp_write_outside_scope"
        );
    }
    edit.verify_write().unwrap();
}

#[tokio::test]
async fn a_changed_git_folder_ends_the_session_and_refuses_later_commands() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    std::fs::create_dir_all(workspace.join(".git/hooks")).unwrap();
    std::fs::write(workspace.join(".git/config"), "[core]\n").unwrap();
    let confinement = session(
        &GROK_PROFILE,
        Some(folder(ProviderFolderCapability::Execute)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    assert!(confinement.offers_terminal());
    confinement.verify_write().unwrap();
    confinement.terminal_sandbox().unwrap();
    let tripped = confinement.git_metadata_tripped().unwrap();

    std::fs::write(workspace.join(".git/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    assert_eq!(
        refusal_code(confinement.verify_git_metadata().unwrap_err()),
        "acp_git_metadata_changed"
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), tripped.notified())
        .await
        .expect("the trip signals the session router");

    // Restoring the files does not clear the trip.
    std::fs::remove_file(workspace.join(".git/hooks/pre-commit")).unwrap();
    assert_eq!(
        refusal_code(confinement.terminal_sandbox().err().unwrap()),
        "acp_git_metadata_changed"
    );
    assert_eq!(
        refusal_code(confinement.verify_write().unwrap_err()),
        "acp_git_metadata_changed"
    );
}
