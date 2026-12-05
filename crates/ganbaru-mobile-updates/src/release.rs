//! Release asset names, download URLs, and the redirect policy for APK updates.
//!
//! Downloads start at the release's `github.com` asset URL and may follow redirects only to
//! GitHub's release asset hosts, over HTTPS on the default port, without credentials in the URL.

use url::Url;

use crate::version::ReleaseVersion;

/// The repository releases come from when the build does not name one.
pub const DEFAULT_RELEASE_REPOSITORY: &str = "opengrimoire/ganbaru";

/// The prefix of every application release tag.
pub const RELEASE_TAG_PREFIX: &str = "app-v";

/// The signed checksum manifest published with every release.
pub const CHECKSUM_MANIFEST: &str = "SHA256SUMS";

/// The detached ASCII-armored signature of [`CHECKSUM_MANIFEST`].
pub const CHECKSUM_SIGNATURE: &str = "SHA256SUMS.asc";

/// The most redirects one download follows.
pub const MAX_REDIRECTS: usize = 5;

/// The host every download starts at.
const RELEASE_HOST: &str = "github.com";

/// Hosts GitHub serves release asset bytes from after a redirect.
const ASSET_HOSTS: &[&str] = &[
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// Why a release or download URL is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseUrlError {
    /// The repository is not in `owner/name` form with safe characters.
    InvalidRepository,
    /// A redirect named a URL that does not parse.
    MalformedUrl,
    /// The URL is not HTTPS on the default port, carries credentials, or names a host that is
    /// not allowed at this step.
    DisallowedUrl,
    /// The download redirected more than [`MAX_REDIRECTS`] times.
    TooManyRedirects,
}

impl std::fmt::Display for ReleaseUrlError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidRepository => "the release repository is not a GitHub owner/name pair",
            Self::MalformedUrl => "a download redirect is not a valid URL",
            Self::DisallowedUrl => "a download URL is outside GitHub's release asset hosts",
            Self::TooManyRedirects => "a download redirected too many times",
        })
    }
}

impl std::error::Error for ReleaseUrlError {}

/// The repository this build updates from, set at build time through
/// `GANBARU_RELEASE_REPOSITORY` like the frontend's release links.
pub fn build_release_repository() -> &'static str {
    match option_env!("GANBARU_RELEASE_REPOSITORY").map(str::trim) {
        Some(repository) if !repository.is_empty() => repository,
        _ => DEFAULT_RELEASE_REPOSITORY,
    }
}

/// The URLs of the three files one APK update downloads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAssets {
    /// The universal APK's file name, as listed in the checksum manifest.
    pub apk_name: String,
    /// The universal APK.
    pub apk_url: Url,
    /// The checksum manifest.
    pub checksums_url: Url,
    /// The detached signature of the checksum manifest.
    pub signature_url: Url,
}

/// The universal APK's asset name for a release version.
pub fn apk_asset_name(version: &ReleaseVersion) -> String {
    format!("Ganbaru_{}_android_universal.apk", version.as_str())
}

/// Build the asset URLs of one release.
///
/// The version parser already limits versions to characters that are safe in a URL path, so
/// no percent-encoding is needed.
pub fn release_assets(
    repository: &str,
    version: &ReleaseVersion,
) -> Result<ReleaseAssets, ReleaseUrlError> {
    if !valid_repository(repository) {
        return Err(ReleaseUrlError::InvalidRepository);
    }
    let base = format!(
        "https://{RELEASE_HOST}/{repository}/releases/download/{RELEASE_TAG_PREFIX}{}/",
        version.as_str()
    );
    let asset = |name: &str| {
        Url::parse(&format!("{base}{name}")).map_err(|_| ReleaseUrlError::InvalidRepository)
    };
    let apk_name = apk_asset_name(version);
    Ok(ReleaseAssets {
        apk_url: asset(&apk_name)?,
        checksums_url: asset(CHECKSUM_MANIFEST)?,
        signature_url: asset(CHECKSUM_SIGNATURE)?,
        apk_name,
    })
}

/// Resolve one redirect and check that its target is a GitHub release asset host.
///
/// `redirects_followed` counts the redirects this download already followed.
pub fn follow_redirect(
    current: &Url,
    location: &str,
    redirects_followed: usize,
) -> Result<Url, ReleaseUrlError> {
    if redirects_followed >= MAX_REDIRECTS {
        return Err(ReleaseUrlError::TooManyRedirects);
    }
    let next = current
        .join(location.trim())
        .map_err(|_| ReleaseUrlError::MalformedUrl)?;
    if !secure_url(&next) {
        return Err(ReleaseUrlError::DisallowedUrl);
    }
    match next.host_str() {
        Some(host) if ASSET_HOSTS.contains(&host) => Ok(next),
        _ => Err(ReleaseUrlError::DisallowedUrl),
    }
}

