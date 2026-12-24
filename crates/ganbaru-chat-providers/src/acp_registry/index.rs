//! Reads the registry index as untrusted data.
//!
//! An unsupported format fails the whole index. A bad entry is left out and the rest stays, so
//! one vendor's mistake never hides the other agents.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// The major version of the index format this reader knows.
const FORMAT_MAJOR_VERSION: &str = "1";
const MAX_ENTRIES: usize = 500;
const MAX_ID_BYTES: usize = 64;
const MAX_NAME_BYTES: usize = 100;
const MAX_VERSION_BYTES: usize = 64;
const MAX_DESCRIPTION_BYTES: usize = 1_000;
const MAX_AUTHORS: usize = 20;
const MAX_LICENSE_BYTES: usize = 100;
const MAX_URL_BYTES: usize = 2_000;
const MAX_PROGRAM_BYTES: usize = 128;
const MAX_PACKAGE_BYTES: usize = 214;
const MAX_ARGUMENTS: usize = 32;
const MAX_ENVIRONMENT_VARIABLES: usize = 32;
const MAX_LAUNCH_VALUE_BYTES: usize = 1_000;

const PLATFORMS: [&str; 8] = [
    "darwin-aarch64",
    "darwin-x86_64",
    "linux-aarch64",
    "linux-aarch64-musl",
    "linux-x86_64",
    "linux-x86_64-musl",
    "windows-aarch64",
    "windows-x86_64",
];

/// One validated agent of the index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RegistryEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: Option<String>,
    pub website: Option<String>,
    pub repository: Option<String>,
    pub icon_url: Option<String>,
    /// Downloads by platform key.
    pub downloads: BTreeMap<String, Launch>,
    pub package: Option<Package>,
}

/// How the index says an installed agent is started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Launch {
    /// The program's file name, or the package's own name for a package.
    pub program: String,
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

/// An agent published to a package registry, at one exact version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Package {
    pub manager: PackageManager,
    pub name: String,
    pub version: String,
    pub launch: Launch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PackageManager {
    Npm,
    Uv,
}

/// The usable entries of the index `document`.
///
/// # Errors
///
/// Fails when the document is not an index of the supported format.
pub(super) fn parse_index(document: &Value) -> ChatResult<Vec<RegistryEntry>> {
    let format = document
        .get("version")
        .and_then(Value::as_str)
        .and_then(|version| version.split('.').next());
    if format != Some(FORMAT_MAJOR_VERSION) {
        return Err(unsupported(
            "The ACP registry uses a format this version cannot read",
        ));
    }
    let agents = document
        .get("agents")
        .and_then(Value::as_array)
        .ok_or_else(|| unsupported("The ACP registry could not be read"))?;
    if agents.len() > MAX_ENTRIES {
        return Err(unsupported(
            "The ACP registry lists more agents than expected",
        ));
    }
    // An id used twice names no single agent, so neither entry is kept.
    let mut uses = HashMap::<&str, usize>::new();
    for id in agents.iter().filter_map(|agent| agent.get("id")?.as_str()) {
        *uses.entry(id).or_default() += 1;
    }
    Ok(agents
        .iter()
        .filter_map(parse_entry)
        .filter(|entry| uses.get(entry.id.as_str()) == Some(&1))
        .collect())
}

fn parse_entry(value: &Value) -> Option<RegistryEntry> {
    let entry = value.as_object()?;
    let distribution = entry.get("distribution")?.as_object()?;
    let downloads = match distribution.get("binary") {
        Some(binary) => parse_downloads(binary.as_object()?)?,
        None => BTreeMap::new(),
    };
    let package = match (distribution.get("npx"), distribution.get("uvx")) {
        (Some(npm), _) => Some(parse_package(npm.as_object()?, PackageManager::Npm)?),
        (None, Some(uv)) => Some(parse_package(uv.as_object()?, PackageManager::Uv)?),
        (None, None) => None,
    };
    if downloads.is_empty() && package.is_none() {
        return None;
    }
    let id = entry.get("id")?.as_str().filter(|id| is_id(id))?;
    Some(RegistryEntry {
        id: id.to_string(),
        name: plain_text(entry.get("name")?, MAX_NAME_BYTES)?,
        version: plain_text(entry.get("version")?, MAX_VERSION_BYTES)?,
        description: plain_text(entry.get("description")?, MAX_DESCRIPTION_BYTES)?,
        authors: match entry.get("authors") {
            Some(authors) => bounded(authors.as_array()?, MAX_AUTHORS)?
                .iter()
                .map(|author| plain_text(author, MAX_NAME_BYTES))
                .collect::<Option<_>>()?,
            None => Vec::new(),
        },
        license: optional(entry, "license", |value| {
            plain_text(value, MAX_LICENSE_BYTES)
        })?,
        website: optional(entry, "website", https_url)?,
        repository: optional(entry, "repository", https_url)?,
        icon_url: optional(entry, "icon", https_url)?,
        downloads,
        package,
    })
}

