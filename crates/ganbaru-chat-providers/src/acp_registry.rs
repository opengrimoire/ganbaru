//! The public registry of ACP agents, for the picker in Settings.
//!
//! Ganbaru reads the registry only when the person opens the picker, at most once a day, and
//! sends nothing but a generic client name. The index is untrusted: it fills in a configuration
//! that the person reviews, and it never starts, downloads, or approves a program.

mod icons;
mod index;
mod picker;

use crate::acp::GENERIC_PROFILE;
use crate::models::{
    AcpRegistryRead, ChatError, ChatErrorCode, ChatResult, ProviderInstanceConfig,
};
use crate::registry::{CoreVersion, VersionOrder};
use ganbaru_atomic_files::{
    FileAccess, FinalSymlink, create_private_directories, read_regular_file_capped,
    write_file_atomically,
};
use icons::{MAX_ICON_BYTES, checked_icon, icon_data_url};
use index::{RegistryEntry, parse_index};
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const REGISTRY_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// The folder of the registry's own files, the only place icons are read from.
const REGISTRY_FOLDER_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_INDEX_BYTES: usize = 2 * 1024 * 1024;
const FRESH_FOR_MS: i64 = 24 * 60 * 60 * 1_000;
const PARALLEL_ICON_REQUESTS: usize = 8;

const CACHE_SCHEMA_VERSION: u32 = 1;
const INDEX_FILE: &str = "acp-registry.json";
const ICONS_FILE: &str = "acp-registry-icons.json";
const MAX_INDEX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ICONS_FILE_BYTES: u64 = 20 * 1024 * 1024;

/// One registry read at a time, so two open pickers share a download.
static READ_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The index as it was downloaded, checked again on every read.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CachedIndex {
    schema_version: u32,
    fetched_at_ms: i64,
    index: Value,
}

/// The icons of one downloaded index, by agent id.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CachedIcons {
    schema_version: u32,
    /// The download of the index these icons belong to.
    fetched_at_ms: i64,
    icons: BTreeMap<String, String>,
}

/// The validated index with the time it was downloaded.
struct Snapshot {
    fetched_at_ms: i64,
    stale: bool,
    entries: Vec<RegistryEntry>,
}

/// The agents this device can add, from the cache in `directory` or from the registry when the
/// cache is older than a day. `find_program` returns where this device has a program, by name.
///
/// # Errors
///
/// Fails when the registry cannot be read and the cache holds no list.
pub async fn read_acp_registry(
    directory: &Path,
    now_ms: i64,
    find_program: &(dyn Fn(&str) -> Option<String> + Sync),
) -> ChatResult<AcpRegistryRead> {
    let snapshot = load_snapshot(directory, now_ms, download).await?;
    let (agents, family_agents) =
        picker::picker_agents(&snapshot.entries, picker::platform_keys(), find_program);
    Ok(AcpRegistryRead {
        fetched_at_ms: snapshot.fetched_at_ms,
        stale: snapshot.stale,
        agents,
        family_agents,
    })
}

/// The icons of the agents in the cached index as image addresses, by agent id. An agent without
/// a usable icon is left out.
///
/// # Errors
///
/// Fails when no index is cached yet.
pub async fn read_acp_registry_icons(directory: &Path) -> ChatResult<BTreeMap<String, String>> {
    let icons = load_icons(directory, download).await?;
    Ok(icons
        .iter()
        .map(|(id, icon)| (id.clone(), icon_data_url(icon)))
        .collect())
}

/// The version the registry lists for `agent_id` when it is newer than `installed_version`. Only
/// a cache the picker filled within a day answers, and nothing is downloaded.
pub fn newer_acp_registry_version(
    directory: &Path,
    now_ms: i64,
    agent_id: &str,
    installed_version: &str,
) -> Option<String> {
    let snapshot = cached_snapshot(directory, now_ms).filter(|snapshot| !snapshot.stale)?;
    let listed = snapshot
        .entries
        .into_iter()
        .find(|entry| entry.id == agent_id)?
        .version;
    let installed = CoreVersion::parse_version(installed_version).ok()?;
    (CoreVersion::parse_version(&listed).ok()? > installed).then_some(listed)
}

/// The registry id of the agent `configuration` was added from, when the picker added it.
pub fn registry_agent_id(configuration: &ProviderInstanceConfig) -> Option<&str> {
    (configuration.family_id.as_str() == GENERIC_PROFILE.family.id)
        .then(|| {
            configuration
                .provider_config
                .value
                .get("registryAgentId")?
                .as_str()
        })
        .flatten()
}

async fn load_snapshot<F>(
    directory: &Path,
    now_ms: i64,
    fetch: impl Fn(String, usize) -> F,
) -> ChatResult<Snapshot>
where
    F: Future<Output = ChatResult<Vec<u8>>>,
{
    let _guard = READ_LOCK.lock().await;
    let cached = cached_snapshot(directory, now_ms);
    if let Some(snapshot) = cached.as_ref()
        && !snapshot.stale
    {
        return cached.ok_or_else(missing_index);
    }
    match download_snapshot(directory, now_ms, fetch).await {
        Ok(snapshot) => Ok(snapshot),
        Err(error) => cached.ok_or(error),
    }
}

