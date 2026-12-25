//! Contract between the app, the browser messaging host, and the browser extension that plays
//! YouTube music in a tab, and the state of that tab as the app sees it.
//!
//! The app listens on a loopback port and names it in a private [`endpoint`] file. The messaging
//! host relays the bounded [`protocol`] messages between that port and the extension. The
//! [`player`] decides which commands the tab gets and what its reports mean, without any input or
//! output of its own.

pub mod endpoint;
pub mod player;
pub mod protocol;
