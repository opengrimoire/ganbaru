pub mod files;
pub use ganbaru_image_metadata as image_metadata;
pub mod page_covers;
pub mod page_icons;

use serde_json::{Map, Value};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use std::collections::HashSet;
use std::path::{Component, Path};

pub const ASSET_SOURCE_LOCAL_UPLOAD: &str = "local_upload";
pub const ASSET_SOURCE_IMPORTED: &str = "imported";
pub const ASSET_STATE_AVAILABLE: &str = "available";
pub const ASSET_STATE_MISSING: &str = "missing";

const ASSET_PAGE_ICON_PREFIX: &str = "notes/page-icons/";
const ASSET_PAGE_COVER_PREFIX: &str = "notes/page-covers/";
const ASSET_FILE_PREFIX: &str = "notes/files/";
const ASSET_ALLOWED_IMAGE_CONTENT_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp"];
const ASSET_ALLOWED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
const ASSET_SOURCE_TYPES: &[&str] = &[
    "local_upload",
    "generated",
    "imported",
    "external_reference",
];
const ASSET_STORAGE_STATES: &[&str] = &["available", "missing"];

#[derive(Clone, Copy)]
pub struct ManagedAssetWrite<'a> {
    pub relative_path: &'a str,
    pub original_name: Option<&'a str>,
    pub content_type: &'a str,
    pub byte_size: i64,
    pub sha256: &'a str,
    pub source_type: &'a str,
    pub storage_state: &'a str,
    pub missing_at: Option<&'a str>,
}

/// The stored identity of a managed asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedAssetRecord {
    /// `{class}:{sha256}`, where the class is the managed directory.
    pub id: String,
    /// The path the asset row keeps. Bytes recorded again under another name keep the first path.
    pub asset_path: String,
}

/// Refuses synced bytes whose detected content type differs from the one the reference names.
pub(crate) fn ensure_synced_content_type(
    detected: &str,
    asset: &ganbaru_sync::assets::AssetRef,
) -> Result<(), String> {
    if detected != asset.content_type() {
        return Err(format!(
            "the bytes are {detected} but the reference names {}",
            asset.content_type()
        ));
    }
    Ok(())
}

/// Returns the asset id for content stored under `relative_path`.
pub fn managed_asset_id(relative_path: &str, sha256: &str) -> Result<String, String> {
    let relative_path = relative_path.trim();
    let class = [
        ASSET_PAGE_ICON_PREFIX,
        ASSET_PAGE_COVER_PREFIX,
        ASSET_FILE_PREFIX,
    ]
    .iter()
    .find(|prefix| relative_path.starts_with(**prefix))
    .map(|prefix| prefix.trim_end_matches('/'))
    .ok_or_else(|| {
        "notes asset path must stay under a managed Notes asset directory".to_string()
    })?;
    Ok(format!("{class}:{}", sha256.trim()))
}

/// The sorted, distinct asset ids of the managed files the JSON documents `documents` name,
/// as a JSON array. A managed file is any object with a `ganbaru_asset_path` under a Notes
/// asset directory and a `sha256`, whatever else it holds, so the list errs toward naming more.
/// Documents that are not JSON name nothing.
pub(crate) fn json_documents_asset_ids<'a>(
    documents: impl IntoIterator<Item = &'a str>,
) -> Result<String, String> {
    let mut ids = std::collections::BTreeSet::new();
    for document in documents {
        if let Ok(json) = serde_json::from_str::<Value>(document) {
            collect_json_asset_ids(&json, &mut ids);
        }
    }
    serde_json::to_string(&ids).map_err(|e| format!("serialize notes asset ids: {e}"))
}

fn collect_json_asset_ids(json: &Value, ids: &mut std::collections::BTreeSet<String>) {
    match json {
        Value::Object(object) => {
            let path = object.get("ganbaru_asset_path").and_then(Value::as_str);
            let sha256 = object.get("sha256").and_then(Value::as_str);
            if let (Some(path), Some(sha256)) = (path, sha256)
                && let Ok(id) = managed_asset_id(path, sha256)
            {
                ids.insert(id);
            }
            for nested in object.values() {
                collect_json_asset_ids(nested, ids);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_json_asset_ids(item, ids);
            }
        }
        _ => {}
    }
}

/// How a reference refresh treats the asset rows its references name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetRecording {
    /// A local write: records or refreshes each named asset row and refuses a malformed
    /// reference.
    Upsert,
    /// A sync apply: references only asset rows that already exist and skips a malformed
    /// reference, since asset rows replicate on their own and a remote row is never refused.
    Existing,
    /// A sync apply on a row homed in a shared space: as [`AssetRecording::Existing`], and a
    /// valid reference to an asset row this vault lacks records that row, marked imported. The
    /// asset row of another person's vault never replicates into this one, while its bytes
    /// travel by the space's reach and are verified against the same digest, type, and size.
    Shared,
}

impl AssetRecording {
    /// `parsed`, or nothing when a sync apply meets a malformed reference.
    fn lenient<T: Default>(self, parsed: Result<T, String>) -> Result<T, String> {
        match (self, parsed) {
            (Self::Existing | Self::Shared, Err(_)) => Ok(T::default()),
            (_, parsed) => parsed,
        }
    }

