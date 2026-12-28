//! Live execution reads between enrolled devices. A desktop answers them for the work assignments
//! it executes, and a phone reads them for the work it follows while the reply thread is open.
//! A phone also answers the approvals that work holds open, which the executing desktop resolves.

#[cfg(any(test, mobile))]
pub mod answer;
#[cfg(desktop)]
mod approvals;
#[cfg(any(test, mobile))]
pub mod follow;
#[cfg(any(test, mobile))]
#[cfg_attr(not(mobile), allow(dead_code))]
mod remote;
#[cfg(desktop)]
mod serve;

#[cfg(any(test, mobile))]
#[cfg_attr(not(mobile), allow(unused_imports))]
pub(crate) use remote::{
    ChatApprovalRequest, ChatLiveRequest, LiveWorkAnswer, RemoteLiveWork, SharedRemoteLiveWork,
};
#[cfg(desktop)]
pub(crate) use serve::{ChatLiveChanges, chat_live_routes, wake};
