//! Pi over its RPC mode, with tool calls checked by an extension that Ganbaru loads.

mod cli;
mod driver;
mod family;
mod normalizer;
mod operations;
mod permissions;
mod protocol;
#[cfg(test)]
pub(crate) mod replay;
mod route;
mod session;
mod support;
#[cfg(test)]
mod tests;
mod transport;

pub use driver::PiProviderDriver;
pub(crate) use family::PI_FAMILY;
