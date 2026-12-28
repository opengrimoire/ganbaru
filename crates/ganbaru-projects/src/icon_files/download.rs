//! Downloads of project icons from a URL the person typed.
//!
//! The host, every redirect, and every resolved address must be public, so a URL cannot reach
//! the local network.

use std::{
    collections::HashSet,
    error::Error,
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs},
    pin::Pin,
    time::{Duration, Instant},
};

use ganbaru_image_metadata::ManagedImageKind;
use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_TYPE, LOCATION},
    redirect::Policy,
};

use super::{
    PROJECT_ICON_MAX_BYTES, ensure_project_icon_size, project_icon_size_limit_error,
    project_icon_unsupported_type_error, validate_project_icon_image,
};

const PROJECT_ICON_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(8);
const PROJECT_ICON_MAX_REDIRECTS: usize = 4;

fn is_public_project_icon_ipv4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    if first == 0 || first == 10 || first == 127 || first >= 224 {
        return false;
    }
    if first == 100 && (64..=127).contains(&second) {
        return false;
    }
    if first == 169 && second == 254 {
        return false;
    }
    if first == 172 && (16..=31).contains(&second) {
        return false;
    }
    if first == 192
        && (second == 168
            || (second == 0 && matches!(third, 0 | 2))
            || (second == 88 && third == 99))
    {
        return false;
    }
    if first == 198 && (matches!(second, 18 | 19) || (second == 51 && third == 100)) {
        return false;
    }
    if first == 203 && second == 0 && third == 113 {
        return false;
    }
    true
}

fn is_public_project_icon_ipv6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_project_icon_ipv4(mapped);
    }
    let segments = address.segments();
    if segments[0] & 0xe000 != 0x2000 {
        return false;
    }
    if segments[0] == 0x2001
        && (segments[1] == 0
            || (segments[1] == 2 && segments[2] == 0)
            || segments[1] & 0xfff0 == 0x0010
            || segments[1] & 0xfff0 == 0x0020
            || segments[1] == 0x0db8)
    {
        return false;
    }
    if segments[0] == 0x2002 || segments[0] & 0xfff0 == 0x3ff0 {
        return false;
    }
    true
}

fn is_public_project_icon_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_project_icon_ipv4(address),
        IpAddr::V6(address) => is_public_project_icon_ipv6(address),
    }
}

/// Parses a project icon URL for one request hop. An `http` URL, typed or redirected to, is
/// upgraded to `https`, so a plain-text request is never sent and a server that only speaks
/// HTTP fails at the TLS handshake.
fn validate_project_icon_network_url(url: &str) -> Result<Url, String> {
    let mut parsed = Url::parse(url).map_err(|_| "project icon URL is invalid".to_string())?;
    if parsed.scheme() == "http" {
        parsed
            .set_scheme("https")
            .map_err(|()| "project icon URL is invalid".to_string())?;
    }
    if parsed.scheme() != "https" {
        return Err("project icon URL must use https".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("project icon URL cannot contain credentials".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "project icon URL must include a host".to_string())?;
    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
        return Err("project icon URL must use a public host".to_string());
    }
    let ip_host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if ip_host
        .parse::<IpAddr>()
        .is_ok_and(|address| !is_public_project_icon_ip(address))
    {
        return Err("project icon URL must use a public host".to_string());
    }
    Ok(parsed)
}

fn validate_project_icon_resolved_addresses(
    addresses: Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, ProjectIconDnsError> {
    if addresses.is_empty() {
        return Err(ProjectIconDnsError(
            "project icon host resolved to no addresses",
        ));
    }
    if addresses
        .iter()
        .any(|address| !is_public_project_icon_ip(address.ip()))
    {
        return Err(ProjectIconDnsError(
            "project icon host resolved to a non-public address",
        ));
    }
    Ok(addresses)
}

#[derive(Clone, Copy, Debug)]
struct PublicProjectIconDnsResolver;

#[derive(Clone, Copy, Debug)]
struct ProjectIconDnsError(&'static str);

impl fmt::Display for ProjectIconDnsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl Error for ProjectIconDnsError {}

impl Resolve for PublicProjectIconDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let lookup = tokio::task::spawn_blocking(move || {
            let addresses = (host.as_str(), 0)
                .to_socket_addrs()
                .map_err(|_| ProjectIconDnsError("project icon host could not be resolved"))?
                .collect::<Vec<_>>();
            validate_project_icon_resolved_addresses(addresses)
        });
        Box::pin(async move {
            match lookup.await {
                Ok(Ok(addresses)) => Ok(Box::new(addresses.into_iter()) as Addrs),
                Ok(Err(error)) => Err(Box::new(error) as Box<dyn Error + Send + Sync>),
                Err(_) => Err(
                    Box::new(ProjectIconDnsError("project icon host resolution failed"))
                        as Box<dyn Error + Send + Sync>,
                ),
            }
        })
    }
}

enum ProjectIconHttpHop {
    Redirect(String),
    Image {
        bytes: Vec<u8>,
        content_type: Option<String>,
    },
}

type ProjectIconHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProjectIconHttpHop, String>> + Send + 'a>>;

trait ProjectIconHttpTransport: Sync {
    fn fetch<'a>(&'a self, url: Url, timeout: Duration) -> ProjectIconHttpFuture<'a>;
}

