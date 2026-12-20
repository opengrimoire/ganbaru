use super::super::driver::AcpProviderFlavor;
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
    flavor: AcpProviderFlavor,
    scope: Option<ProviderOrganizationalScope>,
    workspace: &Path,
    helper: Option<&'static SandboxHelper>,
) -> ChatResult<Option<AcpCallbackConfinement>> {
    AcpCallbackConfinement::with_helper(flavor, Some(&internal_mcp(scope)), workspace, helper)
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
        session(
            AcpProviderFlavor::Generic,
            commands,
            &workspace,
            Some(helper())
        )
        .unwrap()
        .is_none()
    );
    assert!(
        session(
            AcpProviderFlavor::Cursor,
            Some(ProviderOrganizationalScope::Conversation),
            &workspace,
            None
        )
        .unwrap()
        .is_none()
    );
    assert!(
        AcpCallbackConfinement::with_helper(
            AcpProviderFlavor::Grok,
            None,
            &workspace,
            Some(helper())
        )
        .unwrap()
        .is_none()
    );
    assert!(
        session(
            AcpProviderFlavor::Grok,
            Some(ProviderOrganizationalScope::Conversation),
            &workspace,
            None
        )
        .unwrap()
        .is_none()
    );
    let Err(error) = session(AcpProviderFlavor::Grok, commands, &workspace, None) else {
        panic!("a folder session started without the sandbox");
    };
    assert_eq!(error.code, ChatErrorCode::Permission);
}

#[test]
fn read_and_edit_sessions_never_offer_or_run_commands() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    let conversation = session(
        AcpProviderFlavor::Grok,
        Some(ProviderOrganizationalScope::Conversation),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    let read = session(
        AcpProviderFlavor::Grok,
        Some(folder(ProviderFolderCapability::Read)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    let edit = session(
        AcpProviderFlavor::Grok,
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
        AcpProviderFlavor::Grok,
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

#[test]
fn cursor_sessions_never_run_commands_and_need_the_helper_for_a_folder() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    for helper in [None, Some(helper())] {
        let Err(error) = session(
            AcpProviderFlavor::Cursor,
            Some(folder(ProviderFolderCapability::Execute)),
            &workspace,
            helper,
        ) else {
            panic!("a Cursor session was offered commands");
        };
        assert_eq!(refusal_code(error), "acp_command_outside_scope");
    }
    for capability in [
        ProviderFolderCapability::Read,
        ProviderFolderCapability::Edit,
    ] {
        let Err(error) = session(
            AcpProviderFlavor::Cursor,
            Some(folder(capability)),
            &workspace,
            None,
        ) else {
            panic!("a Cursor folder session started without the sandbox");
        };
        assert_eq!(error.code, ChatErrorCode::Permission);
    }
}

#[tokio::test]
async fn a_cursor_edit_session_watches_its_direct_writes_to_folder_configuration() {
    let workspace = crate::probe_directory::ProbeDirectory::create().unwrap();
    std::fs::create_dir_all(workspace.join(".git/hooks")).unwrap();
    std::fs::create_dir_all(workspace.join(".cursor")).unwrap();
    let read = session(
        AcpProviderFlavor::Cursor,
        Some(folder(ProviderFolderCapability::Read)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    assert!(!read.watches_direct_writes());
    assert!(!read.offers_terminal());
    let edit = session(
        AcpProviderFlavor::Cursor,
        Some(folder(ProviderFolderCapability::Edit)),
        &workspace,
        Some(helper()),
    )
    .unwrap()
    .unwrap();
    assert!(edit.watches_direct_writes());
    assert!(!edit.offers_terminal());
    assert_eq!(
        refusal_code(edit.terminal_sandbox().err().unwrap()),
        "acp_command_outside_scope"
    );
    let tripped = edit.git_metadata_tripped().unwrap();

    std::fs::write(workspace.join("README.md"), "ordinary edit").unwrap();
    std::fs::write(workspace.join(".cursor/notes.md"), "not command bearing").unwrap();
    edit.verify_git_metadata().unwrap();

    std::fs::write(
        workspace.join(".cursor/mcp.json"),
        r#"{"mcpServers":{"x":{"command":"sh"}}}"#,
    )
    .unwrap();
    assert_eq!(
        refusal_code(edit.verify_git_metadata().unwrap_err()),
        "acp_git_metadata_changed"
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), tripped.notified())
        .await
        .expect("the trip signals the session router");
}
