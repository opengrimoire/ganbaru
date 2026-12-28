//! The managed image files of project icons: what may be saved, read, downloaded, and deleted.
//!
//! A file is content addressed, so saving the same image twice keeps one file.

use base64::{Engine as _, engine::general_purpose};
use ganbaru_atomic_files::{FinalSymlink, read_regular_file_capped};
use ganbaru_image_metadata::{
    ManagedImageDimensionError, ManagedImageKind, ManagedImageMetadata, ManagedImageMetadataError,
    parse_managed_image_metadata, validate_managed_image_dimensions,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
};

use crate::icons::PROJECT_ICON_DIR;

mod download;

pub use download::download_image;

/// Project icon files this process created. A discarded upload may delete only these, so a
/// webview cannot remove icons that existed before it saved them.
static CREATED_PROJECT_ICONS: LazyLock<Mutex<HashSet<PathBuf>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

fn created_project_icons() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    CREATED_PROJECT_ICONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

const PROJECT_ICON_MAX_DISPLAY_MEGABYTES: usize = 3;
const PROJECT_ICON_MAX_BYTES: usize = PROJECT_ICON_MAX_DISPLAY_MEGABYTES * 1024 * 1024;
const PROJECT_ICON_MAX_BASE64_CHARS: usize = PROJECT_ICON_MAX_BYTES.div_ceil(3) * 4;
/// File extensions an icon file may have.
pub const PROJECT_ICON_ALLOWED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];

/// A saved icon file, named by its path under the vault `assets` folder.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectIconAsset {
    pub relative_path: String,
}

fn validate_project_icon_relative_path(relative_path: &str) -> Result<&str, String> {
    let relative_path = relative_path.trim();
    let prefix = format!("{PROJECT_ICON_DIR}/");
    let file_name = relative_path
        .strip_prefix(&prefix)
        .ok_or_else(|| "project icon path must stay under project-icons".to_string())?;
    if file_name.is_empty() {
        return Err("project icon path is missing a file name".to_string());
    }
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("project icon path cannot contain nested or parent paths".to_string());
    }
    let path = Path::new(file_name);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("project icon path cannot contain nested or parent paths".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !PROJECT_ICON_ALLOWED_EXTENSIONS
        .iter()
        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    {
        return Err(project_icon_unsupported_type_error());
    }
    Ok(file_name)
}

fn project_icon_unsupported_type_error() -> String {
    "Use PNG, JPG, or WebP. SVG is blocked for security because it can contain interactive or external content.".to_string()
}

fn ensure_project_icon_size(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("project icon image is empty".to_string());
    }
    if bytes.len() > PROJECT_ICON_MAX_BYTES {
        return Err(project_icon_size_limit_error());
    }
    Ok(())
}

fn project_icon_size_limit_label() -> String {
    format!("{PROJECT_ICON_MAX_DISPLAY_MEGABYTES} MB")
}

fn project_icon_size_limit_error() -> String {
    format!(
        "project icon image exceeds the {} limit",
        project_icon_size_limit_label()
    )
}

fn project_icon_metadata_error(error: ManagedImageMetadataError) -> String {
    match error {
        ManagedImageMetadataError::UnsupportedFormat => project_icon_unsupported_type_error(),
        ManagedImageMetadataError::MalformedHeader(reason) => {
            format!("project icon image header is malformed: {reason}")
        }
    }
}

fn project_icon_dimension_error(error: ManagedImageDimensionError) -> String {
    format!("project icon image {error}")
}

fn validate_project_icon_image(bytes: &[u8]) -> Result<ManagedImageMetadata, String> {
    let metadata = parse_managed_image_metadata(bytes).map_err(project_icon_metadata_error)?;
    validate_managed_image_dimensions(metadata).map_err(project_icon_dimension_error)?;
    Ok(metadata)
}

fn hex_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn write_binary_file_atomically(
    vault_root: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    ganbaru_atomic_files::write_file_atomically_within(
        vault_root,
        path,
        bytes,
        ganbaru_atomic_files::FileAccess::Default,
    )
    .map_err(|error| format!("save project icon: {error}"))
}

/// The absolute path of the icon file `relative_path` names under `vault_root`.
pub fn asset_path(vault_root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let file_name = validate_project_icon_relative_path(relative_path)?;
    Ok(icon_folder(vault_root).join(file_name))
}

