//! Chat providers that speak Agent Client Protocol version 1 on standard input and output.

mod confinement;
mod driver;
mod executable;
mod families;
mod interactions;
mod normalizer;
mod operations;
mod profile;
mod protocol;
mod session;
mod transport;

#[cfg(test)]
pub(crate) mod replay;

#[cfg(test)]
mod tests;

pub use driver::AcpProviderDriver;
pub(crate) use families::acp_profile;
#[cfg(test)]
pub(crate) use profile::AcpProfile;
