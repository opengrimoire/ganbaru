use crate::acp::acp_profile;
use crate::family::{PROVIDER_FAMILIES, ProviderFamily, provider_family};
use crate::models::{
    ChatError, ChatErrorCode, ChatResult, ProviderAuthSource, ProviderFamilyId,
    ProviderFamilyMetadataRead, ProviderImplementationStatus, ProviderInstanceConfig,
    ProviderMaturity, ProviderVersionAdmission,
};
use crate::{ProviderDriver, ProviderDriverFactory, UnsupportedProviderDriver};
use serde_json::json;

#[derive(Clone, Copy, Debug, Default)]
pub struct ProviderDriverRegistry;

impl ProviderDriverRegistry {
    /// Every family this build runs, in the order the interface lists them.
    pub fn list_metadata(self) -> Vec<ProviderFamilyMetadataRead> {
        PROVIDER_FAMILIES.map(ProviderFamily::metadata).to_vec()
    }

    pub fn metadata(self, family_id: &ProviderFamilyId) -> ProviderFamilyMetadataRead {
        provider_family(family_id.as_str())
            .map_or_else(|| unsupported_metadata(family_id), ProviderFamily::metadata)
    }

    /// How sessions of a configuration resolved for launch authenticate, for the families
    /// whose source the driver can tell; `None` for the others.
    pub fn auth_source(self, configuration: &ProviderInstanceConfig) -> Option<ProviderAuthSource> {
        acp_profile(configuration.family_id.as_str())?.auth_source(configuration)
    }

    /// Whether a configuration resolved for launch runs with a provider home of its own, so the
    /// API key it names is used instead of an account signed in to the usual home.
    pub fn needs_private_home(self, configuration: &ProviderInstanceConfig) -> bool {
        acp_profile(configuration.family_id.as_str()).is_some_and(|profile| {
            profile.private_home_for_api_key
                && profile.auth_source(configuration) == Some(ProviderAuthSource::ApiKey)
        })
    }
}

impl ProviderDriverFactory for ProviderDriverRegistry {
    fn create_driver(
        &self,
        configuration: ProviderInstanceConfig,
    ) -> ChatResult<Box<dyn ProviderDriver>> {
        if let Some(family) = provider_family(configuration.family_id.as_str()) {
            return (family.create_driver)(configuration);
        }
        let metadata = unsupported_metadata(&configuration.family_id);
        Ok(Box::new(UnsupportedProviderDriver::new(
            metadata,
            configuration,
        )))
    }
}

fn unsupported_metadata(family_id: &ProviderFamilyId) -> ProviderFamilyMetadataRead {
    ProviderFamilyMetadataRead {
        family_id: family_id.clone(),
        display_name: family_id.as_str().to_string(),
        configuration_schema_version: 0,
        supported_platforms: Vec::new(),
        minimum_tested_cli_version: None,
        maximum_tested_cli_version: None,
        update_command: None,
        install_guide: None,
        default_executable_candidates: Vec::new(),
        home: None,
        filters_preferences: false,
        automatic_setup: false,
        implementation_status: ProviderImplementationStatus::Unsupported,
        maturity: ProviderMaturity::Experimental,
        protocol_name: "unavailable".to_string(),
        potential_capabilities: Vec::new(),
        unavailable_reason: Some(
            "This provider family is not supported by this build.".to_string(),
        ),
    }
}

/// The CLI versions one provider family supports. The minimum and the ceiling bound what
/// starts; the newest tested version is the newest the replay transcripts and focused tests
/// cover, and anything between it and the ceiling runs with a notice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProviderCompatibilityRange {
    pub minimum: &'static str,
    pub maximum_tested: &'static str,
    /// The first version of a protocol line Ganbaru has no runtime for, when the family has
    /// major lines.
    pub ceiling_exclusive: Option<&'static str>,
}

/// A provider's own version parser and ordering, which `admit_version` compares through.
pub trait VersionOrder: Ord + Sized {
    fn parse_version(value: &str) -> ChatResult<Self>;
}

/// Where `version` falls in `range`, read with the provider's parser `V`. An unreadable version
/// is `Unreadable`; an error means the range itself does not parse.
pub fn admit_version<V: VersionOrder>(
    range: &ProviderCompatibilityRange,
    version: &str,
) -> ChatResult<ProviderVersionAdmission> {
    let minimum = V::parse_version(range.minimum)?;
    let maximum_tested = V::parse_version(range.maximum_tested)?;
    let ceiling = range.ceiling_exclusive.map(V::parse_version).transpose()?;
    let Ok(version) = V::parse_version(version) else {
        return Ok(ProviderVersionAdmission::Unreadable);
    };
    Ok(if version < minimum {
        ProviderVersionAdmission::BelowMinimum
    } else if ceiling.is_some_and(|ceiling| version >= ceiling) {
        ProviderVersionAdmission::AtOrAboveCeiling
    } else if version > maximum_tested {
        ProviderVersionAdmission::UntestedNewer
    } else {
        ProviderVersionAdmission::Supported
    })
}

/// Whether `admission` lets a session start.
pub fn admits_sessions(admission: ProviderVersionAdmission) -> bool {
    !matches!(
        admission,
        ProviderVersionAdmission::BelowMinimum | ProviderVersionAdmission::AtOrAboveCeiling
    )
}

const VERSION_ADMISSION_DETAIL: &str = "versionAdmission";
const VERSION_DETAIL: &str = "version";

/// An `UnsupportedVersion` refusal that carries the admission and the refused version, so a
/// probe that fails on it can still report both.
pub fn version_refusal(
    admission: ProviderVersionAdmission,
    version: &str,
    message: String,
    recoverable: bool,
) -> ChatError {
    let mut error = ChatError::new(ChatErrorCode::UnsupportedVersion, message, recoverable);
    error.details = Some(Box::new(json!({
        VERSION_ADMISSION_DETAIL: admission,
        VERSION_DETAIL: version,
    })));
    error
}

/// The admission and version a `version_refusal` carries.
pub fn refused_version(error: &ChatError) -> Option<(ProviderVersionAdmission, String)> {
    if error.code != ChatErrorCode::UnsupportedVersion {
        return None;
    }
    let details = error.details.as_deref()?;
    let admission = serde_json::from_value(details.get(VERSION_ADMISSION_DETAIL)?.clone()).ok()?;
    let version = details.get(VERSION_DETAIL)?.as_str()?.to_string();
    Some((admission, version))
}

/// A `major.minor.patch` version, read from the first token that starts with a digit. A
/// prerelease or build suffix after `-` or `+` is ignored, so `0.148.0-alpha.2` orders as
/// `0.148.0`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CoreVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl VersionOrder for CoreVersion {
    fn parse_version(value: &str) -> ChatResult<Self> {
        let unreadable = || {
            ChatError::new(
                ChatErrorCode::UnsupportedVersion,
                format!("Provider version {value:?} is not a readable version"),
                false,
            )
        };
        let token = value
            .split_whitespace()
            .find(|token| token.starts_with(|character: char| character.is_ascii_digit()))
            .ok_or_else(unreadable)?;
        let core = token.split(['-', '+']).next().unwrap_or_default();
        let parts = core
            .split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(unreadable)?;
        let [major, minor, patch] = parts[..] else {
            return Err(unreadable());
        };
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

#[cfg(test)]
mod tests;