    /// How a sync apply records the references of a row, by whether its home is a shared space.
    pub fn synced(shared: bool) -> Self {
        if shared { Self::Shared } else { Self::Existing }
    }
}

/// SQL condition, over a `notes_assets` row aliased `a` and the table id bound as `?1`, true for
/// an unverified derived row: one a shared-space reference recorded on apply (imported, its
/// bytes never read here, never captured, and never published), whose content is another
/// person's claim rather than this vault's.
const UNVERIFIED_DERIVED_ASSET: &str = "a.source_type = 'imported'
    AND a.storage_state = 'missing'
    AND NOT EXISTS (SELECT 1 FROM sync_rows WHERE table_id = ?1 AND row_key = a.id)
    AND NOT EXISTS (SELECT 1 FROM sync_capture WHERE table_id = ?1 AND row_key = a.id)";

fn assets_table_param() -> i64 {
    i64::from(ganbaru_sync::manifest::vault::notes::ASSETS_TABLE.0)
}

/// Records the asset row a shared-space reference names when this vault holds no row under its
/// id or path. A reference that fails validation records nothing. The row starts missing, since
/// its bytes have not been read here; reading verified bytes marks it available, and a local
/// write of the same bytes replaces it, see [`upsert_managed_asset_tx`].
async fn derive_shared_asset_tx(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    asset: &ManagedAssetWrite<'_>,
) -> Result<(), String> {
    let derived = ManagedAssetWrite {
        source_type: ASSET_SOURCE_IMPORTED,
        storage_state: ASSET_STATE_AVAILABLE,
        missing_at: None,
        ..*asset
    };
    let Ok(kind) = validate_managed_asset(&derived) else {
        return Ok(());
    };
    if !names_its_own_file(&derived) {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO notes_assets (
            id, asset_path, kind, source_type, original_name, content_type, byte_size, sha256,
            storage_state, missing_at
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(derived.relative_path.trim())
    .bind(kind)
    .bind(derived.source_type)
    .bind(
        derived
            .original_name
            .map(str::trim)
            .filter(|name| !name.is_empty()),
    )
    .bind(derived.content_type.trim())
    .bind(derived.byte_size)
    .bind(derived.sha256.trim())
    .bind(ASSET_STATE_MISSING)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("record shared notes asset: {e}"))?;
    Ok(())
}

/// Whether `asset`'s path is the file sync stores its bytes under, `{sha256}.{ext}` with the
/// extension of its content type, so a reference cannot pair one file with another digest or a
/// content type that contradicts the file's name.
fn names_its_own_file(asset: &ManagedAssetWrite<'_>) -> bool {
    let relative_path = asset.relative_path.trim();
    let Some((directory, file)) = relative_path.rsplit_once('/') else {
        return false;
    };
    ganbaru_sync::assets::file_name(asset.sha256.trim(), asset.content_type.trim())
        .is_ok_and(|expected| expected == file && !directory.is_empty())
}

/// The asset row `asset` names, recorded first on a local write. A sync apply resolves only a
/// row that exists, by the id its reference derives, and only when that row's own path and
/// digest derive the same id, so a replicated row whose id disagrees with its content is never
/// referenced. On a shared-space row the apply first records a missing row, see
/// [`AssetRecording::Shared`].
async fn record_asset_tx(
    tx: &mut Transaction<'_, Sqlite>,
    asset: ManagedAssetWrite<'_>,
    recording: AssetRecording,
) -> Result<Option<ManagedAssetRecord>, String> {
    if recording == AssetRecording::Upsert {
        return upsert_managed_asset_tx(tx, asset).await.map(Some);
    }
    let Ok(id) = managed_asset_id(asset.relative_path, asset.sha256) else {
        return Ok(None);
    };
    if recording == AssetRecording::Shared {
        derive_shared_asset_tx(tx, &id, &asset).await?;
    }
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT id, asset_path, sha256 FROM notes_assets WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| format!("load notes asset: {e}"))?;
    Ok(row.and_then(|(id, asset_path, sha256)| {
        managed_asset_id(&asset_path, &sha256)
            .is_ok_and(|derived| derived == id)
            .then_some(ManagedAssetRecord { id, asset_path })
    }))
}

/// The row id and digest a reference to `relative_path` resolves by: a managed file is named
/// by its digest whatever its extension, so two paths of the same bytes in one class name one
/// row. A path whose stem is not a digest resolves by path alone and yields `None`.
fn asset_lookup_keys(relative_path: &str) -> Option<(String, String)> {
    let relative_path = relative_path.trim();
    let file_name = relative_path.rsplit('/').next()?;
    let stem = file_name
        .split_once('.')
        .map_or(file_name, |(stem, _)| stem);
    if stem.len() != 64
        || !stem
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let id = managed_asset_id(relative_path, stem).ok()?;
    Some((id, stem.to_string()))
}

/// The asset row a reference names.
pub(crate) struct ResolvedAsset {
    pub(crate) id: String,
    pub(crate) asset_path: String,
    pub(crate) content_type: String,
    pub(crate) byte_size: i64,
}

