//! Commands that publish agents to a shared scope and grant access to them.

use ganbaru_peers::PeersStore;
use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::agent_grants::AgentAccessRequest;
use ganbaru_peers::collaboration::agent_grants::AgentAccessView;
use ganbaru_peers::collaboration::agent_grants::AgentGrantsRequest;
use ganbaru_peers::collaboration::agent_grants::PublishAgentRequest;
use ganbaru_peers::collaboration::agent_grants::PublishedAgentView;
use ganbaru_peers::collaboration::agent_grants::RevokeAgentGrantRequest;
use ganbaru_peers::collaboration::agent_grants::SetAgentGrantRequest;
use tauri::State;

/// Publishes one of this person's agents into a shared space.
#[tauri::command]
pub async fn collaboration_publish_agent(
    peers: State<'_, PeersStore>,
    request: PublishAgentRequest,
) -> Result<PublishedAgentView, CollaborationError> {
    ganbaru_peers::collaboration::agent_grants::collaboration_publish_agent(&peers, request).await
}

/// Grants work from one of this person's published agents.
#[tauri::command]
pub async fn collaboration_set_agent_grant(
    peers: State<'_, SyncServices>,
    request: SetAgentGrantRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::agent_grants::collaboration_set_agent_grant(&peers, request).await
}

/// Revokes a grant of one of this person's published agents.
#[tauri::command]
pub async fn collaboration_revoke_agent_grant(
    peers: State<'_, SyncServices>,
    request: RevokeAgentGrantRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::agent_grants::collaboration_revoke_agent_grant(&peers, request)
        .await
}

/// Lists this person's agents published into a space with their live grants.
#[tauri::command]
pub async fn collaboration_agent_grants(
    peers: State<'_, PeersStore>,
    request: AgentGrantsRequest,
) -> Result<Vec<PublishedAgentView>, CollaborationError> {
    ganbaru_peers::collaboration::agent_grants::collaboration_agent_grants(&peers, request).await
}

/// Reads agent access for a channel or a scope.
#[tauri::command]
pub async fn collaboration_agent_access(
    peers: State<'_, PeersStore>,
    request: AgentAccessRequest,
) -> Result<AgentAccessView, CollaborationError> {
    ganbaru_peers::collaboration::agent_grants::collaboration_agent_access(&peers, request).await
}
