//! Bounded access to documented coding-agent configuration and instruction files.

use super::settings_commands::read_provider;
use crate::chat::context::{ChatStore, ProviderSettings};
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ProviderInstanceConfig, ProviderInstanceId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

const MAX_PROVIDER_FILE_BYTES: u64 = 1024 * 1024;
/// Extensions OpenCode accepts for a configuration file named by `OPENCODE_CONFIG`.
const OPENCODE_CONFIG_EXTENSIONS: &[&str] = &["json", "jsonc"];
/// The CLI rejects settings without a schema version. Sessions keep Contributor mode off while
/// the file is missing, and a file that does not name it can turn it on.
const META_STARTING_CONFIGURATION: &str =
    "{\n  \"schema_version\": 1,\n  \"contributor_mode_enabled\": false\n}\n";
static PROVIDER_FILE_WRITE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub struct ProviderFileState {
    mutation_lock: Mutex<()>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderFileKind {
    Configuration,
    Instructions,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderFileFormat {
    Toml,
    Json,
    Jsonc,
    Markdown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderFileRead {
    pub file_id: String,
    pub name: String,
    pub kind: ProviderFileKind,
    pub format: ProviderFileFormat,
    pub path: String,
    pub exists: bool,
    pub contents: String,
    pub revision: String,
}

/// The pending edits of one provider file, written together in a single save.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProviderFileRequest {
    pub instance_id: ProviderInstanceId,
    pub file_id: String,
    pub contents: String,
    pub expected_revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProviderFileSpec {
    file_id: String,
    kind: ProviderFileKind,
    format: ProviderFileFormat,
    path: PathBuf,
    /// Whether saving may create missing parent folders. Only paths in the provider home may.
    create_parent: bool,
    /// The text the editor shows while the file is missing.
    starting_text: &'static str,
}

pub fn chat_read_provider_files(
    store: &ChatStore,
    instance_id: ProviderInstanceId,
) -> ChatResult<Vec<ProviderFileRead>> {
    let provider = read_provider(store, &instance_id)?;
    crate::chat::settings::require_runtime_approved_on_device(store, &provider.configuration)?;
    let private_home =
        crate::chat::settings::configured_private_home(store, &provider.configuration)?;
    provider_file_specs(&provider.configuration, private_home.as_deref())?
        .into_iter()
        .map(read_provider_file)
        .collect()
}

/// Writes the edited text of a provider file, after checking that the file still has the
/// revision the edit started from. Returns the file the provider reads after the save, which is
/// another one when the save emptied an override file.
pub fn chat_save_provider_file(
    providers: &ProviderSettings,
    request: SaveProviderFileRequest,
) -> ChatResult<ProviderFileRead> {
    let state = providers.files();
    validate_contents(&request.contents)?;
    let _guard = state
        .mutation_lock
        .lock()
        .map_err(|_| provider_file_error())?;
    let provider = read_provider(providers.store(), &request.instance_id)?;
    crate::chat::settings::require_runtime_approved_on_device(
        providers.store(),
        &provider.configuration,
    )?;
    let private_home =
        crate::chat::settings::configured_private_home(providers.store(), &provider.configuration)?;
    let find_spec = || {
        provider_file_specs(&provider.configuration, private_home.as_deref())?
            .into_iter()
            .find(|spec| spec.file_id == request.file_id)
            .ok_or_else(|| ChatError::validation("fileId", "Provider file is not supported"))
    };
    let spec = find_spec()?;
    let current = read_provider_file(spec.clone())?;
    if current.revision != request.expected_revision {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The provider file changed outside Ganbaru. Reload it before saving.",
            true,
        ));
    }
    write_text_file_atomically(&spec.path, &request.contents, spec.create_parent)?;
    read_provider_file(find_spec()?)
}

/// The files a provider instance reads: its configuration and user instructions, in the
/// private home that its launches use when it has one.
fn provider_file_specs(
    configuration: &ProviderInstanceConfig,
    private_home: Option<&Path>,
) -> ChatResult<Vec<ProviderFileSpec>> {
    let family = configuration.family_id.as_str();
    // A generic ACP agent has no documented configuration location Ganbaru could name.
    if family == "acp" {
        return Ok(Vec::new());
    }
    let home = match private_home {
        Some(home) => home.to_path_buf(),
        None => provider_home(configuration)?,
    };
    let mut specs = match family {
        // Codex skips a blank override file.
        "codex" => vec![
            configuration_spec(
                "configuration",
                home.join("config.toml"),
                ProviderFileFormat::Toml,
            ),
            instructions_spec(
                first_file(&home, &["AGENTS.override.md", "AGENTS.md"], has_text)
                    .unwrap_or_else(|| home.join("AGENTS.md")),
            ),
        ],
        "claude" => standard_pair(
            &home,
            "settings.json",
            ProviderFileFormat::Json,
            "CLAUDE.md",
        ),
        // The CLI combines both instruction files, so the dialog edits the one in use.
        "google" => vec![
            configuration_spec(
                "configuration",
                home.join("antigravity-cli").join("settings.json"),
                ProviderFileFormat::Json,
            ),
            instructions_spec(
                first_file(&home, &["GEMINI.md", "AGENTS.md"], has_text)
                    .unwrap_or_else(|| home.join("GEMINI.md")),
            ),
        ],
        "grok" => standard_pair(&home, "config.toml", ProviderFileFormat::Toml, "AGENTS.md"),
        // The CLI strips comments from its settings.
        "github" => standard_pair(
            &home,
            "settings.json",
            ProviderFileFormat::Jsonc,
            "copilot-instructions.md",
        ),
        "kiro" => standard_pair(
            &home,
            "settings/cli.json",
            ProviderFileFormat::Json,
            "steering/AGENTS.md",
        ),
        "meta" => vec![
            ProviderFileSpec {
                starting_text: META_STARTING_CONFIGURATION,
                ..configuration_spec(
                    "configuration",
                    home.join("settings.json"),
                    ProviderFileFormat::Json,
                )
            },
            instructions_spec(home.join("AGENTS.md")),
        ],
        // Pi reads only the first of these that exists, even a blank one.
        "pi" => vec![
            configuration_spec(
                "configuration",
                home.join("settings.json"),
                ProviderFileFormat::Json,
            ),
            instructions_spec(
                first_file(
                    &home,
                    &["AGENTS.override.md", "AGENTS.md", "CLAUDE.md"],
                    Path::is_file,
                )
                .unwrap_or_else(|| home.join("AGENTS.md")),
            ),
        ],
        "opencode" => opencode_specs(configuration, &home)?,
        _ => {
            return Err(ChatError::unsupported(
                "This provider does not expose documented editable files",
            ));
        }
    };
    specs.sort_by(|left, right| left.file_id.cmp(&right.file_id));
    Ok(specs)
}

/// The first of `names` in `home` whose path is `in_use`.
fn first_file(home: &Path, names: &[&str], in_use: fn(&Path) -> bool) -> Option<PathBuf> {
    names
        .iter()
        .map(|name| home.join(name))
        .find(|path| in_use(path))
}

/// Whether `path` is a file with text. A file that cannot be read counts, so the dialog reports
/// the problem instead of offering another file.
fn has_text(path: &Path) -> bool {
    path.is_file() && read_bounded_utf8(path).map_or(true, |text| !text.trim().is_empty())
}

fn standard_pair(
    home: &Path,
    configuration_name: &str,
    configuration_format: ProviderFileFormat,
    instructions_name: &str,
) -> Vec<ProviderFileSpec> {
    vec![
        configuration_spec(
            "configuration",
            home.join(configuration_name),
            configuration_format,
        ),
        instructions_spec(home.join(instructions_name)),
    ]
}

fn configuration_spec(
    file_id: &str,
    path: PathBuf,
    format: ProviderFileFormat,
) -> ProviderFileSpec {
    ProviderFileSpec {
        file_id: file_id.to_string(),
        kind: ProviderFileKind::Configuration,
        format,
        path,
        create_parent: true,
        starting_text: "",
    }
}

fn instructions_spec(path: PathBuf) -> ProviderFileSpec {
    ProviderFileSpec {
        file_id: "instructions".to_string(),
        kind: ProviderFileKind::Instructions,
        format: ProviderFileFormat::Markdown,
        path,
        create_parent: true,
        starting_text: "",
    }
}

/// OpenCode files: the file `OPENCODE_CONFIG` names, the configuration in the instance's home,
/// and the global configuration, which OpenCode loads first even when the instance has its own
/// home.
fn opencode_specs(
    configuration: &ProviderInstanceConfig,
    home: &Path,
) -> ChatResult<Vec<ProviderFileSpec>> {
    let mut specs = Vec::new();
    if let Some(custom_path) = configured_environment(configuration, "OPENCODE_CONFIG") {
        let path = opencode_config_path(&custom_path)?;
        specs.push(ProviderFileSpec {
            create_parent: false,
            ..configuration_spec("custom_configuration", path.clone(), json_format(&path))
        });
    }
    opencode_folder_specs(home, "configuration", &mut specs);
    let global = opencode_global_folder(configuration);
    if global != home {
        opencode_folder_specs(&global, "global_configuration", &mut specs);
    }
    specs.push(instructions_spec(home.join("AGENTS.md")));
    Ok(specs)
}

/// The `opencode.json` and `opencode.jsonc` of `folder`: whichever exist, or the JSON file when
/// neither does.
fn opencode_folder_specs(folder: &Path, file_id: &str, specs: &mut Vec<ProviderFileSpec>) {
    let json = folder.join("opencode.json");
    let jsonc = folder.join("opencode.jsonc");
    let shows_json = json.exists() || !jsonc.exists();
    if shows_json {
        specs.push(configuration_spec(file_id, json, ProviderFileFormat::Json));
    }
    if jsonc.exists() {
        let id = if shows_json {
            format!("{file_id}_jsonc")
        } else {
            file_id.to_string()
        };
        specs.push(configuration_spec(&id, jsonc, ProviderFileFormat::Jsonc));
    }
}

/// The folder of OpenCode's global configuration: `opencode` under the XDG configuration home.
fn opencode_global_folder(configuration: &ProviderInstanceConfig) -> PathBuf {
    configured_environment(configuration, "XDG_CONFIG_HOME")
        .or_else(|| process_environment("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| user_home().join(".config"))
        .join("opencode")
}

/// Resolves an `OPENCODE_CONFIG` value, which must name a JSON or JSONC file.
///
/// The value is user configuration that this device confirmed before the portal opens, so it may
/// point outside the provider home as OpenCode allows; the extension check keeps it from naming
/// keys, shell profiles, or other non-configuration files.
fn opencode_config_path(value: &str) -> ChatResult<PathBuf> {
    let path = resolve_absolute_path(value, "OPENCODE_CONFIG")?;
    let supported = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            OPENCODE_CONFIG_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        });
    if !supported {
        return Err(ChatError::validation(
            "OPENCODE_CONFIG",
            "OPENCODE_CONFIG must name a JSON or JSONC file",
        ));
    }
    Ok(path)
}

/// The folder that holds a provider's user configuration and instruction files: the instance's
/// provider home, then the provider's own home variable, then its default under the user home.
///
/// # Errors
///
/// Returns an unsupported error for a family without documented files, or a validation error
/// when the resolved path is not absolute.
pub(crate) fn provider_home(configuration: &ProviderInstanceConfig) -> ChatResult<PathBuf> {
    let family = configuration.family_id.as_str();
    let configured = configuration
        .provider_home
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let value = match family {
        "codex" => configured
            .map(str::to_string)
            .or_else(|| process_environment("CODEX_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".codex")),
        "claude" => configured
            .map(str::to_string)
            .or_else(|| process_environment("CLAUDE_CONFIG_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".claude")),
        // No option or variable moves this folder.
        "google" => user_home().join(".gemini"),
        "grok" => configured
            .map(str::to_string)
            .or_else(|| configured_environment(configuration, "GROK_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".grok")),
        "github" => configured
            .map(str::to_string)
            .or_else(|| configured_environment(configuration, "COPILOT_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".copilot")),
        "kiro" => configured
            .map(str::to_string)
            .or_else(|| configured_environment(configuration, "KIRO_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".kiro")),
        // The CLI keeps its folder name inside the folder that `XDG_CONFIG_HOME` names.
        "meta" => configured_environment(configuration, "XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".config"))
            .join("muse"),
        "pi" => configured
            .map(str::to_string)
            .or_else(|| configured_environment(configuration, "PI_CODING_AGENT_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".pi").join("agent")),
        "opencode" => configured
            .map(PathBuf::from)
            .or_else(|| {
                configured_environment(configuration, "OPENCODE_CONFIG_DIR").map(PathBuf::from)
            })
            .unwrap_or_else(|| opencode_global_folder(configuration)),
        _ => return Err(ChatError::unsupported("Provider files are unavailable")),
    };
    resolve_absolute_path(value.to_string_lossy().as_ref(), "providerHome")
}

fn configured_environment(configuration: &ProviderInstanceConfig, name: &str) -> Option<String> {
    let value = configuration.environment.get(name)?.trim();
    if value == format!("inherit:{name}") {
        process_environment(name)
    } else if value.is_empty() || value.starts_with("inherit:") {
        None
    } else {
        Some(value.to_string())
    }
}

fn process_environment(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The user's home folder, from `HOME` or `USERPROFILE`.
pub(crate) fn user_home() -> PathBuf {
    #[cfg(windows)]
    let names = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let names = ["HOME", "USERPROFILE"];
    names
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn resolve_absolute_path(value: &str, field: &str) -> ChatResult<PathBuf> {
    let path = if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        if value.len() == 1 {
            user_home()
        } else {
            user_home().join(&value[2..])
        }
    } else {
        PathBuf::from(value)
    };
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err(ChatError::validation(
            field,
            "Provider file path must be absolute",
        ));
    }
    Ok(path)
}

fn read_provider_file(spec: ProviderFileSpec) -> ChatResult<ProviderFileRead> {
    reject_symbolic_path(&spec.path)?;
    let exists = spec.path.exists();
    let contents = if exists {
        read_bounded_utf8(&spec.path)?
    } else {
        spec.starting_text.to_string()
    };
    Ok(ProviderFileRead {
        file_id: spec.file_id,
        name: spec
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(provider_file_error)?,
        kind: spec.kind,
        format: spec.format,
        path: display_path(&spec.path),
        exists,
        revision: revision(&contents, exists),
        contents,
    })
}

/// Home-relative display form of a provider file path, so the webview never sees the home folder.
fn display_path(path: &Path) -> String {
    match path.strip_prefix(user_home()) {
        Ok(relative) if user_home().is_absolute() => {
            let relative = relative.to_string_lossy();
            if relative.is_empty() {
                "~".to_string()
            } else {
                format!("~{}{relative}", std::path::MAIN_SEPARATOR)
            }
        }
        _ => path.to_string_lossy().into_owned(),
    }
}

fn read_bounded_utf8(path: &Path) -> ChatResult<String> {
    let metadata = fs::metadata(path).map_err(|_| provider_file_error())?;
    if !metadata.is_file() || metadata.len() > MAX_PROVIDER_FILE_BYTES {
        return Err(ChatError::validation(
            "providerFile",
            "Provider file must be a UTF-8 text file no larger than 1 MiB",
        ));
    }
    let mut file = File::open(path).map_err(|_| provider_file_error())?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_PROVIDER_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| provider_file_error())?;
    if bytes.len() as u64 > MAX_PROVIDER_FILE_BYTES {
        return Err(ChatError::validation(
            "providerFile",
            "Provider file exceeds the 1 MiB limit",
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        ChatError::validation("providerFile", "Provider file must contain valid UTF-8")
    })
}

fn validate_contents(contents: &str) -> ChatResult<()> {
    if contents.len() as u64 > MAX_PROVIDER_FILE_BYTES || contents.contains('\0') {
        return Err(ChatError::validation(
            "contents",
            "Provider file must be UTF-8 text no larger than 1 MiB",
        ));
    }
    Ok(())
}

fn revision(contents: &str, exists: bool) -> String {
    let mut digest = Sha256::new();
    digest.update(if exists {
        b"provider-file-v1\0".as_slice()
    } else {
        b"provider-file-missing-v1\0".as_slice()
    });
    digest.update(contents.as_bytes());
    format!("{:x}", digest.finalize())
}

fn reject_symbolic_path(path: &Path) -> ChatResult<()> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(ChatError::validation(
                    "providerFile",
                    "Symbolic links are not editable from Chat settings",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return Err(provider_file_error()),
        }
    }
    Ok(())
}

fn write_text_file_atomically(path: &Path, contents: &str, create_parent: bool) -> ChatResult<()> {
    let parent = path.parent().ok_or_else(provider_file_error)?;
    reject_symbolic_path(path)?;
    if !parent.is_dir() {
        if !create_parent {
            return Err(ChatError::validation(
                "providerFile",
                "The folder for this provider file does not exist",
            ));
        }
        ganbaru_atomic_files::create_private_directories(parent)
            .map_err(|_| provider_file_error())?;
    }
    reject_symbolic_path(path)?;
    let file_name = path
        .file_name()
        .ok_or_else(provider_file_error)?
        .to_string_lossy();
    let generation = PROVIDER_FILE_WRITE_GENERATION.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(
        ".{file_name}.ganbaru.{}.{}.tmp",
        std::process::id(),
        generation
    ));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|_| provider_file_error())?;
        file.write_all(contents.as_bytes())
            .map_err(|_| provider_file_error())?;
        file.sync_all().map_err(|_| provider_file_error())?;
        replace_file(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(not(windows))]
fn replace_file(temporary: &Path, target: &Path) -> ChatResult<()> {
    fs::rename(temporary, target).map_err(|_| provider_file_error())
}

#[cfg(windows)]
fn replace_file(temporary: &Path, target: &Path) -> ChatResult<()> {
    if !target.exists() {
        return fs::rename(temporary, target).map_err(|_| provider_file_error());
    }
    let generation = PROVIDER_FILE_WRITE_GENERATION.fetch_add(1, Ordering::Relaxed);
    let backup = target.with_extension(format!(
        "ganbaru.{}.{}.backup",
        std::process::id(),
        generation
    ));
    fs::rename(target, &backup).map_err(|_| provider_file_error())?;
    if fs::rename(temporary, target).is_err() {
        let _ = fs::rename(&backup, target);
        return Err(provider_file_error());
    }
    fs::remove_file(backup).map_err(|_| provider_file_error())
}

fn json_format(path: &Path) -> ProviderFileFormat {
    if path.extension().and_then(|value| value.to_str()) == Some("jsonc") {
        ProviderFileFormat::Jsonc
    } else {
        ProviderFileFormat::Json
    }
}

fn provider_file_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Provider file could not be read or saved",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_chat_contracts::models::{ProviderFamilyId, VersionedJson};
    use std::collections::BTreeMap;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let generation = PROVIDER_FILE_WRITE_GENERATION.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ganbaru-provider-files-{label}-{}-{generation}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn configuration(family: &str, home: &Path) -> ProviderInstanceConfig {
        ProviderInstanceConfig {
            schema_version: 1,
            instance_id: ProviderInstanceId::new(format!("{family}-test")).unwrap(),
            family_id: ProviderFamilyId::new(family).unwrap(),
            label: family.to_string(),
            enabled: true,
            executable: family.to_string(),
            provider_home: Some(home.to_string_lossy().into_owned()),
            launch_arguments: Vec::new(),
            environment: BTreeMap::new(),
            credential_references: BTreeMap::new(),
            provider_config: VersionedJson {
                schema_version: 1,
                value: serde_json::json!({}),
            },
            internal_mcp: None,
            private_home: None,
            unknown_fields: BTreeMap::new(),
        }
    }

    #[test]
    fn provider_specs_keep_each_family_in_its_documented_home() {
        let root = PathBuf::from("/provider-home");
        let cases = [
            ("codex", "config.toml", Some("AGENTS.md")),
            ("claude", "settings.json", Some("CLAUDE.md")),
            ("grok", "config.toml", Some("AGENTS.md")),
            ("github", "settings.json", Some("copilot-instructions.md")),
            ("kiro", "settings/cli.json", Some("steering/AGENTS.md")),
            ("pi", "settings.json", Some("AGENTS.md")),
        ];
        for (family, config_name, instruction_name) in cases {
            let specs = provider_file_specs(&configuration(family, &root), None).unwrap();
            assert!(specs.iter().any(|spec| spec.path == root.join(config_name)));
            assert!(
                specs
                    .iter()
                    .any(|spec| spec.path == root.join(instruction_name.unwrap()))
            );
        }
    }

    #[test]
    fn meta_files_follow_the_configuration_folder_of_the_instance() {
        let mut meta = configuration("meta", Path::new("/unused"));
        meta.environment
            .insert("XDG_CONFIG_HOME".into(), "/configuration".into());
        let paths = provider_file_specs(&meta, None)
            .unwrap()
            .into_iter()
            .map(|spec| spec.path)
            .collect::<Vec<_>>();
        let home = resolve_absolute_path("/configuration/muse", "home").unwrap();
        assert_eq!(paths, [home.join("settings.json"), home.join("AGENTS.md")]);
    }

    #[test]
    fn google_files_are_the_cli_settings_and_one_instruction_file() {
        let specs =
            provider_file_specs(&configuration("google", Path::new("/unused")), None).unwrap();
        let home = resolve_absolute_path("~/.gemini", "home").unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].path, home.join("antigravity-cli/settings.json"));
        assert_eq!(specs[1].kind, ProviderFileKind::Instructions);
        assert_eq!(specs[1].path.parent(), Some(home.as_path()));
    }

    #[test]
    fn generic_acp_agents_expose_no_provider_files() {
        let specs =
            provider_file_specs(&configuration("acp", Path::new("/provider-home")), None).unwrap();
        assert!(specs.is_empty());
    }

    #[test]
    fn a_missing_meta_configuration_starts_with_contributor_mode_off() {
        let root = TestDirectory::new("meta-starting-text");
        let mut meta = configuration("meta", root.path());
        meta.environment.insert(
            "XDG_CONFIG_HOME".into(),
            root.path().to_string_lossy().into_owned(),
        );
        let spec = provider_file_specs(&meta, None)
            .unwrap()
            .into_iter()
            .find(|spec| spec.kind == ProviderFileKind::Configuration)
            .unwrap();
        let missing = read_provider_file(spec.clone()).unwrap();
        assert!(!missing.exists);
        let document: serde_json::Value = serde_json::from_str(&missing.contents).unwrap();
        assert_eq!(
            document,
            serde_json::json!({ "schema_version": 1, "contributor_mode_enabled": false })
        );

        write_text_file_atomically(&spec.path, "", true).unwrap();
        assert_eq!(read_provider_file(spec).unwrap().contents, "");
    }

    #[test]
    fn grok_files_follow_the_private_home_of_an_api_key_instance() {
        let private = Path::new("/config/ganbaru/chat-provider-homes/vault/instance");
        let specs = provider_file_specs(
            &configuration("grok", Path::new("/provider-home")),
            Some(private),
        )
        .unwrap();
        assert!(specs.iter().all(|spec| spec.path.starts_with(private)));
    }

    #[test]
    fn opencode_with_its_own_home_also_shows_the_global_configuration() {
        let root = TestDirectory::new("opencode-global");
        let mut opencode = configuration("opencode", &root.path().join("instance"));
        opencode.environment.insert(
            "XDG_CONFIG_HOME".to_string(),
            root.path().join("config").to_string_lossy().into_owned(),
        );
        let specs = provider_file_specs(&opencode, None).unwrap();
        let global = specs
            .iter()
            .find(|spec| spec.file_id == "global_configuration")
            .unwrap();
        assert_eq!(
            global.path,
            root.path()
                .join("config")
                .join("opencode")
                .join("opencode.json")
        );
        opencode.provider_home = None;
        let specs = provider_file_specs(&opencode, None).unwrap();
        assert!(
            specs
                .iter()
                .all(|spec| !spec.file_id.starts_with("global_"))
        );
    }

    #[test]
    fn opencode_honors_its_config_directory_and_explicit_config_file() {
        let root = TestDirectory::new("opencode");
        let mut configured_home = configuration("opencode", root.path());
        let specs = provider_file_specs(&configured_home, None).unwrap();
        assert!(
            specs
                .iter()
                .any(|spec| spec.path == root.path().join("opencode.json"))
        );
        assert!(
            specs
                .iter()
                .any(|spec| spec.path == root.path().join("AGENTS.md"))
        );

        let custom = root.path().join("custom.jsonc");
        configured_home.environment.insert(
            "OPENCODE_CONFIG".to_string(),
            custom.to_string_lossy().into_owned(),
        );
        let specs = provider_file_specs(&configured_home, None).unwrap();
        let config = specs
            .iter()
            .find(|spec| spec.file_id == "custom_configuration")
            .unwrap();
        assert_eq!(config.path, custom);
        assert_eq!(config.format, ProviderFileFormat::Jsonc);
    }

    #[test]
    fn read_and_write_preserve_revisions_and_missing_state() {
        let root = TestDirectory::new("round-trip");
        let spec = configuration_spec(
            "configuration",
            root.path().join("config.toml"),
            ProviderFileFormat::Toml,
        );
        let missing = read_provider_file(spec.clone()).unwrap();
        assert!(!missing.exists);
        write_text_file_atomically(&spec.path, "approval_policy = \"on-request\"\n", true).unwrap();
        let saved = read_provider_file(spec).unwrap();
        assert!(saved.exists);
        assert_eq!(saved.contents, "approval_policy = \"on-request\"\n");
        assert_ne!(saved.revision, missing.revision);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_parent_directories_are_rejected() {
        use std::os::unix::fs::symlink;

        let root = TestDirectory::new("symlink");
        let real = root.path().join("real");
        fs::create_dir_all(&real).unwrap();
        let linked = root.path().join("linked");
        symlink(&real, &linked).unwrap();
        let error = reject_symbolic_path(&linked.join("config.toml")).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation);
    }

    #[test]
    fn opencode_config_must_name_a_json_file() {
        let root = TestDirectory::new("opencode-target");
        let mut configuration = configuration("opencode", root.path());
        for target in [
            "~/.ssh/id_ed25519",
            "~/.bashrc",
            "/etc/passwd",
            "relative.json",
        ] {
            configuration
                .environment
                .insert("OPENCODE_CONFIG".to_string(), target.to_string());
            let error = provider_file_specs(&configuration, None).unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Validation, "{target}");
        }
        configuration.environment.insert(
            "OPENCODE_CONFIG".to_string(),
            "~/work/opencode.JSON".to_string(),
        );
        assert!(provider_file_specs(&configuration, None).is_ok());
    }

    #[test]
    fn custom_config_saves_never_create_missing_folders() {
        let root = TestDirectory::new("missing-parent");
        let mut opencode = configuration("opencode", root.path());
        let target = root.path().join("absent").join("opencode.json");
        opencode.environment.insert(
            "OPENCODE_CONFIG".to_string(),
            target.to_string_lossy().into_owned(),
        );
        let spec = provider_file_specs(&opencode, None)
            .unwrap()
            .into_iter()
            .find(|spec| spec.file_id == "custom_configuration")
            .unwrap();
        assert!(!spec.create_parent);
        let error = write_text_file_atomically(&spec.path, "{}", spec.create_parent).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation);
        assert!(!root.path().join("absent").exists());

        let home_spec =
            provider_file_specs(&configuration("codex", &root.path().join("new-home")), None)
                .unwrap()
                .remove(0);
        write_text_file_atomically(&home_spec.path, "", home_spec.create_parent).unwrap();
        assert!(home_spec.path.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(root.path().join("new-home"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_parents_are_rejected_before_any_folder_is_created() {
        use std::os::unix::fs::symlink;

        let root = TestDirectory::new("symlink-write");
        let real = root.path().join("real");
        fs::create_dir_all(&real).unwrap();
        let linked = root.path().join("linked");
        symlink(&real, &linked).unwrap();
        let target = linked.join("nested").join("config.toml");
        let error = write_text_file_atomically(&target, "x", true).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation);
        assert!(!real.join("nested").exists());
    }

    #[test]
    fn display_paths_hide_the_home_folder() {
        let inside = user_home().join(".codex").join("config.toml");
        let shown = display_path(&inside);
        assert!(shown.starts_with('~'));
        assert!(!shown.contains(user_home().to_string_lossy().as_ref()));
        assert!(shown.ends_with("config.toml"));
    }

    /// Name of the instruction file the dialog shows for `configuration`.
    fn instructions_name(configuration: &ProviderInstanceConfig) -> String {
        let mut names = provider_file_specs(configuration, None)
            .unwrap()
            .into_iter()
            .filter(|spec| spec.kind == ProviderFileKind::Instructions)
            .map(|spec| read_provider_file(spec).unwrap().name)
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 1);
        names.remove(0)
    }

    #[test]
    fn codex_shows_its_override_file_only_while_it_has_text() {
        let root = TestDirectory::new("codex-override");
        let codex = configuration("codex", root.path());
        fs::write(root.path().join("AGENTS.md"), "Use pnpm.").unwrap();
        assert_eq!(instructions_name(&codex), "AGENTS.md");
        fs::write(root.path().join("AGENTS.override.md"), "  \n").unwrap();
        assert_eq!(instructions_name(&codex), "AGENTS.md");
        fs::write(root.path().join("AGENTS.override.md"), "Use npm.").unwrap();
        assert_eq!(instructions_name(&codex), "AGENTS.override.md");
    }

    #[test]
    fn pi_shows_the_first_instruction_file_that_exists() {
        let root = TestDirectory::new("pi-instructions");
        let pi = configuration("pi", root.path());
        assert_eq!(instructions_name(&pi), "AGENTS.md");
        fs::write(root.path().join("CLAUDE.md"), "Use pnpm.").unwrap();
        assert_eq!(instructions_name(&pi), "CLAUDE.md");
        fs::write(root.path().join("AGENTS.md"), "Use pnpm.").unwrap();
        assert_eq!(instructions_name(&pi), "AGENTS.md");
        fs::write(root.path().join("AGENTS.override.md"), "").unwrap();
        assert_eq!(instructions_name(&pi), "AGENTS.override.md");
    }

    #[test]
    fn an_instruction_file_in_use_wins_over_a_blank_one() {
        let root = TestDirectory::new("instructions-in-use");
        let names = ["GEMINI.md", "AGENTS.md"];
        let shown = || first_file(root.path(), &names, has_text);
        assert_eq!(shown(), None);
        fs::write(root.path().join("GEMINI.md"), "\n").unwrap();
        fs::write(root.path().join("AGENTS.md"), "Use pnpm.").unwrap();
        assert_eq!(shown(), Some(root.path().join("AGENTS.md")));
        fs::write(root.path().join("GEMINI.md"), "Use pnpm.").unwrap();
        assert_eq!(shown(), Some(root.path().join("GEMINI.md")));
    }

    #[test]
    fn revisions_distinguish_missing_and_empty_files() {
        assert_ne!(revision("", false), revision("", true));
        assert_ne!(revision("first", true), revision("second", true));
    }
}
