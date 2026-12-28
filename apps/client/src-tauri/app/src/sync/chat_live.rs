//! Dials the desktop that executes a Chat work assignment for its live execution, or with an
//! answer to an approval that work holds open, over the pinned connections sync already uses:
//! the coordinator LAN connection, or a member listener pinned to the certificate the
//! selected log enrolled. Never a server or a relay.

use super::host::{AppHost, SyncHost};
use crate::chat::live_execution::{
    ChatApprovalRequest, ChatLiveRequest, LiveWorkAnswer, RemoteLiveWork, SharedRemoteLiveWork,
};
use ganbaru_sync_network::protocol::{ControlMessage, PROTOCOL_VERSION};
use ganbaru_sync_replica::service::peers::{ChatLiveTarget, chat_live_target_of};
use tauri::{AppHandle, Runtime};

/// Chat's way to the devices that execute its work, over the sync host of `app`.
struct DialedLiveWork<R: Runtime>(AppHandle<R>);

/// The live work of other devices that Chat reads and answers in this process.
pub(crate) fn remote_live_work<R: Runtime>(app: &AppHandle<R>) -> SharedRemoteLiveWork {
    std::sync::Arc::new(DialedLiveWork(app.clone()))
}

impl<R: Runtime> RemoteLiveWork for DialedLiveWork<R> {
    fn read<'a>(&'a self, request: ChatLiveRequest<'a>) -> LiveWorkAnswer<'a> {
        Box::pin(send_to_executing_device(
            &self.0,
            request.executing_device_id,
            move |vault_id, device_id| ControlMessage::ChatLiveRead {
                protocol_version: PROTOCOL_VERSION,
                vault_id,
                device_id,
                assignment_id: request.assignment_id.to_string(),
                after_change: request.after_change,
                wait: request.wait,
            },
        ))
    }

    fn resolve<'a>(&'a self, request: ChatApprovalRequest<'a>) -> LiveWorkAnswer<'a> {
        Box::pin(send_to_executing_device(
            &self.0,
            request.executing_device_id,
            move |vault_id, device_id| ControlMessage::ChatApprovalResolve {
                protocol_version: PROTOCOL_VERSION,
                vault_id,
                device_id,
                assignment_id: request.assignment_id.to_string(),
                request_id: request.request_id.to_string(),
                decision: request.decision,
                provider_option_id: request.provider_option_id.to_string(),
                command_id: request.command_id.to_string(),
            },
        ))
    }
}

/// Sends the message `build` makes from the active vault and this device to the pinned desktop
/// `executing_device_id` names, and returns its answer.
async fn send_to_executing_device<R: Runtime>(
    app: &AppHandle<R>,
    executing_device_id: &str,
    build: impl FnOnce(String, String) -> ControlMessage,
) -> Result<Option<ControlMessage>, String> {
    let host = AppHost::of(app);
    let Some((vault_id, target)) = chat_live_target_of(&host, executing_device_id).await? else {
        return Ok(None);
    };
    let manager = host.pairing();
    let message = build(vault_id, manager.device_id()?);
    message.validate()?;
    let response = match target {
        ChatLiveTarget::Coordinator => {
            crate::sync::lan::transport::sync_request(&manager, message).await?
        }
        ChatLiveTarget::Member {
            endpoints,
            fingerprint,
        } => {
            crate::sync::lan::transport::member_sync_request(
                &manager,
                &endpoints,
                &fingerprint,
                message,
            )
            .await?
        }
    };
    Ok(Some(response))
}