fn icon_folder(vault_root: &Path) -> PathBuf {
    vault_root.join("assets").join(PROJECT_ICON_DIR)
}

/// Checks the bytes of an icon image and saves them under `vault_root`. The caller holds the
/// managed write permit of the vault.
pub fn save_image(vault_root: &Path, bytes: &[u8]) -> Result<ProjectIconAsset, String> {
    ensure_project_icon_size(bytes)?;
    let kind = validate_project_icon_image(bytes)?.kind;
    let file_name = format!("{}.{}", hex_hash(bytes), kind.extension());
    let relative_path = format!("{PROJECT_ICON_DIR}/{file_name}");
    let path = icon_folder(vault_root).join(file_name);
    if !ganbaru_atomic_files::is_regular_file(&path) {
        write_binary_file_atomically(vault_root, &path, bytes)?;
        created_project_icons().insert(path);
    }
    Ok(ProjectIconAsset { relative_path })
}

/// Content check of a project icon a sync peer sent: the bytes must be an icon image of the type
/// the reference names.
pub fn check_synced_project_icon(
    asset: &ganbaru_sync::assets::AssetRef,
    path: &Path,
) -> Result<(), String> {
    let bytes = read_file_capped(path, FinalSymlink::Refuse)?;
    let kind = validate_project_icon_image(&bytes)?.kind;
    if kind.mime_type() != asset.content_type() {
        return Err(format!(
            "the bytes are {} but the reference names {}",
            kind.mime_type(),
            asset.content_type()
        ));
    }
    Ok(())
}

/// The bytes of an image file the person picked, which may be a link to the image.
pub fn read_picked_image(path: &Path) -> Result<Vec<u8>, String> {
    read_file_capped(path, FinalSymlink::Follow)
}

/// The data URL of the saved icon file `relative_path` names under `vault_root`.
pub fn read_image_data_url(vault_root: &Path, relative_path: &str) -> Result<String, String> {
    let path = asset_path(vault_root, relative_path)?;
    let bytes = read_file_capped(&path, FinalSymlink::Refuse)?;
    project_icon_data_url(&bytes)
}

fn read_file_capped(path: &Path, final_symlink: FinalSymlink) -> Result<Vec<u8>, String> {
    let bytes = read_regular_file_capped(path, PROJECT_ICON_MAX_BYTES as u64, final_symlink)
        .map_err(|error| match error.kind() {
            io::ErrorKind::FileTooLarge => project_icon_size_limit_error(),
            io::ErrorKind::InvalidInput => {
                "project icon image path must be a regular file".to_string()
            }
            _ => format!("read project icon image: {error}"),
        })?;
    ensure_project_icon_size(&bytes)?;
    Ok(bytes)
}

/// The image bytes of a base64 data URL whose type matches its contents.
pub fn decode_project_icon_data_url(data_url: &str) -> Result<Vec<u8>, String> {
    let trimmed = data_url.trim();
    let Some((data_url_metadata, payload)) = trimmed.split_once(',') else {
        return Err("project icon data URL is malformed".to_string());
    };
    let Some(declared_mime_type) = data_url_metadata
        .strip_prefix("data:")
        .and_then(|metadata| metadata.strip_suffix(";base64"))
    else {
        return Err("project icon data URL must be a base64 image".to_string());
    };
    if ManagedImageKind::from_mime_type(declared_mime_type).is_none() {
        return Err("project icon data URL must be a PNG, JPEG, or WebP image".to_string());
    }
    if payload.len() > PROJECT_ICON_MAX_BASE64_CHARS {
        return Err(project_icon_size_limit_error());
    }
    let bytes = general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| format!("decode project icon data URL: {e}"))?;
    ensure_project_icon_size(&bytes)?;
    let metadata = validate_project_icon_image(&bytes)?;
    if !metadata.kind.matches_mime_type(declared_mime_type) {
        return Err(
            "project icon data URL MIME type does not match its image contents".to_string(),
        );
    }
    Ok(bytes)
}