/// The asset row a reference to `relative_path` names: the row stored under that path, or else
/// the row of the same class and digest. Either way the row's id must be the class and digest
/// of its own path and content, since references resolve rows by that id. The same bytes
/// recorded or replicated under two content types share one row and one path, so a reference
/// may name a path no row holds.
pub(crate) async fn resolve_asset_row(
    pool: &SqlitePool,
    relative_path: &str,
) -> Result<Option<ResolvedAsset>, String> {
    let relative_path = relative_path.trim();
    let (id, sha256) = asset_lookup_keys(relative_path).unwrap_or_default();
    let rows: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT id, asset_path, sha256, content_type, byte_size FROM notes_assets
         WHERE asset_path = ?1 OR (id = ?2 AND sha256 = ?3)
         ORDER BY asset_path = ?1 DESC",
    )
    .bind(relative_path)
    .bind(&id)
    .bind(&sha256)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load notes asset: {e}"))?;
    Ok(rows
        .into_iter()
        .find(|(id, asset_path, sha256, _, _)| {
            managed_asset_id(asset_path, sha256).is_ok_and(|derived| derived == *id)
        })
        .map(
            |(id, asset_path, _, content_type, byte_size)| ResolvedAsset {
                id,
                asset_path,
                content_type,
                byte_size,
            },
        ))
}

/// Records a managed asset and returns the row it resolves to.
///
/// Rows are named by class and content digest, so the same bytes recorded twice share one row and
/// keep the first path. A path that already names a row with other bytes resolves to that row,
/// because the path is what stored payloads name.
pub async fn upsert_managed_asset_tx(
    tx: &mut Transaction<'_, Sqlite>,
    asset: ManagedAssetWrite<'_>,
) -> Result<ManagedAssetRecord, String> {
    let kind = validate_managed_asset(&asset)?;
    let relative_path = asset.relative_path.trim();
    let id = managed_asset_id(relative_path, asset.sha256)?;
    let original_name = asset
        .original_name
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let existing_path_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM notes_assets WHERE asset_path = ?")
            .bind(relative_path)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| format!("load notes asset by path: {e}"))?;
    if let Some(existing_id) = existing_path_id.filter(|existing_id| *existing_id != id) {
        return Ok(ManagedAssetRecord {
            id: existing_id,
            asset_path: relative_path.to_string(),
        });
    }
    let replaced = replace_unverified_derived_tx(tx, &id, &asset).await?;
    let row = sqlx::query(
        "INSERT INTO notes_assets (
            id,
            asset_path,
            kind,
            source_type,
            original_name,
            content_type,
            byte_size,
            sha256,
            storage_state,
            missing_at
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id)
         DO UPDATE SET
            source_type = excluded.source_type,
            original_name = COALESCE(excluded.original_name, notes_assets.original_name),
            storage_state = CASE
                WHEN notes_assets.asset_path = excluded.asset_path THEN excluded.storage_state
                ELSE notes_assets.storage_state
            END,
            missing_at = CASE
                WHEN notes_assets.asset_path = excluded.asset_path THEN excluded.missing_at
                ELSE notes_assets.missing_at
            END,
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         RETURNING id, asset_path",
    )
    .bind(&id)
    .bind(relative_path)
    .bind(kind)
    .bind(asset.source_type.trim())
    .bind(original_name)
    .bind(asset.content_type.trim())
    .bind(asset.byte_size)
    .bind(asset.sha256.trim())
    .bind(asset.storage_state.trim())
    .bind(asset.missing_at.map(str::trim))
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| format!("record notes asset: {e}"))?;
    if replaced {
        // Deleting the derived row dropped the references other rows held to it. Refreshing
        // them records assets again, so this call is boxed to bound the recursive future.
        Box::pin(crate::sync_apply::refresh_after_apply(
            tx,
            ganbaru_sync::manifest::vault::notes::ASSETS_TABLE,
            std::slice::from_ref(&id),
        ))
        .await?;
    }
    Ok(ManagedAssetRecord {
        id: row
            .try_get("id")
            .map_err(|e| format!("read notes asset id: {e}"))?,
        asset_path: row
            .try_get("asset_path")
            .map_err(|e| format!("read notes asset path: {e}"))?,
    })
}

/// Removes the unverified derived row under `id` when a local write of verified bytes describes
/// them otherwise, so the local path, content type, and size replace another person's claim.
/// The row was never captured or published, so the local insert that follows seals as its
/// creation. Returns whether a row was removed.
async fn replace_unverified_derived_tx(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    asset: &ManagedAssetWrite<'_>,
) -> Result<bool, String> {
    let sql = format!(
        "DELETE FROM notes_assets AS a
         WHERE a.id = ?2 AND {UNVERIFIED_DERIVED_ASSET}
           AND (a.asset_path IS NOT ?3 OR a.content_type IS NOT ?4 OR a.byte_size IS NOT ?5)"
    );
    let removed = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(assets_table_param())
        .bind(id)
        .bind(asset.relative_path.trim())
        .bind(asset.content_type.trim())
        .bind(asset.byte_size)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("replace derived notes asset: {e}"))?;
    Ok(removed.rows_affected() > 0)
}

