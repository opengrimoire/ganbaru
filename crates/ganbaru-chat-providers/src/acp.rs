//! Chat providers that speak Agent Client Protocol version 1 on standard input and output.

mod conversation;
mod driver;
mod executable;
mod families;
mod interactions;
mod normalizer;
mod operations;
mod profile;
mod prompts;
mod protocol;
mod session;
mod transport;

#[cfg(test)]
pub(crate) mod replay;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) use families::acp_profile;
pub(crate) use families::generic::GENERIC_PROFILE;
pub(crate) use families::github::GITHUB_PROFILE;
pub(crate) use families::google::GOOGLE_PROFILE;
pub(crate) use families::grok::GROK_PROFILE;
pub(crate) use families::kiro::KIRO_PROFILE;
pub(crate) use families::meta::META_PROFILE;
#[cfg(test)]
pub(crate) use profile::AcpProfile;