async fn download_snapshot<F>(
    directory: &Path,
    now_ms: i64,
    fetch: impl Fn(String, usize) -> F,
) -> ChatResult<Snapshot>
where
    F: Future<Output = ChatResult<Vec<u8>>>,
{
    let body = fetch(REGISTRY_URL.to_string(), MAX_INDEX_BYTES).await?;
    let index = serde_json::from_slice::<Value>(&body).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Protocol,
            "The ACP registry could not be read",
            true,
        )
    })?;
    let entries = parse_index(&index)?;
    let cache = CachedIndex {
        schema_version: CACHE_SCHEMA_VERSION,
        fetched_at_ms: now_ms,
        index,
    };
    if let Err(error) = write_cache(directory, INDEX_FILE, &cache) {
        eprintln!("[chat] the ACP registry could not be cached: {error}");
    }
    Ok(Snapshot {
        fetched_at_ms: now_ms,
        stale: false,
        entries,
    })
}

async fn load_icons<F>(
    directory: &Path,
    fetch: impl Fn(String, usize) -> F,
) -> ChatResult<BTreeMap<String, String>>
where
    F: Future<Output = ChatResult<Vec<u8>>> + Send + 'static,
{
    let _guard = READ_LOCK.lock().await;
    let snapshot = cached_snapshot(directory, i64::MIN).ok_or_else(missing_index)?;
    if let Some(cached) = read_cache::<CachedIcons>(directory, ICONS_FILE, MAX_ICONS_FILE_BYTES)
        && cached.schema_version == CACHE_SCHEMA_VERSION
        && cached.fetched_at_ms == snapshot.fetched_at_ms
    {
        return Ok(cached
            .icons
            .into_iter()
            .filter_map(|(id, icon)| Some((id, checked_icon(icon.as_bytes())?)))
            .collect());
    }
    let limit = Arc::new(tokio::sync::Semaphore::new(PARALLEL_ICON_REQUESTS));
    let mut requests = tokio::task::JoinSet::new();
    for entry in snapshot.entries {
        let Some(url) = entry
            .icon_url
            .filter(|url| url.starts_with(REGISTRY_FOLDER_URL))
        else {
            continue;
        };
        let request = fetch(url, MAX_ICON_BYTES);
        let limit = Arc::clone(&limit);
        requests.spawn(async move {
            let _permit = limit.acquire_owned().await.ok()?;
            Some((entry.id, request.await))
        });
    }
    let mut icons = BTreeMap::new();
    let mut unreachable = 0_usize;
    while let Some(answer) = requests.join_next().await {
        match answer {
            Ok(Some((id, Ok(bytes)))) => {
                if let Some(icon) = checked_icon(&bytes) {
                    icons.insert(id, icon);
                }
            }
            Ok(Some((_, Err(_)))) => unreachable += 1,
            Ok(None) | Err(_) => {}
        }
    }
    // Icons missing because the registry was unreachable are asked for again next time.
    if unreachable == 0 {
        let cache = CachedIcons {
            schema_version: CACHE_SCHEMA_VERSION,
            fetched_at_ms: snapshot.fetched_at_ms,
            icons: icons.clone(),
        };
        if let Err(error) = write_cache(directory, ICONS_FILE, &cache) {
            eprintln!("[chat] the ACP registry icons could not be cached: {error}");
        }
    }
    Ok(icons)
}

fn cached_snapshot(directory: &Path, now_ms: i64) -> Option<Snapshot> {
    let cached = read_cache::<CachedIndex>(directory, INDEX_FILE, MAX_INDEX_FILE_BYTES)
        .filter(|cached| cached.schema_version == CACHE_SCHEMA_VERSION)?;
    let entries = parse_index(&cached.index).ok()?;
    let age = now_ms.saturating_sub(cached.fetched_at_ms);
    Some(Snapshot {
        fetched_at_ms: cached.fetched_at_ms,
        // A list from the future means the clock moved, so its age is unknown.
        stale: !(0..FRESH_FOR_MS).contains(&age),
        entries,
    })
}

fn read_cache<T: DeserializeOwned>(directory: &Path, file: &str, limit: u64) -> Option<T> {
    let bytes =
        read_regular_file_capped(&directory.join(file), limit, FinalSymlink::Refuse).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_cache<T: Serialize>(directory: &Path, file: &str, cache: &T) -> std::io::Result<()> {
    create_private_directories(directory)?;
    let bytes = serde_json::to_vec(cache)?;
    write_file_atomically(&directory.join(file), &bytes, FileAccess::OwnerOnly)
}

fn client() -> ChatResult<&'static Client> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .https_only(true)
                .redirect(Policy::none())
                .timeout(REQUEST_TIMEOUT)
                .user_agent("Ganbaru/0.1 ACP registry")
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|_| unreachable_registry())
}

/// The body at `url`, which must be a file of the registry, up to `limit` bytes.
async fn download(url: String, limit: usize) -> ChatResult<Vec<u8>> {
    let mut response = client()?
        .get(url)
        .send()
        .await
        .map_err(|_| unreachable_registry())?;
    if !response.status().is_success() {
        return Err(unreachable_registry());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unreachable_registry())? {
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(ChatError::new(
                ChatErrorCode::Protocol,
                "The ACP registry sent more data than expected",
                true,
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn unreachable_registry() -> ChatError {
    ChatError::new(
        ChatErrorCode::TransportUnavailable,
        "The ACP registry could not be reached",
        true,
    )
}

fn missing_index() -> ChatError {
    ChatError::new(
        ChatErrorCode::TransportUnavailable,
        "The ACP registry has not been read yet",
        true,
    )
}

#[cfg(test)]
mod tests;
