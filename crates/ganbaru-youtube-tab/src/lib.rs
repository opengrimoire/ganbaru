//! Contract between the app, the browser messaging host, and the browser extension that plays
//! YouTube and Spotify in a tab for each service, and the state of a tab as the app sees it.
//!
//! The app listens on a loopback port and names it in a private [`endpoint`] file. The messaging
//! host relays the bounded [`protocol`] messages between that port and the extension. The
//! [`player`] decides which commands a tab gets and what its reports mean, without any input or
//! output of its own.

pub mod endpoint;
pub mod player;
pub mod protocol;
