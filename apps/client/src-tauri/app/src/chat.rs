//! Chat command adapters over `ganbaru-chat-services`, and the browser preview, whose tabs are
//! webviews of the app window.

pub mod commands;
pub(crate) mod handles;
#[cfg(desktop)]
pub mod preview;

pub(crate) use ganbaru_chat_services::*;