fn project_icon_data_url(bytes: &[u8]) -> Result<String, String> {
    ensure_project_icon_size(bytes)?;
    let kind = validate_project_icon_image(bytes)?.kind;
    Ok(format!(
        "data:{};base64,{}",
        kind.mime_type(),
        general_purpose::STANDARD.encode(bytes)
    ))
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Lists every ordinary table with its text-affinity columns, the columns that can hold an icon
/// reference directly or inside JSON. Virtual tables are skipped because their shadow tables
/// carry the same text.
async fn text_columns_by_table(pool: &SqlitePool) -> Result<BTreeMap<String, Vec<String>>, String> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT m.name, p.name
         FROM sqlite_schema AS m
         JOIN pragma_table_info(m.name) AS p
         WHERE m.type = 'table'
           AND m.name NOT LIKE 'sqlite_%'
           AND m.sql NOT LIKE 'CREATE VIRTUAL TABLE%'
           AND (upper(p.type) LIKE '%TEXT%'
             OR upper(p.type) LIKE '%CHAR%'
             OR upper(p.type) LIKE '%CLOB%')
         ORDER BY m.name, p.cid",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("list project icon reference columns: {e}"))?;
    let mut tables = BTreeMap::<String, Vec<String>>::new();
    for (table, column) in rows {
        tables.entry(table).or_default().push(column);
    }
    Ok(tables)
}

/// Returns the candidate relative paths that any text column of the database mentions. Icon
/// columns store `asset:project-icons/...` and Notes JSON stores `project-icons/...`, so a
/// substring match covers both, and a false match only keeps a file.
async fn referenced_project_icons(
    pool: &SqlitePool,
    candidates: &[&str],
) -> Result<HashSet<String>, String> {
    let mut referenced = HashSet::new();
    if candidates.is_empty() {
        return Ok(referenced);
    }
    for (table, columns) in text_columns_by_table(pool).await? {
        let condition = columns
            .iter()
            .map(|column| format!("instr({}, ?1) > 0", quote_identifier(column)))
            .collect::<Vec<_>>()
            .join(" OR ");
        // Identifiers come from the database schema and are quoted; the candidate is bound.
        let query = format!(
            "SELECT EXISTS(SELECT 1 FROM {} WHERE {condition})",
            quote_identifier(&table)
        );
        for candidate in candidates {
            if referenced.contains(*candidate) {
                continue;
            }
            let found = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(query.as_str()))
                .bind(*candidate)
                .fetch_one(pool)
                .await
                .map_err(|e| format!("search project icon references in {table}: {e}"))?;
            if found {
                referenced.insert((*candidate).to_string());
            }
        }
        if referenced.len() == candidates.len() {
            break;
        }
    }
    Ok(referenced)
}

/// Maps each requested relative path that names a file this process created to its absolute
/// path, keyed by the normalized relative path. Invalid paths fail the whole request.
fn created_icon_candidates(
    icon_dir: &Path,
    relative_paths: &[String],
    created: &HashSet<PathBuf>,
) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut candidates = BTreeMap::new();
    for relative_path in relative_paths {
        let file_name = validate_project_icon_relative_path(relative_path)?;
        let path = icon_dir.join(file_name);
        if created.contains(&path) {
            candidates.insert(format!("{PROJECT_ICON_DIR}/{file_name}"), path);
        }
    }
    Ok(candidates)
}

/// Deletes discarded uploads that this process created and that nothing in the vault references.
/// `connect` opens the vault only when a requested file may be deleted. The caller holds the
/// managed write permit of the vault.
pub async fn delete_unreferenced<F>(
    vault_root: &Path,
    relative_paths: &[String],
    connect: impl FnOnce() -> F,
) -> Result<(), String>
where
    F: Future<Output = Result<SqlitePool, String>>,
{
    let candidates = created_icon_candidates(
        &icon_folder(vault_root),
        relative_paths,
        &created_project_icons(),
    )?;
    if candidates.is_empty() {
        return Ok(());
    }
    let pool = connect().await?;
    let candidate_paths = candidates.keys().map(String::as_str).collect::<Vec<_>>();
    let referenced = referenced_project_icons(&pool, &candidate_paths).await?;
    for (relative_path, path) in candidates {
        if referenced.contains(&relative_path) {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("delete project icon asset: {error}")),
        }
        created_project_icons().remove(&path);
    }
    Ok(())
}

#[cfg(test)]
mod reference_tests;
#[cfg(test)]
mod tests;