/// Deletes the unverified derived asset rows that no reference or project history pin names
/// any more, so references churned through a shared space leave no rows behind. A reference
/// that returns derives its row again.
pub(crate) async fn prune_unverified_derived_assets(
    conn: &mut sqlx::SqliteConnection,
) -> Result<(), String> {
    let sql = format!(
        "DELETE FROM notes_assets AS a
         WHERE {UNVERIFIED_DERIVED_ASSET}
           AND NOT EXISTS (SELECT 1 FROM notes_asset_references WHERE asset_id = a.id)
           AND NOT EXISTS (SELECT 1 FROM notes_project_history_asset_pins WHERE asset_id = a.id)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(assets_table_param())
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("prune derived notes assets: {e}"))?;
    Ok(())
}

/// Records whether the file of the asset row a reference to `relative_path` names is present.
/// A path no row resolves to changes nothing.
pub async fn mark_managed_asset_storage_state(
    pool: &SqlitePool,
    relative_path: &str,
    missing: bool,
    context: &str,
) -> Result<(), String> {
    let storage_state = if missing {
        ASSET_STATE_MISSING
    } else {
        ASSET_STATE_AVAILABLE
    };
    let Some(asset) = resolve_asset_row(pool, relative_path).await? else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE notes_assets
         SET storage_state = ?,
             missing_at = CASE
                WHEN ? = 1 THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                ELSE NULL
             END,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?",
    )
    .bind(storage_state)
    .bind(if missing { 1_i64 } else { 0_i64 })
    .bind(&asset.id)
    .execute(pool)
    .await
    .map_err(|e| format!("update {context} asset storage state: {e}"))?;
    Ok(())
}

pub async fn sync_page_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    icon_is_set: bool,
    icon: Option<&Value>,
    cover_is_set: bool,
    cover: Option<&Value>,
) -> Result<(), String> {
    if icon_is_set {
        replace_page_asset_reference_tx(tx, page_id, PageAsset::Icon, icon, AssetRecording::Upsert)
            .await?;
    }
    if cover_is_set {
        replace_page_asset_reference_tx(
            tx,
            page_id,
            PageAsset::Cover,
            cover,
            AssetRecording::Upsert,
        )
        .await?;
    }
    Ok(())
}

/// Replaces the icon and cover references of a page whose row a sync apply changed.
pub async fn refresh_synced_page_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    icon: Option<&Value>,
    cover: Option<&Value>,
    recording: AssetRecording,
) -> Result<(), String> {
    replace_page_asset_reference_tx(tx, page_id, PageAsset::Icon, icon, recording).await?;
    replace_page_asset_reference_tx(tx, page_id, PageAsset::Cover, cover, recording).await
}

pub async fn sync_block_asset_reference_tx(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
    page_id: &str,
    block_type: &str,
    payload: &Value,
) -> Result<(), String> {
    record_block_asset_reference_tx(
        tx,
        block_id,
        page_id,
        block_type,
        payload,
        AssetRecording::Upsert,
    )
    .await
}

/// Replaces the asset reference of a block whose row a sync apply changed.
pub async fn refresh_synced_block_asset_reference_tx(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
    page_id: &str,
    block_type: &str,
    payload: &Value,
    recording: AssetRecording,
) -> Result<(), String> {
    record_block_asset_reference_tx(tx, block_id, page_id, block_type, payload, recording).await
}

async fn record_block_asset_reference_tx(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
    page_id: &str,
    block_type: &str,
    payload: &Value,
    recording: AssetRecording,
) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM notes_asset_references
         WHERE owner_type = 'block' AND owner_id = ? AND role IN ('block_file', 'callout_icon')",
    )
    .bind(block_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("clear notes block asset reference: {e}"))?;

    let (role, asset) = if block_type == "callout" {
        (
            "callout_icon",
            recording.lenient(page_local_file_asset(
                payload.get("icon"),
                "callout.icon",
                ASSET_PAGE_ICON_PREFIX,
            ))?,
        )
    } else if matches!(block_type, "image" | "video" | "audio" | "file" | "pdf") {
        (
            "block_file",
            recording.lenient(media_local_file_asset(payload, block_type))?,
        )
    } else {
        ("block_file", None)
    };
    let Some(asset) = asset else {
        return Ok(());
    };
    let Some(record) = record_asset_tx(tx, asset, recording).await? else {
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO notes_asset_references (
            asset_id,
            owner_type,
            owner_id,
            page_id,
            block_id,
            role
         )
         VALUES (?, 'block', ?, ?, ?, ?)
         ON CONFLICT(asset_id, owner_type, owner_id, role)
         DO UPDATE SET
            page_id = excluded.page_id,
            block_id = excluded.block_id,
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    )
    .bind(&record.id)
    .bind(block_id)
    .bind(page_id)
    .bind(block_id)
    .bind(role)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("record notes block asset reference: {e}"))?;
    Ok(())
}

pub async fn sync_current_data_source_property_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    data_source_id: &str,
) -> Result<(), String> {
    let schema_properties =
        crate::property_storage::load_active_data_source_properties(tx, data_source_id.trim())
            .await?
            .ok_or_else(|| "data source not found".to_string())?;
    sync_data_source_property_asset_references_tx(tx, data_source_id, &schema_properties).await
}