/// Whether a URL may start a download: the release host with a release asset path.
pub fn is_release_download_url(url: &Url) -> bool {
    secure_url(url)
        && url.host_str() == Some(RELEASE_HOST)
        && url.query().is_none()
        && url.path().contains("/releases/download/")
}

fn secure_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
}

fn valid_repository(repository: &str) -> bool {
    let Some((owner, name)) = repository.split_once('/') else {
        return false;
    };
    [owner, name].iter().all(|part| {
        !part.is_empty()
            && *part != "."
            && *part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> ReleaseVersion {
        ReleaseVersion::parse(text).expect("valid version")
    }

    #[test]
    fn builds_the_versioned_release_asset_urls() {
        let assets = release_assets("opengrimoire/ganbaru", &version("0.1.13")).unwrap();
        assert_eq!(assets.apk_name, "Ganbaru_0.1.13_android_universal.apk");
        assert_eq!(
            assets.apk_url.as_str(),
            "https://github.com/opengrimoire/ganbaru/releases/download/app-v0.1.13/Ganbaru_0.1.13_android_universal.apk"
        );
        assert_eq!(
            assets.checksums_url.as_str(),
            "https://github.com/opengrimoire/ganbaru/releases/download/app-v0.1.13/SHA256SUMS"
        );
        assert_eq!(
            assets.signature_url.as_str(),
            "https://github.com/opengrimoire/ganbaru/releases/download/app-v0.1.13/SHA256SUMS.asc"
        );
        for url in [
            &assets.apk_url,
            &assets.checksums_url,
            &assets.signature_url,
        ] {
            assert!(is_release_download_url(url));
        }
    }

    #[test]
    fn rejects_repositories_that_could_change_the_url_shape() {
        for repository in [
            "",
            "ganbaru",
            "owner/",
            "/name",
            "owner/name/extra",
            "../name",
            "owner/..",
            "owner/na me",
            "owner/name?x=1",
            "owner/name#x",
            "owner@evil.example/name",
        ] {
            assert_eq!(
                release_assets(repository, &version("1.0.0")),
                Err(ReleaseUrlError::InvalidRepository),
                "{repository:?}"
            );
        }
    }

    #[test]
    fn the_build_repository_is_valid() {
        assert!(valid_repository(build_release_repository()));
    }

    #[test]
    fn follows_redirects_to_github_asset_hosts_only() {
        let start = release_assets("opengrimoire/ganbaru", &version("1.0.0"))
            .unwrap()
            .apk_url;
        for location in [
            "https://objects.githubusercontent.com/github-production-release-asset/1?X-Amz-Signature=abc",
            "https://release-assets.githubusercontent.com/github-production-release-asset/1?sp=r&sig=x",
        ] {
            assert_eq!(
                follow_redirect(&start, location, 0).unwrap().as_str(),
                location
            );
        }
        for location in [
            "http://objects.githubusercontent.com/asset",
            "https://objects.githubusercontent.com:8443/asset",
            "https://user:pass@objects.githubusercontent.com/asset",
            "https://objects.githubusercontent.com.evil.example/asset",
            "https://evil.example/asset",
            "https://github.com/opengrimoire/ganbaru/releases/download/app-v1.0.0/other.apk",
            "/opengrimoire/ganbaru/releases/download/app-v1.0.0/other.apk",
            "https://objects.githubusercontent.com/asset#fragment",
            "file:///data/local/tmp/evil.apk",
            "content://evil/asset",
        ] {
            assert_eq!(
                follow_redirect(&start, location, 0),
                Err(ReleaseUrlError::DisallowedUrl),
                "{location}"
            );
        }
        assert_eq!(
            follow_redirect(&start, "https://[::1", 0),
            Err(ReleaseUrlError::MalformedUrl)
        );
    }

    #[test]
    fn stops_after_the_redirect_limit() {
        let start = release_assets("opengrimoire/ganbaru", &version("1.0.0"))
            .unwrap()
            .apk_url;
        let location = "https://objects.githubusercontent.com/asset";
        assert!(follow_redirect(&start, location, MAX_REDIRECTS - 1).is_ok());
        assert_eq!(
            follow_redirect(&start, location, MAX_REDIRECTS),
            Err(ReleaseUrlError::TooManyRedirects)
        );
    }

    #[test]
    fn only_release_asset_paths_start_a_download() {
        for url in [
            "http://github.com/o/n/releases/download/app-v1.0.0/a.apk",
            "https://github.com/o/n/archive/main.zip",
            "https://github.com:444/o/n/releases/download/app-v1.0.0/a.apk",
            "https://objects.githubusercontent.com/o/n/releases/download/a.apk",
            "https://github.com/o/n/releases/download/app-v1.0.0/a.apk?x=1",
        ] {
            assert!(!is_release_download_url(&Url::parse(url).unwrap()), "{url}");
        }
    }
}
