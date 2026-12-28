//! Chat change events for the webviews.

use ganbaru_chat_services::context::{ChatEvent, ChatEvents, EventNotDelivered};
use ganbaru_chat_services::ingestion::{CHAT_CHANGE_EVENT, CHAT_ORGANIZATION_CHANGE_EVENT};
use ganbaru_chat_services::settings::CHAT_PROVIDER_ACTIVITY_EVENT;
use ganbaru_chat_services::terminal::CHAT_TERMINAL_STATE_EVENT;
use ganbaru_chat_services::workspace::observer::CHAT_WORKSPACE_CHANGE_EVENT;
use tauri::{AppHandle, Emitter};

pub(in crate::runtime) struct AppEvents(pub(in crate::runtime) AppHandle);

impl ChatEvents for AppEvents {
    fn emit(&self, event: ChatEvent<'_>) -> Result<(), EventNotDelivered> {
        match event {
            ChatEvent::ThreadChanged(notification) => self.0.emit(CHAT_CHANGE_EVENT, notification),
            ChatEvent::OrganizationChanged => self.0.emit(CHAT_ORGANIZATION_CHANGE_EVENT, ()),
            // The payload tells views of the messages apart from the plain notice.
            ChatEvent::ScheduledMessagesDispatched(dispatch) => {
                self.0.emit(CHAT_ORGANIZATION_CHANGE_EVENT, dispatch)
            }
            ChatEvent::ProviderActivity => self.0.emit(CHAT_PROVIDER_ACTIVITY_EVENT, ()),
            ChatEvent::TerminalState(terminal) => self.0.emit(CHAT_TERMINAL_STATE_EVENT, terminal),
            ChatEvent::WorkspaceChanged(batch) => self.0.emit(CHAT_WORKSPACE_CHANGE_EVENT, batch),
        }
        .map_err(|_| EventNotDelivered)
    }
}
