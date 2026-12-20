//! Chat providers that speak Agent Client Protocol version 1 on standard input and output.

mod confinement;
mod driver;
mod executable;
mod families;
mod interactions;
mod normalizer;
mod operations;
mod protocol;
mod session;
mod transport;

#[cfg(test)]
pub(crate) mod replay;

#[cfg(test)]
mod tests;

pub use driver::AcpProviderDriver;
#[cfg(test)]
pub(crate) use driver::AcpProviderFlavor;
pub(crate) use families::grok::GROK_COMPATIBILITY;