/// Replaces the file property references of a data source whose properties or row values a
/// sync apply changed. A data source that no longer exists keeps none.
pub async fn refresh_synced_data_source_property_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    data_source_id: &str,
    recording: AssetRecording,
) -> Result<(), String> {
    let schema_properties =
        crate::property_storage::load_active_data_source_properties(tx, data_source_id.trim())
            .await?
            .unwrap_or_else(|| Value::Object(Map::new()));
    record_data_source_property_asset_references_tx(
        tx,
        data_source_id,
        &schema_properties,
        recording,
    )
    .await
}

pub async fn sync_data_source_property_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    data_source_id: &str,
    schema_properties: &Value,
) -> Result<(), String> {
    record_data_source_property_asset_references_tx(
        tx,
        data_source_id,
        schema_properties,
        AssetRecording::Upsert,
    )
    .await
}

async fn record_data_source_property_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    data_source_id: &str,
    schema_properties: &Value,
    recording: AssetRecording,
) -> Result<(), String> {
    let data_source_id = data_source_id.trim();
    if data_source_id.is_empty() {
        return Err("data_source_id is required".to_string());
    }
    let property_ids = recording.lenient(file_property_ids(schema_properties))?;
    sqlx::query(
        "DELETE FROM notes_asset_references
         WHERE owner_type = 'data_source_property'
           AND owner_id = ?
           AND role = 'property_file'",
    )
    .bind(data_source_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("clear notes data source property asset references: {e}"))?;

    if property_ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, (String,)>(sqlx::AssertSqlSafe(format!(
        "SELECT {} AS properties
         FROM notes_pages AS page
         WHERE page.parent_type = 'data_source_id'
           AND page.parent_data_source_id = ?",
        crate::page_property_storage::page_properties_sql("page")
    )))
    .bind(data_source_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("load notes row properties for asset references: {e}"))?;
    let mut seen_asset_ids = HashSet::new();
    for (row_properties,) in rows {
        let properties: Value = recording.lenient(
            serde_json::from_str(&row_properties)
                .map_err(|e| format!("parse row properties for asset references: {e}")),
        )?;
        for property_id in &property_ids {
            let assets = recording.lenient(data_source_property_local_file_assets(
                &properties,
                property_id,
            ))?;
            for asset in assets {
                let Some(record) = record_asset_tx(tx, asset, recording).await? else {
                    continue;
                };
                if !seen_asset_ids.insert(record.id.clone()) {
                    continue;
                }
                sqlx::query(
                    "INSERT INTO notes_asset_references (
                        asset_id,
                        owner_type,
                        owner_id,
                        data_source_id,
                        property_id,
                        role
                     )
                     VALUES (?, 'data_source_property', ?, ?, ?, 'property_file')",
                )
                .bind(&record.id)
                .bind(data_source_id)
                .bind(data_source_id)
                .bind(property_id)
                .execute(&mut **tx)
                .await
                .map_err(|e| format!("record notes data source property asset reference: {e}"))?;
            }
        }
    }
    Ok(())
}

pub async fn sync_comment_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    comment_id: &str,
    attachments: &[Value],
) -> Result<(), String> {
    record_comment_asset_references_tx(tx, page_id, comment_id, attachments, AssetRecording::Upsert)
        .await
}

/// Replaces the attachment references of a comment whose row a sync apply changed.
pub async fn refresh_synced_comment_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    comment_id: &str,
    attachments: &[Value],
    recording: AssetRecording,
) -> Result<(), String> {
    record_comment_asset_references_tx(tx, page_id, comment_id, attachments, recording).await
}

async fn record_comment_asset_references_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    comment_id: &str,
    attachments: &[Value],
    recording: AssetRecording,
) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM notes_asset_references
         WHERE owner_type = 'comment' AND owner_id = ? AND role = 'comment_attachment'",
    )
    .bind(comment_id.trim())
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("clear notes comment asset references: {e}"))?;

    let mut seen_asset_ids = HashSet::new();
    for (index, attachment) in attachments.iter().enumerate() {
        let Some(asset) =
            recording.lenient(comment_attachment_local_file_asset(attachment, index))?
        else {
            continue;
        };
        let Some(record) = record_asset_tx(tx, asset, recording).await? else {
            continue;
        };
        if !seen_asset_ids.insert(record.id.clone()) {
            continue;
        }
        sqlx::query(
            "INSERT INTO notes_asset_references (
                asset_id,
                owner_type,
                owner_id,
                page_id,
                comment_id,
                role
             )
             VALUES (?, 'comment', ?, ?, ?, 'comment_attachment')",
        )
        .bind(&record.id)
        .bind(comment_id.trim())
        .bind(page_id.trim())
        .bind(comment_id.trim())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("record notes comment asset reference: {e}"))?;
    }
    Ok(())
}

/// The page icon or cover, with its reference role, field name, and asset directory.
#[derive(Clone, Copy)]
enum PageAsset {
    Icon,
    Cover,
}

impl PageAsset {
    fn role(self) -> &'static str {
        match self {
            Self::Icon => "page_icon",
            Self::Cover => "page_cover",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Cover => "cover",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Icon => ASSET_PAGE_ICON_PREFIX,
            Self::Cover => ASSET_PAGE_COVER_PREFIX,
        }
    }
}