#[derive(Clone, Copy, Debug)]
struct ReqwestProjectIconHttpTransport;

fn append_project_icon_response_chunk(bytes: &mut Vec<u8>, chunk: &[u8]) -> Result<(), String> {
    let next_length = bytes
        .len()
        .checked_add(chunk.len())
        .ok_or_else(project_icon_size_limit_error)?;
    if next_length > PROJECT_ICON_MAX_BYTES {
        return Err(project_icon_size_limit_error());
    }
    bytes.extend_from_slice(chunk);
    Ok(())
}

impl ProjectIconHttpTransport for ReqwestProjectIconHttpTransport {
    fn fetch<'a>(&'a self, url: Url, timeout: Duration) -> ProjectIconHttpFuture<'a> {
        Box::pin(async move {
            let _ = rustls::crypto::ring::default_provider().install_default();
            let client = reqwest::Client::builder()
                .timeout(timeout)
                .redirect(Policy::none())
                .https_only(true)
                .no_proxy()
                .dns_resolver(PublicProjectIconDnsResolver)
                .build()
                .map_err(|_| "create project icon HTTP client failed".to_string())?;
            let mut response = client
                .get(url)
                .send()
                .await
                .map_err(|_| "download project icon image failed".to_string())?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .ok_or_else(|| "project icon redirect is missing a location".to_string())?
                    .to_str()
                    .map_err(|_| "project icon redirect location is invalid".to_string())?;
                return Ok(ProjectIconHttpHop::Redirect(location.to_owned()));
            }
            if !response.status().is_success() {
                return Err(format!("project icon URL returned {}", response.status()));
            }
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .map(|value| {
                    value
                        .to_str()
                        .map(str::to_owned)
                        .map_err(|_| "project icon response content type is invalid".to_string())
                })
                .transpose()?;
            if content_type
                .as_deref()
                .is_some_and(|value| ManagedImageKind::from_mime_type(value).is_none())
            {
                return Err(project_icon_unsupported_type_error());
            }
            if response
                .content_length()
                .is_some_and(|length| length > PROJECT_ICON_MAX_BYTES as u64)
            {
                return Err(project_icon_size_limit_error());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "read project icon image failed".to_string())?
            {
                append_project_icon_response_chunk(&mut bytes, &chunk)?;
            }
            ensure_project_icon_size(&bytes)?;
            Ok(ProjectIconHttpHop::Image {
                bytes,
                content_type,
            })
        })
    }
}

fn project_icon_remaining_timeout(started_at: Instant) -> Result<Duration, String> {
    PROJECT_ICON_DOWNLOAD_TIMEOUT
        .checked_sub(started_at.elapsed())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| "project icon download timed out".to_string())
}

async fn download_project_icon_url_with_transport<T: ProjectIconHttpTransport>(
    transport: &T,
    url: &str,
) -> Result<Vec<u8>, String> {
    let started_at = Instant::now();
    let mut current = validate_project_icon_network_url(url)?;
    let mut visited = HashSet::new();
    let mut redirect_count = 0;
    loop {
        current = validate_project_icon_network_url(current.as_str())?;
        if !visited.insert(current.as_str().to_owned()) {
            return Err("project icon redirect loop detected".to_string());
        }
        let timeout = project_icon_remaining_timeout(started_at)?;
        match transport.fetch(current.clone(), timeout).await? {
            ProjectIconHttpHop::Image {
                bytes,
                content_type,
            } => {
                let metadata = validate_project_icon_image(&bytes)?;
                if content_type
                    .as_deref()
                    .is_some_and(|value| !metadata.kind.matches_mime_type(value))
                {
                    return Err(
                        "project icon response MIME type does not match its image contents"
                            .to_string(),
                    );
                }
                return Ok(bytes);
            }
            ProjectIconHttpHop::Redirect(location) => {
                if redirect_count >= PROJECT_ICON_MAX_REDIRECTS {
                    return Err(format!(
                        "project icon URL exceeded the {PROJECT_ICON_MAX_REDIRECTS} redirect limit"
                    ));
                }
                current = current
                    .join(&location)
                    .map_err(|_| "project icon redirect location is invalid".to_string())?;
                redirect_count += 1;
            }
        }
    }
}

/// Downloads the image at `url`. Only public hosts over HTTPS are reached, through each redirect,
/// and the bytes must be an icon image within the limits.
pub async fn download_image(url: &str) -> Result<Vec<u8>, String> {
    download_project_icon_url_with_transport(&ReqwestProjectIconHttpTransport, url).await
}

#[cfg(test)]
mod tests;
