//! Code that belongs to one vendor's ACP agent, and the profile that describes it.

pub(super) mod generic;
pub(super) mod github;
pub(super) mod google;
pub(super) mod grok;
pub(super) mod kiro;
mod vendor_cli;

use super::profile::AcpProfile;

/// Every family the shared ACP runtime serves.
pub(crate) static ACP_PROFILES: [&AcpProfile; 5] = [
    &google::GOOGLE_PROFILE,
    &grok::GROK_PROFILE,
    &github::GITHUB_PROFILE,
    &kiro::KIRO_PROFILE,
    &generic::GENERIC_PROFILE,
];

/// The profile of `family_id`; `None` for a family another runtime serves.
pub(crate) fn acp_profile(family_id: &str) -> Option<&'static AcpProfile> {
    ACP_PROFILES
        .into_iter()
        .find(|profile| profile.family.id == family_id)
}