async fn replace_page_asset_reference_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
    asset: PageAsset,
    value: Option<&Value>,
    recording: AssetRecording,
) -> Result<(), String> {
    let role = asset.role();
    sqlx::query(
        "DELETE FROM notes_asset_references
         WHERE owner_type = 'page' AND owner_id = ? AND role = ?",
    )
    .bind(page_id)
    .bind(role)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("clear notes page asset reference: {e}"))?;

    let Some(asset) =
        recording.lenient(page_local_file_asset(value, asset.field(), asset.prefix()))?
    else {
        return Ok(());
    };
    let Some(record) = record_asset_tx(tx, asset, recording).await? else {
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO notes_asset_references (
            asset_id,
            owner_type,
            owner_id,
            page_id,
            role
         )
         VALUES (?, 'page', ?, ?, ?)
         ON CONFLICT(asset_id, owner_type, owner_id, role)
         DO UPDATE SET
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    )
    .bind(&record.id)
    .bind(page_id)
    .bind(page_id)
    .bind(role)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("record notes page asset reference: {e}"))?;
    Ok(())
}

fn page_local_file_asset<'a>(
    value: Option<&'a Value>,
    field: &str,
    expected_prefix: &str,
) -> Result<Option<ManagedAssetWrite<'a>>, String> {
    let Some(Value::Object(object)) = value else {
        return Ok(None);
    };
    if object.get("type").and_then(Value::as_str) != Some("file") {
        return Ok(None);
    }
    let Some(file) = object.get("file").and_then(Value::as_object) else {
        return Ok(None);
    };
    managed_file_asset_from_file_object(
        file,
        &format!("{field}.file"),
        expected_prefix,
        file.get("name").and_then(Value::as_str),
    )
}

fn media_local_file_asset<'a>(
    payload: &'a Value,
    block_type: &str,
) -> Result<Option<ManagedAssetWrite<'a>>, String> {
    let Value::Object(object) = payload else {
        return Ok(None);
    };
    if object.get("type").and_then(Value::as_str) != Some("file") {
        return Ok(None);
    }
    let Some(file) = object.get("file").and_then(Value::as_object) else {
        return Ok(None);
    };
    managed_file_asset_from_file_object(
        file,
        &format!("{block_type}.file"),
        ASSET_FILE_PREFIX,
        file.get("name").and_then(Value::as_str),
    )
}

fn file_property_ids(schema_properties: &Value) -> Result<Vec<String>, String> {
    let object = schema_properties
        .as_object()
        .ok_or_else(|| "data source properties must be an object".to_string())?;
    let mut property_ids = Vec::new();
    for property in object.values() {
        let property = property
            .as_object()
            .ok_or_else(|| "data source property must be an object".to_string())?;
        if property.get("type").and_then(Value::as_str) != Some("files") {
            continue;
        }
        let property_id = property
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "data source files property id must be a string".to_string())?
            .trim();
        if property_id.is_empty() {
            return Err("data source files property id is required".to_string());
        }
        property_ids.push(property_id.to_string());
    }
    Ok(property_ids)
}

fn data_source_property_local_file_assets<'a>(
    properties: &'a Value,
    property_id: &str,
) -> Result<Vec<ManagedAssetWrite<'a>>, String> {
    let object = properties
        .as_object()
        .ok_or_else(|| "row properties must be an object".to_string())?;
    let Some(property) = object.values().find(|value| {
        value.get("id").and_then(Value::as_str) == Some(property_id)
            && value.get("type").and_then(Value::as_str) == Some("files")
    }) else {
        return Ok(Vec::new());
    };
    let files = property
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| "row files property value must be an array".to_string())?;
    let mut assets = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if let Some(asset) = property_file_local_asset(file, property_id, index)? {
            assets.push(asset);
        }
    }
    Ok(assets)
}

fn property_file_local_asset<'a>(
    value: &'a Value,
    property_id: &str,
    index: usize,
) -> Result<Option<ManagedAssetWrite<'a>>, String> {
    let Some(object) = value.as_object() else {
        return Err("row files property items must be objects".to_string());
    };
    if object.get("type").and_then(Value::as_str) != Some("file") {
        return Ok(None);
    }
    let Some(file) = object.get("file").and_then(Value::as_object) else {
        return Ok(None);
    };
    let fallback_name = object.get("name").and_then(Value::as_str);
    managed_file_asset_from_file_object(
        file,
        &format!("row property {property_id}.files[{index}].file"),
        ASSET_FILE_PREFIX,
        file.get("name").and_then(Value::as_str).or(fallback_name),
    )
}

fn comment_attachment_local_file_asset<'a>(
    value: &'a Value,
    index: usize,
) -> Result<Option<ManagedAssetWrite<'a>>, String> {
    let Some(object) = value.as_object() else {
        return Err("comment attachments must be objects".to_string());
    };
    if object
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|attachment_type| attachment_type != "file")
    {
        return Ok(None);
    }
    let Some(file) = object.get("file").and_then(Value::as_object) else {
        return Ok(None);
    };
    let fallback_name = object.get("name").and_then(Value::as_str);
    managed_file_asset_from_file_object(
        file,
        &format!("comment.attachments[{index}].file"),
        ASSET_FILE_PREFIX,
        file.get("name").and_then(Value::as_str).or(fallback_name),
    )
}