fn parse_downloads(binary: &Map<String, Value>) -> Option<BTreeMap<String, Launch>> {
    binary
        .iter()
        // A platform added to the format later never hides the platforms known now.
        .filter(|(platform, _)| PLATFORMS.contains(&platform.as_str()))
        .map(|(platform, target)| {
            let target = target.as_object()?;
            https_url(target.get("archive")?)?;
            let command = plain_text(target.get("cmd")?, MAX_LAUNCH_VALUE_BYTES)?;
            let program = command.rsplit(['/', '\\']).next()?;
            Some((platform.clone(), parse_launch(target, program)?))
        })
        .collect()
}

fn parse_package(package: &Map<String, Value>, manager: PackageManager) -> Option<Package> {
    let specification = package.get("package")?.as_str()?;
    let (name, version) = match manager {
        PackageManager::Npm => specification.rsplit_once('@')?,
        PackageManager::Uv => specification
            .split_once("==")
            .or_else(|| specification.split_once('@'))?,
    };
    let named = match manager {
        PackageManager::Npm => is_npm_name(name),
        PackageManager::Uv => is_name(name),
    };
    if !named || name.len() > MAX_PACKAGE_BYTES || !is_exact_version(version) {
        return None;
    }
    let own_name = name.rsplit('/').next()?;
    Some(Package {
        manager,
        name: name.to_string(),
        version: version.to_string(),
        launch: parse_launch(package, own_name)?,
    })
}

fn parse_launch(source: &Map<String, Value>, program: &str) -> Option<Launch> {
    if !is_name(program) || program.len() > MAX_PROGRAM_BYTES {
        return None;
    }
    let arguments = match source.get("args") {
        Some(arguments) => bounded(arguments.as_array()?, MAX_ARGUMENTS)?
            .iter()
            .map(|argument| plain_text(argument, MAX_LAUNCH_VALUE_BYTES))
            .collect::<Option<_>>()?,
        None => Vec::new(),
    };
    let environment = match source.get("env") {
        Some(environment) => {
            let environment = environment.as_object()?;
            if environment.len() > MAX_ENVIRONMENT_VARIABLES {
                return None;
            }
            environment
                .iter()
                .map(|(name, value)| {
                    is_environment_name(name).then_some(())?;
                    Some((name.clone(), plain_text(value, MAX_LAUNCH_VALUE_BYTES)?))
                })
                .collect::<Option<_>>()?
        }
        None => BTreeMap::new(),
    };
    Some(Launch {
        program: program.to_string(),
        arguments,
        environment,
    })
}

/// A member that may be absent, where a present but invalid one makes the entry bad.
fn optional<T>(
    entry: &Map<String, Value>,
    key: &str,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Option<Option<T>> {
    match entry.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => parse(value).map(Some),
    }
}

fn bounded(values: &[Value], maximum: usize) -> Option<&[Value]> {
    (values.len() <= maximum).then_some(values)
}

/// A non-empty single line without characters that hide, reorder, or break text.
fn plain_text(value: &Value, maximum: usize) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty() && text.len() <= maximum && !text.chars().any(is_deceptive))
        .then(|| text.to_string())
}

fn is_deceptive(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{ad}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

fn https_url(value: &Value) -> Option<String> {
    let text = plain_text(value, MAX_URL_BYTES)?;
    let url = reqwest::Url::parse(&text).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES
        && id.starts_with(|character: char| character.is_ascii_lowercase())
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// A file or package name that a shell and a program read as one plain word, never as an option.
fn is_name(name: &str) -> bool {
    name.starts_with(|character: char| character.is_ascii_alphanumeric())
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

fn is_npm_name(name: &str) -> bool {
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, name)| is_name(scope) && is_name(name)),
        None => is_name(name),
    }
}

/// One published version, never a range or a tag such as `latest`.
fn is_exact_version(version: &str) -> bool {
    version.len() <= MAX_VERSION_BYTES
        && version.starts_with(|character: char| character.is_ascii_digit())
        && version.contains('.')
        && version.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+')
        })
        && !version
            .split('.')
            .any(|part| part.eq_ignore_ascii_case("x"))
}

fn is_environment_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && name.starts_with(|character: char| character == '_' || character.is_ascii_alphabetic())
        && name
            .chars()
            .all(|character| character == '_' || character.is_ascii_alphanumeric())
}

fn unsupported(message: &str) -> ChatError {
    ChatError::new(ChatErrorCode::Protocol, message, true)
}