fn managed_file_asset_from_file_object<'a>(
    file: &'a Map<String, Value>,
    field: &str,
    expected_prefix: &str,
    original_name: Option<&'a str>,
) -> Result<Option<ManagedAssetWrite<'a>>, String> {
    let Some(relative_path) = file.get("ganbaru_asset_path").and_then(Value::as_str) else {
        if file
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| url.trim().starts_with("ganbaru-asset:"))
        {
            return Err(format!("{field}.ganbaru_asset_path must be a string"));
        }
        return Ok(None);
    };
    let relative_path = relative_path.trim();
    if !relative_path.starts_with(expected_prefix) {
        return Err(format!(
            "{field}.ganbaru_asset_path must stay under the expected managed asset directory"
        ));
    }
    let url = file
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{field}.url must be a string"))?;
    if url.trim() != format!("ganbaru-asset:{relative_path}") {
        return Err(format!("{field}.url must reference the managed asset path"));
    }
    let content_type = file
        .get("content_type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{field}.content_type must be a string"))?;
    let byte_size = file
        .get("byte_size")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("{field}.byte_size must be an integer"))?;
    let sha256 = file
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{field}.sha256 must be a string"))?;
    Ok(Some(ManagedAssetWrite {
        relative_path,
        original_name,
        content_type,
        byte_size,
        sha256,
        source_type: ASSET_SOURCE_LOCAL_UPLOAD,
        storage_state: ASSET_STATE_AVAILABLE,
        missing_at: None,
    }))
}

fn validate_managed_asset(asset: &ManagedAssetWrite<'_>) -> Result<&'static str, String> {
    let relative_path = asset.relative_path.trim();
    validate_managed_asset_path(relative_path)?;
    let kind = asset_kind_for_content_type(asset.content_type.trim())?;
    let is_page_media_asset = relative_path.starts_with(ASSET_PAGE_ICON_PREFIX)
        || relative_path.starts_with(ASSET_PAGE_COVER_PREFIX);
    if is_page_media_asset && kind != "image" {
        return Err("page icon and cover assets must be images".to_string());
    }
    validate_asset_size(asset.byte_size)?;
    validate_sha256(asset.sha256.trim())?;
    validate_allowed_value(
        asset.source_type.trim(),
        ASSET_SOURCE_TYPES,
        "notes asset source_type",
    )?;
    validate_allowed_value(
        asset.storage_state.trim(),
        ASSET_STORAGE_STATES,
        "notes asset storage_state",
    )?;
    match (asset.storage_state.trim(), asset.missing_at.map(str::trim)) {
        ("available", None) => {}
        ("missing", Some(missing_at)) if !missing_at.is_empty() => {
            validate_no_control_characters(missing_at, "notes asset missing_at")?;
        }
        ("available", Some(_)) => {
            return Err("available notes assets must not have missing_at".to_string());
        }
        ("missing", _) => return Err("missing notes assets must have missing_at".to_string()),
        _ => {}
    }
    if let Some(original_name) = asset.original_name.map(str::trim) {
        validate_no_control_characters(original_name, "notes asset original_name")?;
    }
    Ok(kind)
}

pub(crate) fn validate_managed_asset_path(relative_path: &str) -> Result<(), String> {
    let prefix = [
        ASSET_PAGE_ICON_PREFIX,
        ASSET_PAGE_COVER_PREFIX,
        ASSET_FILE_PREFIX,
    ]
    .iter()
    .find(|prefix| relative_path.starts_with(**prefix))
    .ok_or_else(|| {
        "notes asset path must stay under a managed Notes asset directory".to_string()
    })?;
    let file_name = relative_path.strip_prefix(*prefix).ok_or_else(|| {
        "notes asset path must stay under a managed Notes asset directory".to_string()
    })?;
    if file_name.is_empty()
        || file_name.contains('/')
        || file_name.contains('\\')
        || file_name.contains("..")
    {
        return Err("notes asset path cannot contain nested or parent paths".to_string());
    }
    let path = Path::new(file_name);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("notes asset path cannot contain nested or parent paths".to_string());
    }
    if (*prefix == ASSET_PAGE_ICON_PREFIX || *prefix == ASSET_PAGE_COVER_PREFIX)
        && !has_allowed_image_extension(path)
    {
        return Err("page icon and cover assets must be PNG, JPG, or WebP".to_string());
    }
    Ok(())
}

fn asset_kind_for_content_type(content_type: &str) -> Result<&'static str, String> {
    validate_mime_type(content_type)?;
    if ASSET_ALLOWED_IMAGE_CONTENT_TYPES.contains(&content_type) {
        return Ok("image");
    }
    if content_type == "image/svg+xml" {
        return Err("SVG assets are blocked because they can contain active content".to_string());
    }
    if content_type.starts_with("video/") {
        return Ok("video");
    }
    if content_type.starts_with("audio/") {
        return Ok("audio");
    }
    if content_type == "application/pdf" {
        return Ok("pdf");
    }
    Ok("file")
}

fn validate_mime_type(content_type: &str) -> Result<(), String> {
    if content_type.is_empty()
        || content_type.contains(' ')
        || content_type.contains(';')
        || content_type.matches('/').count() != 1
        || content_type.chars().any(char::is_control)
    {
        return Err("notes asset content_type must be a plain MIME type".to_string());
    }
    let Some((kind, subtype)) = content_type.split_once('/') else {
        return Err("notes asset content_type must be a plain MIME type".to_string());
    };
    if kind.is_empty() || subtype.is_empty() {
        return Err("notes asset content_type must be a plain MIME type".to_string());
    }
    Ok(())
}

fn validate_asset_size(byte_size: i64) -> Result<(), String> {
    if byte_size <= 0 {
        return Err("notes asset byte_size must be positive".to_string());
    }
    Ok(())
}

fn validate_sha256(sha256: &str) -> Result<(), String> {
    if sha256.len() != 64 || !sha256.chars().all(|value| value.is_ascii_hexdigit()) {
        return Err("notes asset sha256 must be a SHA-256 hex digest".to_string());
    }
    if sha256.chars().any(|value| value.is_ascii_uppercase()) {
        return Err("notes asset sha256 must be lowercase".to_string());
    }
    Ok(())
}

fn validate_allowed_value(value: &str, allowed: &[&str], field: &str) -> Result<(), String> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(format!("{field} is unsupported"))
    }
}

fn validate_no_control_characters(value: &str, field: &str) -> Result<(), String> {
    if value.chars().any(char::is_control) {
        Err(format!("{field} must not contain control characters"))
    } else {
        Ok(())
    }
}

fn has_allowed_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            ASSET_ALLOWED_IMAGE_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_asset(relative_path: &str) -> ManagedAssetWrite<'_> {
        ManagedAssetWrite {
            relative_path,
            original_name: Some("focus.png"),
            content_type: "image/png",
            byte_size: 42,
            sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            source_type: ASSET_SOURCE_LOCAL_UPLOAD,
            storage_state: ASSET_STATE_AVAILABLE,
            missing_at: None,
        }
    }

    #[test]
    fn json_documents_name_the_managed_files_nested_anywhere_in_them() {
        let sha = "c".repeat(64);
        let blocks = format!(
            r#"[{{"payload":{{"file":{{"sha256":"{sha}",
                "ganbaru_asset_path":"notes/files/{sha}.docx"}}}}}},
               {{"payload":{{"file":{{"sha256":"{sha}",
                "ganbaru_asset_path":"notes/files/{sha}.pdf"}}}}}},
               {{"payload":{{"file":{{"sha256":"{sha}",
                "ganbaru_asset_path":"elsewhere/{sha}.pdf"}}}}}}]"#
        );
        let icon = format!(
            r#"{{"file":{{"sha256":"{sha}","ganbaru_asset_path":"notes/page-icons/{sha}.png"}}}}"#
        );
        assert_eq!(
            json_documents_asset_ids([blocks.as_str(), icon.as_str(), "not json"]).unwrap(),
            format!(r#"["notes/files:{sha}","notes/page-icons:{sha}"]"#),
            "an old extension names the same file, and a path outside Notes names none"
        );
        assert_eq!(json_documents_asset_ids(["{}"]).unwrap(), "[]");
    }

    #[test]
    fn validate_managed_asset_accepts_supported_paths_and_types() {
        assert_eq!(
            validate_managed_asset(&valid_asset(
                "notes/page-icons/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png",
            ))
            .unwrap(),
            "image",
        );
        let asset = ManagedAssetWrite {
            relative_path: "notes/files/report.pdf",
            original_name: Some("report.pdf"),
            content_type: "application/pdf",
            byte_size: 12,
            sha256: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            source_type: "imported",
            storage_state: "missing",
            missing_at: Some("2026-07-02T12:00:00.000Z"),
        };
        assert_eq!(validate_managed_asset(&asset).unwrap(), "pdf");
    }

    #[test]
    fn validate_managed_asset_rejects_unsafe_asset_shapes() {
        for (asset, expected) in [
            (
                ManagedAssetWrite {
                    relative_path: "notes/files/../secret.pdf",
                    ..valid_asset("notes/files/../secret.pdf")
                },
                "notes asset path cannot contain nested or parent paths",
            ),
            (
                ManagedAssetWrite {
                    relative_path: "notes/page-icons/icon.svg",
                    ..valid_asset("notes/page-icons/icon.svg")
                },
                "page icon and cover assets must be PNG, JPG, or WebP",
            ),
            (
                ManagedAssetWrite {
                    content_type: "image/svg+xml",
                    ..valid_asset("notes/files/icon.svg")
                },
                "SVG assets are blocked because they can contain active content",
            ),
            (
                ManagedAssetWrite {
                    byte_size: 0,
                    ..valid_asset("notes/files/empty.txt")
                },
                "notes asset byte_size must be positive",
            ),
            (
                ManagedAssetWrite {
                    sha256: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    ..valid_asset("notes/files/file.bin")
                },
                "notes asset sha256 must be lowercase",
            ),
            (
                ManagedAssetWrite {
                    storage_state: "missing",
                    missing_at: None,
                    ..valid_asset("notes/files/file.bin")
                },
                "missing notes assets must have missing_at",
            ),
        ] {
            assert_eq!(
                validate_managed_asset(&asset).err().as_deref(),
                Some(expected)
            );
        }
    }
}
